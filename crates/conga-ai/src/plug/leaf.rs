//! Leaf evaluators (D66). A `LeafEvaluator` produces a value in equity
//! units at a leaf state visited by a `Search`. PIMC and ISMCTS call
//! this whenever they would otherwise inline a rollout to terminal; the
//! Phase B value-net leaf plugs in here.
//!
//! The leaf owns per-run counters (rollouts executed, terminal
//! breakdown) because the natural place to track them is where the
//! rollout happens. The composed player exposes them through getters
//! for the cost-metric reporting the m7/m8/m9 plans share.

use conga_core::{Action, ActionList, HandTerminal, Observation, RandomChance, RuleSet, Seat};
use conga_rules::{StandardConga, State};
use rand_chacha::ChaCha8Rng;
use rand_core::Rng;

use crate::belief::BeliefTracker;
use crate::close_helpers::own_close_delta;
use crate::equity::committed_table;
use crate::eval::BaselineAgent;
use crate::greedy::GreedyPlayer;
use crate::player::Player;
use crate::search::pimc::RolloutPolicy;

/// Produces a value in equity units at a leaf state. 2-player returns
/// are in `[0, 1]`; 3-to-4 player fallback returns a raw-points scalar.
pub trait LeafEvaluator: Send {
    /// Evaluate the leaf state from `own_seat`'s perspective. May mutate
    /// internal counters and the caller's chance source. The caller
    /// passes the same `chance` it used for the root-action apply so the
    /// RNG stream stays consistent with the pre-m9 PIMC / ISMCTS flow;
    /// equivalence tests pin this. `belief` is passed in for future
    /// evaluators (value-net leaf, oracle-guided leaf) that encode an
    /// observation; the rollout leaf ignores it.
    fn evaluate(
        &mut self,
        rules: &StandardConga,
        state: State,
        own_seat: Seat,
        chance: &mut RandomChance<ChaCha8Rng>,
        belief: &BeliefTracker,
    ) -> f64;

    /// Total number of leaf evaluations performed since construction.
    /// Reported by the composed player for the cost metric.
    fn rollouts(&self) -> u64 {
        0
    }

    /// Terminal breakdown. `rollouts` already includes these.
    fn stalemate_rollouts(&self) -> u64 {
        0
    }

    fn own_close_rollouts(&self) -> u64 {
        0
    }

    fn opp_close_rollouts(&self) -> u64 {
        0
    }
}

/// Plays a rollout with the configured `RolloutPolicy` to a terminal
/// and returns the equity label from `own_seat`'s perspective. The
/// equivalent of the pre-m9 PIMC / ISMCTS inlined rollout methods,
/// now once in one place.
#[derive(Debug, Clone)]
pub struct RolloutLeaf {
    policy: RolloutPolicy,
    opp_weight: f64,
    rollouts: u64,
    stalemate_rollouts: u64,
    own_close_rollouts: u64,
    opp_close_rollouts: u64,
}

impl RolloutLeaf {
    pub fn new(policy: RolloutPolicy) -> Self {
        Self {
            policy,
            opp_weight: 0.0,
            rollouts: 0,
            stalemate_rollouts: 0,
            own_close_rollouts: 0,
            opp_close_rollouts: 0,
        }
    }

    pub fn with_opponent_weight(mut self, w: f64) -> Self {
        self.opp_weight = w;
        self
    }

    pub fn policy(&self) -> RolloutPolicy {
        self.policy
    }

    pub fn opp_weight(&self) -> f64 {
        self.opp_weight
    }

    fn score_terminal(&self, state: &State, points: &[i32], own_seat: Seat) -> f64 {
        let own_idx = own_seat.index() as usize;
        if state.seats_count == 2 {
            let opp_idx = 1 - own_idx;
            let own_total = state.scores[own_idx] + points[own_idx];
            let opp_total = state.scores[opp_idx] + points[opp_idx];
            committed_table().lookup(own_total, opp_total) as f64
        } else {
            let own_points = points[own_idx] as f64;
            let opp_sum: f64 = points
                .iter()
                .enumerate()
                .filter_map(|(i, &p)| if i == own_idx { None } else { Some(p as f64) })
                .sum();
            -own_points + self.opp_weight * opp_sum
        }
    }
}

impl LeafEvaluator for RolloutLeaf {
    fn evaluate(
        &mut self,
        rules: &StandardConga,
        mut state: State,
        own_seat: Seat,
        chance: &mut RandomChance<ChaCha8Rng>,
        _belief: &BeliefTracker,
    ) -> f64 {
        let mut greedy = GreedyPlayer;
        let mut legal = ActionList::new();
        let mut events = Vec::new();
        let mut frozen: Vec<BaselineAgent> = match self.policy {
            RolloutPolicy::Frozen(name) => {
                let base = chance.rng.next_u64();
                (0..state.seats_count)
                    .map(|i| {
                        BaselineAgent::from_name(name, base.wrapping_add(i as u64))
                            .expect("frozen rollout policy names a known agent")
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        let value = loop {
            if let Some(result) = rules.hand_result(&state) {
                match result.terminal {
                    HandTerminal::Stalemate => self.stalemate_rollouts += 1,
                    HandTerminal::Closed => match result.closer {
                        Some(s) if s == own_seat => self.own_close_rollouts += 1,
                        Some(_) => self.opp_close_rollouts += 1,
                        None => {}
                    },
                }
                break self.score_terminal(&state, &result.points, own_seat);
            }

            legal.clear();
            rules.legal_actions(&state, &mut legal);
            if legal.is_empty() {
                break if state.seats_count == 2 { 0.5 } else { 0.0 };
            }
            let obs = rules.observe(&state, state.current_seat);
            let action = match self.policy {
                RolloutPolicy::Greedy => greedy.act(&obs, &legal),
                RolloutPolicy::Random => {
                    let idx = (chance.rng.next_u32() as usize) % legal.len();
                    legal[idx].clone()
                }
                RolloutPolicy::CleanSplit => {
                    let base = greedy.act(&obs, &legal);
                    if matches!(base, Action::Close(_)) {
                        best_close(&obs, &legal).unwrap_or(base)
                    } else {
                        base
                    }
                }
                RolloutPolicy::Frozen(_) => {
                    frozen[state.current_seat.index() as usize].act(&obs, &legal)
                }
            };
            events.clear();
            rules.apply(&mut state, action, chance, &mut events);
            for event in &events {
                for f in frozen.iter_mut() {
                    f.notify(event);
                }
            }
        };
        self.rollouts += 1;
        value
    }

    fn rollouts(&self) -> u64 {
        self.rollouts
    }

    fn stalemate_rollouts(&self) -> u64 {
        self.stalemate_rollouts
    }

    fn own_close_rollouts(&self) -> u64 {
        self.own_close_rollouts
    }

    fn opp_close_rollouts(&self) -> u64 {
        self.opp_close_rollouts
    }
}

/// Pick the clean-split close option: among legal `Close(card)` actions,
/// the one whose hand-after-close minimises [`own_close_delta`]. Shared
/// with `search::pimc::best_close`; this copy lives on the leaf side
/// because `RolloutLeaf` is where rollouts actually run post-A.2.
fn best_close(obs: &Observation, legal: &[Action]) -> Option<Action> {
    let mut best: Option<(Action, i32)> = None;
    for a in legal {
        if let Action::Close(c) = a {
            let mut hand_after = obs.own_hand;
            hand_after.remove(*c);
            let delta = own_close_delta(hand_after);
            if best.as_ref().is_none_or(|(_, b)| delta < *b) {
                best = Some((a.clone(), delta));
            }
        }
    }
    best.map(|(a, _)| a)
}
