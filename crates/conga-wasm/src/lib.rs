//! WASM bindings over the Conga engine.
//!
//! Compiles the real `conga-core`, `conga-rules` and the WASM-safe
//! slice of `conga-ai` to `wasm32-unknown-unknown` so the browser runs
//! the same engine the TUI and CLI do (m11 slice 1; see D76-D83).
//!
//! The public JS surface matches the m11 plan:
//! `new_game(seed, rules_id)` → opaque handle, then
//! `legal_actions`, `submit_action`, `observation`, `request_ai_move`
//! and `replay_log_to_step` on it.
//!
//! The crate also exposes the pure-Rust side of the handle,
//! [`Game`], so native integration tests can drive a full hand through
//! the same code path the browser hits, without needing a WASM
//! runtime (slice-1 deviation from the plan's `wasm_bindgen_test`;
//! the deno smoke script covers the JS/WASM boundary).
//!
//! Agent whitelist at m11 slice 1: the five m6-era baselines
//! (`random`, `greedy`, `rule-based`, `score-aware`,
//! `clean-split-close`). The policy clone and the search variants are
//! deferred to a later slice (D80, D82).

use conga_ai::{
    CleanSplitCloseWrapper, DEFAULT_CLEAN_SPLIT_SAMPLES, DEFAULT_SCORE_AWARE_SAMPLES, GreedyPlayer,
    Player, RandomPlayer, RuleBasedPlayer, ScoreAwarePlayer,
};
use conga_core::{
    Action, ActionList, Event, GameLog, HandResult, Observation, RandomChance, RuleSet, Seat,
    replay,
};
use conga_rules::{StandardConga, State};
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

/// Fixed seat count for m11 slice 1. The plan narrows `/play` to
/// 2-player (D80); multi-seat support lives inside the engine
/// (`conga-ai::run_match_n`) but is not exposed through the WASM
/// surface in this slice.
const SEATS: u8 = 2;

const DEALER_SEAT: u8 = 0;

/// Pure-Rust handle for a single hand. Native tests drive this
/// directly; the WASM surface is a thin wrapper that converts
/// to and from `JsValue` through `serde_wasm_bindgen`.
pub struct Game {
    rules: StandardConga,
    state: State,
    chance: RandomChance<ChaCha8Rng>,
    seed: u64,
    actions: Vec<Action>,
    starting_scores: Vec<i32>,
    dealer: Seat,
}

/// Replay snapshot returned by `replay_log_to_step`.
///
/// `observations_per_seat` has one entry per seat in the hand so the
/// replay viewer can render every hand (including hidden information
/// now that the game is over) by composing the individual views.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplaySnapshot {
    pub step: usize,
    pub observations_per_seat: Vec<Observation>,
    pub current_seat: u8,
    pub hand_result: Option<HandResult>,
}

#[derive(Debug)]
pub enum GameError {
    UnknownRules(String),
    UnknownAgent(String),
    SeatOutOfRange(u8, u8),
    StepOutOfRange { step: usize, max_step: usize },
    RulesetMismatch(String),
    IllegalAction(String),
    HandAlreadyEnded,
    NoLegalActions,
    JsonParse(String),
}

const WASM_AGENT_WHITELIST: &[&str] = &[
    "random",
    "greedy",
    "rule-based",
    "score-aware",
    "clean-split-close",
];

mod error_impl {
    use super::GameError;
    use std::error::Error;
    use std::fmt;

    impl Error for GameError {}

    impl fmt::Display for GameError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                GameError::UnknownRules(id) => write!(f, "unknown rules id: {id}"),
                GameError::UnknownAgent(name) => {
                    write!(f, "unknown or deferred agent at m11 slice 1: {name}")
                }
                GameError::SeatOutOfRange(seat, seats) => {
                    write!(f, "seat {seat} out of range for a {seats}-seat table")
                }
                GameError::StepOutOfRange { step, max_step } => {
                    write!(f, "replay step {step} out of range (max {max_step})")
                }
                GameError::RulesetMismatch(id) => {
                    write!(
                        f,
                        "rules in the log do not match the current ruleset ({id})"
                    )
                }
                GameError::IllegalAction(msg) => write!(f, "illegal action: {msg}"),
                GameError::HandAlreadyEnded => {
                    f.write_str("cannot act: the hand has already ended")
                }
                GameError::NoLegalActions => {
                    f.write_str("cannot act: engine produced no legal actions")
                }
                GameError::JsonParse(msg) => write!(f, "failed to parse JSON: {msg}"),
            }
        }
    }
}

impl Game {
    /// Start a fresh 2-seat hand of the given ruleset with the given
    /// seed, zero starting scores and seat-0 dealer. Only
    /// `conga-standard` is known to this slice.
    pub fn new(seed: u64, rules_id: &str) -> Result<Self, GameError> {
        Self::new_with_scores(seed, rules_id, vec![0i32; SEATS as usize], DEALER_SEAT)
    }

    /// Start a fresh hand of the given ruleset with the given seed,
    /// pre-set match scores and dealer. The JS `/play` controller
    /// uses this to open the next hand of a match-to-100 run from
    /// the accumulated scores and the rotated dealer seat (slice 4).
    pub fn new_with_scores(
        seed: u64,
        rules_id: &str,
        starting_scores: Vec<i32>,
        dealer_seat: u8,
    ) -> Result<Self, GameError> {
        if rules_id != "conga-standard" {
            return Err(GameError::UnknownRules(rules_id.to_string()));
        }
        if starting_scores.len() != SEATS as usize {
            return Err(GameError::SeatOutOfRange(
                starting_scores.len() as u8,
                SEATS,
            ));
        }
        if dealer_seat >= SEATS {
            return Err(GameError::SeatOutOfRange(dealer_seat, SEATS));
        }
        let rules = StandardConga::new();
        let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seed));
        let dealer = Seat::new(dealer_seat);
        let state = rules.new_hand(&starting_scores, dealer, &mut chance);
        Ok(Game {
            rules,
            state,
            chance,
            seed,
            actions: Vec::new(),
            starting_scores,
            dealer,
        })
    }

    pub fn legal_actions(&self) -> Vec<Action> {
        let mut out: ActionList = Vec::new();
        self.rules.legal_actions(&self.state, &mut out);
        out
    }

    pub fn observation(&self, seat: u8) -> Result<Observation, GameError> {
        if seat >= SEATS {
            return Err(GameError::SeatOutOfRange(seat, SEATS));
        }
        Ok(self.rules.observe(&self.state, Seat::new(seat)))
    }

    pub fn current_seat(&self) -> Seat {
        self.rules.observe(&self.state, Seat::new(0)).current_seat
    }

    pub fn hand_result(&self) -> Option<HandResult> {
        self.rules.hand_result(&self.state)
    }

    /// Apply `action` to the current state.
    ///
    /// Returns the observation of whichever seat now holds the turn
    /// (or the seat that just acted, if the hand finished on this
    /// action). Rejects an action that is not in the current legal
    /// set rather than letting the rules panic.
    pub fn submit_action(&mut self, action: Action) -> Result<Observation, GameError> {
        if self.rules.hand_result(&self.state).is_some() {
            return Err(GameError::HandAlreadyEnded);
        }
        let legal = self.legal_actions();
        if legal.is_empty() {
            return Err(GameError::NoLegalActions);
        }
        if !legal.contains(&action) {
            return Err(GameError::IllegalAction(format!("{action:?}")));
        }

        let mut events_buf: Vec<Event> = Vec::new();
        self.rules.apply(
            &mut self.state,
            action.clone(),
            &mut self.chance,
            &mut events_buf,
        );
        self.actions.push(action);

        Ok(self.rules.observe(&self.state, self.current_seat()))
    }

    /// Ask one of the m6-era baseline agents to pick an action for
    /// the current seat. Does not apply the action; the caller is
    /// expected to call `submit_action` with the returned value.
    pub fn request_ai_move(&self, agent_name: &str) -> Result<Action, GameError> {
        if !WASM_AGENT_WHITELIST.contains(&agent_name) {
            return Err(GameError::UnknownAgent(agent_name.to_string()));
        }
        let agent_seed = agent_seed_for(self.seed, self.actions.len());
        let mut agent = build_wasm_agent(agent_name, agent_seed).ok_or_else(|| {
            // Would only trigger if the whitelist and the dispatcher
            // disagreed; keep as a defensive branch.
            GameError::UnknownAgent(agent_name.to_string())
        })?;
        let obs = self.rules.observe(&self.state, self.current_seat());
        let legal = self.legal_actions();
        if legal.is_empty() {
            return Err(GameError::NoLegalActions);
        }
        Ok(agent.act(&obs, &legal))
    }

    /// Serialize the hand as a replayable log.
    pub fn log(&self) -> GameLog {
        GameLog {
            ruleset_id: self.rules.id(),
            seats: SEATS,
            dealer: self.dealer,
            starting_scores: self.starting_scores.clone(),
            actions: self.actions.clone(),
            shuffles: self.chance.shuffles.clone(),
        }
    }
}

/// Replay a serialized hand log to step `step` and return the
/// per-seat observation snapshot. `step` counts applied actions:
/// `0` is the state right after dealing, `log.actions.len()` is the
/// terminal state.
pub fn replay_log_to_step_inner(log_json: &str, step: usize) -> Result<ReplaySnapshot, GameError> {
    let log: GameLog =
        serde_json::from_str(log_json).map_err(|e| GameError::JsonParse(e.to_string()))?;
    let rules = StandardConga::new();
    if log.ruleset_id != rules.id() {
        return Err(GameError::RulesetMismatch(log.ruleset_id.name.to_string()));
    }
    let max_step = log.actions.len();
    if step > max_step {
        return Err(GameError::StepOutOfRange { step, max_step });
    }
    let replayed = replay(&rules, &log);
    let state = &replayed.states[step];
    let observations_per_seat = (0..log.seats)
        .map(|seat| rules.observe(state, Seat::new(seat)))
        .collect();
    let current_seat = rules.observe(state, Seat::new(0)).current_seat.index();
    Ok(ReplaySnapshot {
        step,
        observations_per_seat,
        current_seat,
        hand_result: rules.hand_result(state),
    })
}

/// Derive a per-decision agent seed from the game seed and the number
/// of actions taken so far. Keeps `request_ai_move` deterministic: the
/// same handle state yields the same chosen action, and advancing the
/// hand changes the seed so a stateful agent sees fresh randomness
/// next decision.
fn agent_seed_for(game_seed: u64, decision_index: usize) -> u64 {
    game_seed.wrapping_add(decision_index as u64)
}

fn build_wasm_agent(name: &str, seed: u64) -> Option<Box<dyn Player>> {
    match name {
        "random" => Some(Box::new(RandomPlayer::from_seed(seed))),
        "greedy" => Some(Box::new(GreedyPlayer::new())),
        "rule-based" => Some(Box::new(RuleBasedPlayer::new())),
        "score-aware" => Some(Box::new(ScoreAwarePlayer::new(
            DEFAULT_SCORE_AWARE_SAMPLES,
            seed,
        ))),
        "clean-split-close" => Some(Box::new(CleanSplitCloseWrapper::new(
            RuleBasedPlayer::new(),
            DEFAULT_CLEAN_SPLIT_SAMPLES,
            seed,
        ))),
        _ => None,
    }
}

/// The names the WASM slice-1 build accepts in `request_ai_move`.
pub fn wasm_agent_names() -> &'static [&'static str] {
    WASM_AGENT_WHITELIST
}

// ----- JS surface --------------------------------------------------

/// Opaque handle passed back and forth across the WASM boundary.
#[wasm_bindgen]
pub struct JsGameHandle {
    inner: Game,
}

#[wasm_bindgen]
pub fn new_game(seed: u64, rules_id: &str) -> Result<JsGameHandle, JsValue> {
    Game::new(seed, rules_id)
        .map(|inner| JsGameHandle { inner })
        .map_err(err_to_js)
}

/// Start a hand from caller-supplied match scores and dealer seat.
/// Used by the `/play` controller to open the next hand of a
/// match-to-100 after accumulating the previous `HandResult` into
/// the match scores (slice 4).
#[wasm_bindgen]
pub fn new_game_with_scores(
    seed: u64,
    rules_id: &str,
    scores: JsValue,
    dealer_seat: u8,
) -> Result<JsGameHandle, JsValue> {
    let scores: Vec<i32> = serde_wasm_bindgen::from_value(scores)
        .map_err(|e| JsValue::from_str(&format!("decode scores: {e}")))?;
    Game::new_with_scores(seed, rules_id, scores, dealer_seat)
        .map(|inner| JsGameHandle { inner })
        .map_err(err_to_js)
}

#[wasm_bindgen]
pub fn legal_actions(h: &JsGameHandle) -> Result<JsValue, JsValue> {
    let actions = h.inner.legal_actions();
    serde_wasm_bindgen::to_value(&actions).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn submit_action(h: &mut JsGameHandle, action: JsValue) -> Result<JsValue, JsValue> {
    let action: Action = serde_wasm_bindgen::from_value(action)
        .map_err(|e| JsValue::from_str(&format!("decode Action: {e}")))?;
    let obs = h.inner.submit_action(action).map_err(err_to_js)?;
    serde_wasm_bindgen::to_value(&obs).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn observation(h: &JsGameHandle, seat: u8) -> Result<JsValue, JsValue> {
    let obs = h.inner.observation(seat).map_err(err_to_js)?;
    serde_wasm_bindgen::to_value(&obs).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn request_ai_move(h: &JsGameHandle, agent_name: &str) -> Result<JsValue, JsValue> {
    let action = h.inner.request_ai_move(agent_name).map_err(err_to_js)?;
    serde_wasm_bindgen::to_value(&action).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn replay_log_to_step(log: &str, step: usize) -> Result<JsValue, JsValue> {
    let snapshot = replay_log_to_step_inner(log, step).map_err(err_to_js)?;
    serde_wasm_bindgen::to_value(&snapshot).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// JS-callable version of `wasm_agent_names`, since slices beyond
/// slice 1 will add names here as m7 / m9 agents become available.
#[wasm_bindgen]
pub fn agent_names() -> Result<JsValue, JsValue> {
    serde_wasm_bindgen::to_value(WASM_AGENT_WHITELIST)
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Whose turn is it on this handle. Thin convenience so the JS layer
/// doesn't have to fish it out of an observation.
#[wasm_bindgen]
pub fn current_seat(h: &JsGameHandle) -> u8 {
    h.inner.current_seat().index()
}

/// The hand's result once the hand is terminal, or `null`.
#[wasm_bindgen]
pub fn hand_result(h: &JsGameHandle) -> Result<JsValue, JsValue> {
    let result = h.inner.hand_result();
    serde_wasm_bindgen::to_value(&result).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Dump the handle's log as JSON so the caller can save or replay it.
#[wasm_bindgen]
pub fn game_log_json(h: &JsGameHandle) -> Result<String, JsValue> {
    let log = h.inner.log();
    serde_json::to_string(&log).map_err(|e| JsValue::from_str(&e.to_string()))
}

fn err_to_js(e: GameError) -> JsValue {
    JsValue::from_str(&e.to_string())
}
