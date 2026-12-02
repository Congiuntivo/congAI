//! Headless evaluation: play agents against each other without the
//! server/transport layer. The engine is driven directly via
//! `rules.legal_actions` → `agent.act` → `rules.apply`, which is fast
//! enough that the slice-6 regression tests can run thousands of
//! matches in a few seconds (D29).

use std::time::Duration;

use conga_core::{
    Action, Event, HandResult, MatchStatus, Observation, RandomChance, RuleSet, Seat,
};
use conga_server::MatchState;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;
use rayon::prelude::*;

use std::path::Path;

use crate::candidates::{CleanSplitCloseWrapper, DEFAULT_CLEAN_SPLIT_SAMPLES};
use crate::composed::ComposedPlayer;
use crate::greedy::GreedyPlayer;
use crate::player::Player;
use crate::plug::config::{ComposedConfig, ConfigError, build_player};
use crate::plug::leaf::RolloutLeaf;
use crate::plug::prior::UniformPrior;
use crate::policy::PolicyPlayer;
use crate::random::RandomPlayer;
use crate::rule_based::RuleBasedPlayer;
use crate::score_aware::{DEFAULT_SCORE_AWARE_SAMPLES, ScoreAwarePlayer};
use crate::search::{
    DEFAULT_ISMCTS_ITERATIONS, IsmctsSearch, PimcSearch, RolloutPolicy, SearchPlayer,
};
use crate::value_model::committed_v1;
use std::sync::Arc;

/// Final state of one head-to-head match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchOutcome {
    pub winner_seat: Option<Seat>,
    pub final_scores: Vec<i32>,
    pub hands_played: u32,
    /// Total number of `act` calls across every seat during the match.
    pub decisions: u64,
}

impl MatchOutcome {
    /// `true` if the seat-0 player won this match.
    pub fn seat_0_won(&self) -> bool {
        self.winner_seat == Some(Seat::new(0))
    }
}

/// Outcome of a pair of matches on the same seed with seats swapped.
/// `a_on_seat_0` is the match where builder A played seat 0 and B
/// played seat 1; `a_on_seat_1` is the mirror.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedResult {
    pub a_on_seat_0: MatchOutcome,
    pub a_on_seat_1: MatchOutcome,
}

impl PairedResult {
    /// Number of matches in this pair that agent A won (0, 1 or 2).
    pub fn a_wins(&self) -> u32 {
        let mut w = 0;
        if self.a_on_seat_0.winner_seat == Some(Seat::new(0)) {
            w += 1;
        }
        if self.a_on_seat_1.winner_seat == Some(Seat::new(1)) {
            w += 1;
        }
        w
    }

    /// Number of matches in this pair that agent B won.
    pub fn b_wins(&self) -> u32 {
        let mut w = 0;
        if self.a_on_seat_0.winner_seat == Some(Seat::new(1)) {
            w += 1;
        }
        if self.a_on_seat_1.winner_seat == Some(Seat::new(0)) {
            w += 1;
        }
        w
    }
}

/// Play one match head-to-head from the default (all-zero) starting
/// scores: seat 0 is driven by `a`, seat 1 by `b`. Returns a
/// `MatchOutcome` once `match_status` reports a winner. Thin wrapper
/// over [`run_match_from`].
pub fn run_match<R, A, B>(
    rules: &R,
    a: &mut A,
    b: &mut B,
    starting_dealer: Seat,
    seed: u64,
) -> MatchOutcome
where
    R: RuleSet,
    A: Player,
    B: Player,
{
    run_match_from(rules, a, b, MatchState::new(2, starting_dealer), seed)
}

/// Play one match head-to-head starting from the given [`MatchState`]
/// (scores, dealer, status). Used by the m5 equity-table build to
/// sample matches that start from an arbitrary score pair. The caller
/// is responsible for passing a state whose `status` is `InProgress`;
/// a terminal state short-circuits to a vacuous outcome below.
pub fn run_match_from<R, A, B>(
    rules: &R,
    a: &mut A,
    b: &mut B,
    mut match_state: MatchState,
    seed: u64,
) -> MatchOutcome
where
    R: RuleSet,
    A: Player,
    B: Player,
{
    let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seed));
    let mut decisions: u64 = 0;
    let mut actions_buf: Vec<Action> = Vec::new();
    let mut events_buf: Vec<Event> = Vec::new();

    while !match_state.is_finished() {
        let mut state = rules.new_hand(&match_state.scores, match_state.dealer, &mut chance);

        loop {
            if let Some(result) = rules.hand_result(&state) {
                match_state.finish_hand(rules, &result);
                deliver_hand_ended(a, b, &result);
                break;
            }

            // Peek the current seat via a single observation then build
            // the real one from the seat's perspective.
            let peek = rules.observe(&state, Seat::new(0));
            let current = peek.current_seat;
            let obs = if current.index() == 0 {
                peek
            } else {
                rules.observe(&state, current)
            };

            actions_buf.clear();
            rules.legal_actions(&state, &mut actions_buf);
            assert!(
                !actions_buf.is_empty(),
                "engine produced no legal actions mid-hand"
            );

            let action = match current.index() {
                0 => a.act(&obs, &actions_buf),
                1 => b.act(&obs, &actions_buf),
                _ => unreachable!("run_match only supports 2 seats"),
            };
            decisions += 1;

            events_buf.clear();
            rules.apply(&mut state, action, &mut chance, &mut events_buf);

            for event in &events_buf {
                a.notify(event);
                b.notify(event);
            }
        }
    }

    let winner_seat = match match_state.status {
        MatchStatus::Winner(w) => Some(w),
        MatchStatus::InProgress => None,
    };

    MatchOutcome {
        winner_seat,
        final_scores: match_state.scores,
        hands_played: match_state.hands_played,
        decisions,
    }
}

fn deliver_hand_ended<A: Player, B: Player>(a: &mut A, b: &mut B, result: &HandResult) {
    let evt = Event::HandEnded(result.clone());
    a.notify(&evt);
    b.notify(&evt);
}

/// Play the same match twice with the same seed, swapping seats
/// between agent A and agent B. Each call to the builders yields a
/// fresh player instance so cross-match state does not leak.
pub fn run_paired<R, FA, FB, A, B>(
    rules: &R,
    mut builder_a: FA,
    mut builder_b: FB,
    starting_dealer: Seat,
    seed: u64,
) -> PairedResult
where
    R: RuleSet,
    FA: FnMut() -> A,
    FB: FnMut() -> B,
    A: Player,
    B: Player,
{
    let mut a1 = builder_a();
    let mut b1 = builder_b();
    let m1 = run_match(rules, &mut a1, &mut b1, starting_dealer, seed);

    let mut a2 = builder_a();
    let mut b2 = builder_b();
    // On the second match, agent B plays seat 0 and agent A plays
    // seat 1 — i.e. the seats swap.
    let m2 = run_match(rules, &mut b2, &mut a2, starting_dealer, seed);

    PairedResult {
        a_on_seat_0: m1,
        a_on_seat_1: m2,
    }
}

/// Cap on hands per match for the N-seat harness (D63). A match whose
/// every hand stalemates never moves a score, so nobody is ever
/// eliminated and `match_status` never reports a winner; the cap turns
/// that into a reported `winner_seat: None` rather than a hang. The m8
/// slice-1 audit measured a mean of 14.3 hands at 4 seats, so this is a
/// guard and not a limit that binds in practice.
pub const DEFAULT_MAX_HANDS: u32 = 500;

/// Play one match with `players.len()` seats, where table seat *i* is
/// driven by `players[i]`. Stops when `match_status` reports a winner,
/// or when `max_hands` hands have been played, in which case
/// `winner_seat` is `None` (D63).
///
/// Each hand is dealt only to the seats still at the table, so an
/// eliminated seat stops being dealt in and the hand shrinks (C5). Agent
/// identity follows the *table* seat: hand seat *i* of a shrunken hand
/// is routed to whichever player still sits at the matching table seat,
/// and only the seats in the hand are notified of its events.
///
/// With two players this returns exactly what [`run_match`] returns for
/// the same seed and dealer, which is what keeps the m3, m5 and m6
/// regressions meaning what they meant. `run_match_n_matches_run_match`
/// in `tests/eval_n_seat.rs` pins that.
pub fn run_match_n<R>(
    rules: &R,
    players: &mut [&mut dyn Player],
    starting_dealer: Seat,
    seed: u64,
    max_hands: u32,
) -> MatchOutcome
where
    R: RuleSet,
{
    let seats_count = players.len();
    assert!(
        (2..=4).contains(&seats_count),
        "run_match_n supports 2 to 4 seats, got {seats_count}"
    );

    let mut match_state = MatchState::new(seats_count as u8, starting_dealer);
    let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seed));
    let mut decisions: u64 = 0;
    let mut actions_buf: Vec<Action> = Vec::new();
    let mut events_buf: Vec<Event> = Vec::new();

    while !match_state.is_finished() && match_state.hands_played < max_hands {
        let seated: Vec<Seat> = match_state.active_seats().to_vec();
        let mut state = rules.new_hand(
            &match_state.active_scores(),
            match_state.hand_dealer(),
            &mut chance,
        );

        loop {
            if let Some(result) = rules.hand_result(&state) {
                match_state.finish_hand(rules, &result);
                let event = Event::HandEnded(result);
                for seat in &seated {
                    players[seat.index() as usize].notify(&event);
                }
                break;
            }

            // Peek the current seat via a single observation then build
            // the real one from that seat's perspective.
            let peek = rules.observe(&state, Seat::new(0));
            let current = peek.current_seat;
            let obs = if current.index() == 0 {
                peek
            } else {
                rules.observe(&state, current)
            };

            actions_buf.clear();
            rules.legal_actions(&state, &mut actions_buf);
            assert!(
                !actions_buf.is_empty(),
                "engine produced no legal actions mid-hand"
            );

            let acting = seated[current.index() as usize];
            let action = players[acting.index() as usize].act(&obs, &actions_buf);
            decisions += 1;

            events_buf.clear();
            rules.apply(&mut state, action, &mut chance, &mut events_buf);

            for event in &events_buf {
                for seat in &seated {
                    players[seat.index() as usize].notify(event);
                }
            }
        }
    }

    let winner_seat = match match_state.status {
        MatchStatus::Winner(w) => Some(w),
        MatchStatus::InProgress => None,
    };

    MatchOutcome {
        winner_seat,
        final_scores: match_state.scores,
        hands_played: match_state.hands_played,
        decisions,
    }
}

/// One rotation of the N-seat protocol (D63): the same deal seed played
/// `seats_count` times, with a single copy of the solo agent moved
/// through every seat while the remaining seats hold copies of the field
/// agent. `solo_outcomes[i]` is the match in which the solo agent sat at
/// seat `i`.
///
/// Only the solo agent's seat index varies because the field copies are
/// interchangeable, so `N` matches cover the protocol rather than `N!`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationResult {
    pub seats_count: u8,
    pub solo_outcomes: Vec<MatchOutcome>,
}

impl RotationResult {
    /// `true` if the solo agent won the match it played on `seat`.
    pub fn solo_won_on_seat(&self, seat: u8) -> bool {
        match self.solo_outcomes.get(seat as usize) {
            Some(outcome) => outcome.winner_seat == Some(Seat::new(seat)),
            None => false,
        }
    }

    /// Matches in this rotation won by the solo agent (0 to `seats_count`).
    pub fn solo_wins(&self) -> u32 {
        (0..self.seats_count)
            .filter(|&seat| self.solo_won_on_seat(seat))
            .count() as u32
    }

    /// Matches won by one of the field copies.
    pub fn field_wins(&self) -> u32 {
        (0..self.seats_count)
            .filter(|&seat| match self.solo_outcomes.get(seat as usize) {
                Some(outcome) => {
                    outcome.winner_seat.is_some() && outcome.winner_seat != Some(Seat::new(seat))
                }
                None => false,
            })
            .count() as u32
    }

    /// Matches that hit the hands cap without a winner.
    pub fn draws(&self) -> u32 {
        self.solo_outcomes
            .iter()
            .filter(|outcome| outcome.winner_seat.is_none())
            .count() as u32
    }
}

/// Play one rotation: `seats_count` matches on the same deal seed, with
/// one copy of the solo agent rotated through every seat and the other
/// seats filled with fresh copies of the field agent. Every match gets
/// freshly built players so no state leaks between rotations.
pub fn run_rotation_n<R, FS, FF, S, F>(
    rules: &R,
    mut builder_solo: FS,
    mut builder_field: FF,
    seats_count: u8,
    starting_dealer: Seat,
    seed: u64,
    max_hands: u32,
) -> RotationResult
where
    R: RuleSet,
    FS: FnMut() -> S,
    FF: FnMut() -> F,
    S: Player,
    F: Player,
{
    let mut solo_outcomes = Vec::with_capacity(seats_count as usize);

    for solo_seat in 0..seats_count {
        let mut solo = builder_solo();
        let mut field: Vec<F> = (0..seats_count - 1).map(|_| builder_field()).collect();

        let mut players: Vec<&mut dyn Player> =
            field.iter_mut().map(|p| p as &mut dyn Player).collect();
        players.insert(solo_seat as usize, &mut solo);

        solo_outcomes.push(run_match_n(
            rules,
            &mut players,
            starting_dealer,
            seed,
            max_hands,
        ));
    }

    RotationResult {
        seats_count,
        solo_outcomes,
    }
}

/// How a batch of rotations is laid out. Bundled because the five
/// values travel together from the CLI and the regressions down into
/// [`run_rotation_batch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RotationBatch {
    pub seats_count: u8,
    /// Deals. Each one is played `seats_count` times, so the batch is
    /// `rotations * seats_count` matches.
    pub rotations: u32,
    pub start_seed: u64,
    pub starting_dealer: Seat,
    pub max_hands: u32,
}

impl RotationBatch {
    /// `rotations` deals at `seats_count` seats from `start_seed`, with
    /// seat 0 dealing and the default hands cap.
    pub fn new(seats_count: u8, rotations: u32, start_seed: u64) -> Self {
        RotationBatch {
            seats_count,
            rotations,
            start_seed,
            starting_dealer: Seat::new(0),
            max_hands: DEFAULT_MAX_HANDS,
        }
    }

    /// Matches the batch will play.
    pub fn matches(&self) -> u32 {
        self.rotations * self.seats_count as u32
    }
}

/// Play `batch.rotations` rotations on consecutive deal seeds. Deal
/// seed `i` is `start_seed + i`, matching [`run_batch`], so a batch at
/// one seat count and a batch at another share their deals as far as
/// the deal size allows.
pub fn run_rotation_batch<R, FS, FF, S, F>(
    rules: &R,
    mut builder_solo: FS,
    mut builder_field: FF,
    batch: RotationBatch,
) -> Vec<RotationResult>
where
    R: RuleSet,
    FS: FnMut() -> S,
    FF: FnMut() -> F,
    S: Player,
    F: Player,
{
    (0..batch.rotations)
        .map(|i| {
            run_rotation_n(
                rules,
                &mut builder_solo,
                &mut builder_field,
                batch.seats_count,
                batch.starting_dealer,
                batch.start_seed.wrapping_add(i as u64),
                batch.max_hands,
            )
        })
        .collect()
}

/// Aggregated statistics across a batch of rotations, reported per seat
/// so seat-position effects stay visible (design-doc gap #9). The null
/// hypothesis is the `1 / N` fair share rather than 0.5, because the
/// solo agent faces `N - 1` opponents (D63).
#[derive(Debug, Clone, PartialEq)]
pub struct RotationReport {
    pub seats_count: u8,
    /// Total matches folded in: `rotations * seats_count`.
    pub matches: u32,
    /// Matches played with the solo agent on each seat, indexed by seat.
    pub matches_by_seat: Vec<u32>,
    /// Matches the solo agent won, indexed by the seat it occupied.
    pub solo_wins_by_seat: Vec<u32>,
    pub solo_wins: u32,
    pub field_wins: u32,
    /// Matches that hit the hands cap with no winner.
    pub draws: u32,
    pub hands_per_match: f64,
    pub duration_ms: u64,
    pub decisions_per_second: f64,
}

impl RotationReport {
    /// The win rate expected if the solo agent were no better than the
    /// field: `1 / N`.
    pub fn fair_share(&self) -> f64 {
        if self.seats_count == 0 {
            0.0
        } else {
            1.0 / self.seats_count as f64
        }
    }

    pub fn solo_win_rate(&self) -> f64 {
        if self.matches == 0 {
            0.0
        } else {
            self.solo_wins as f64 / self.matches as f64
        }
    }

    /// 95% Wilson score interval on the solo agent's win rate.
    pub fn solo_win_rate_ci(&self) -> (f64, f64) {
        wilson_ci(self.solo_wins, self.matches, 1.96)
    }

    pub fn solo_win_rate_on_seat(&self, seat: u8) -> f64 {
        let (wins, played) = self.seat_counts(seat);
        if played == 0 {
            0.0
        } else {
            wins as f64 / played as f64
        }
    }

    /// 95% Wilson score interval on the solo agent's win rate while
    /// sitting at `seat`.
    pub fn solo_win_rate_ci_on_seat(&self, seat: u8) -> (f64, f64) {
        let (wins, played) = self.seat_counts(seat);
        wilson_ci(wins, played, 1.96)
    }

    /// `true` if the whole Wilson interval sits above the fair share, i.e.
    /// the solo agent is better than the field at the 95% level.
    pub fn beats_fair_share(&self) -> bool {
        self.solo_win_rate_ci().0 > self.fair_share()
    }

    /// `true` if the whole Wilson interval sits below the fair share.
    pub fn below_fair_share(&self) -> bool {
        self.solo_win_rate_ci().1 < self.fair_share()
    }

    fn seat_counts(&self, seat: u8) -> (u32, u32) {
        let wins = self
            .solo_wins_by_seat
            .get(seat as usize)
            .copied()
            .unwrap_or(0);
        let played = self
            .matches_by_seat
            .get(seat as usize)
            .copied()
            .unwrap_or(0);
        (wins, played)
    }
}

/// Fold a list of rotations plus the wall-clock duration into a
/// [`RotationReport`]. `seats_count` is passed explicitly so an empty
/// batch still reports a meaningful fair share.
pub fn report_from_rotations(
    seats_count: u8,
    rotations: &[RotationResult],
    duration: Duration,
) -> RotationReport {
    let n = seats_count as usize;
    let mut matches_by_seat = vec![0u32; n];
    let mut solo_wins_by_seat = vec![0u32; n];
    let mut field_wins = 0u32;
    let mut draws = 0u32;
    let mut total_hands: u64 = 0;
    let mut total_decisions: u64 = 0;

    for rotation in rotations {
        assert_eq!(
            rotation.seats_count, seats_count,
            "rotation batch mixes seat counts"
        );
        for seat in 0..seats_count {
            let Some(outcome) = rotation.solo_outcomes.get(seat as usize) else {
                continue;
            };
            matches_by_seat[seat as usize] += 1;
            match outcome.winner_seat {
                Some(w) if w == Seat::new(seat) => solo_wins_by_seat[seat as usize] += 1,
                Some(_) => field_wins += 1,
                None => draws += 1,
            }
            total_hands += outcome.hands_played as u64;
            total_decisions += outcome.decisions;
        }
    }

    let matches: u32 = matches_by_seat.iter().sum();
    let solo_wins: u32 = solo_wins_by_seat.iter().sum();
    let duration_s = duration.as_secs_f64().max(1e-9);

    RotationReport {
        seats_count,
        matches,
        matches_by_seat,
        solo_wins_by_seat,
        solo_wins,
        field_wins,
        draws,
        hands_per_match: if matches > 0 {
            total_hands as f64 / matches as f64
        } else {
            0.0
        },
        duration_ms: duration.as_millis() as u64,
        decisions_per_second: total_decisions as f64 / duration_s,
    }
}

/// Enum over the baseline agents so the `conga-cli eval` dispatcher
/// (and tests) can pick one by name without monomorphising for every
/// (A, B) pair. Each variant wraps a concrete `Player`; the trait impl
/// just forwards.
pub enum BaselineAgent {
    // `RandomPlayer<ChaCha8Rng>` is ~304 bytes because ChaCha8 keeps a
    // block buffer; the other variants are tiny. Box it to keep the
    // enum compact and avoid clippy's large-variant warning.
    Random(Box<RandomPlayer<ChaCha8Rng>>),
    Greedy(GreedyPlayer),
    RuleBased(RuleBasedPlayer),
    Search(Box<SearchPlayer>),
    ScoreAware(Box<ScoreAwarePlayer>),
    CleanSplitClose(Box<CleanSplitCloseWrapper<RuleBasedPlayer>>),
    /// Policy clone of the ladder-top agents using the committed m7
    /// policy model (slice 5c). One NN forward per decision, no search.
    Policy(Box<PolicyPlayer>),
    /// Anything built from the m9 plug surface (D66): a `ComposedPlayer`
    /// with some choice of search, leaf and prior behind a `Box<dyn
    /// Player>`. Current `from_name` entries: `ismcts`, `ismcts-cs`,
    /// `ismcts-gr`, `pimc-plug`, `pimc-plug-cs`. A.3 adds file-backed
    /// configs for arbitrary (search, leaf, prior) triples.
    Configured(Box<dyn Player>),
}

/// Default number of belief-sampled worlds the search expands per act
/// call. Used by [`BaselineAgent::from_name`] when the caller does not
/// override it. See D33.
pub const DEFAULT_SEARCH_SAMPLES: u32 = 50;

impl BaselineAgent {
    /// `name` is one of `random`, `greedy`, `rule-based`, `search`, `score-aware`.
    /// `seed` drives the random agent's RNG and the search agent's
    /// belief sampling + rollout RNG. The search agent uses
    /// [`DEFAULT_SEARCH_SAMPLES`]; for a custom count see
    /// [`BaselineAgent::from_name_with_samples`].
    pub fn from_name(name: &str, seed: u64) -> Option<Self> {
        Self::from_name_with_samples(name, seed, DEFAULT_SEARCH_SAMPLES)
    }

    pub fn from_name_with_samples(name: &str, seed: u64, samples: u32) -> Option<Self> {
        match name {
            "random" => Some(BaselineAgent::Random(Box::new(RandomPlayer::from_seed(
                seed,
            )))),
            "greedy" => Some(BaselineAgent::Greedy(GreedyPlayer::new())),
            "rule-based" => Some(BaselineAgent::RuleBased(RuleBasedPlayer::new())),
            "search" => Some(BaselineAgent::Search(Box::new(SearchPlayer::new(
                samples, seed,
            )))),
            "score-aware" => {
                // The `samples` CLI flag doubles up: for `search` it's
                // the rollout count, for `score-aware` it's the Close-
                // gate belief samples. Use its value if it's not the
                // search default; otherwise use the score-aware
                // default so the common case stays sane.
                let k = if samples == DEFAULT_SEARCH_SAMPLES {
                    DEFAULT_SCORE_AWARE_SAMPLES
                } else {
                    samples
                };
                Some(BaselineAgent::ScoreAware(Box::new(ScoreAwarePlayer::new(
                    k, seed,
                ))))
            }
            "clean-split-close" => {
                let k = if samples == DEFAULT_SEARCH_SAMPLES {
                    DEFAULT_CLEAN_SPLIT_SAMPLES
                } else {
                    samples
                };
                Some(BaselineAgent::CleanSplitClose(Box::new(
                    CleanSplitCloseWrapper::new(RuleBasedPlayer::new(), k, seed),
                )))
            }
            "policy" => {
                let model = Arc::new(committed_v1().clone());
                Some(BaselineAgent::Policy(Box::new(PolicyPlayer::new(model))))
            }
            "search-cs" => Some(BaselineAgent::Search(Box::new(
                SearchPlayer::new(samples, seed).with_rollout_policy(RolloutPolicy::CleanSplit),
            ))),
            // The D64 best-response probe: PIMC whose rollouts are played
            // by frozen `clean-split-close` on every seat, so the search
            // models the agent it is being measured against instead of
            // assuming greedy. 2-player only, because its rollout policy
            // is (D62).
            "search-br" => Some(BaselineAgent::Search(Box::new(
                SearchPlayer::new(samples, seed)
                    .with_rollout_policy(RolloutPolicy::Frozen("clean-split-close")),
            ))),
            // m9 plug-surface shortcuts (D66). "ismcts" and "ismcts-cs"
            // are the primary Phase A references; the rest are available
            // for ablations. `samples` is ignored by the ISMCTS variants
            // (their budget is the iteration count, hard-wired to
            // `DEFAULT_ISMCTS_ITERATIONS`); A.3's `bench-agent` CLI will
            // expose the budget as a config knob.
            "ismcts" => Some(BaselineAgent::Configured(Box::new(ComposedPlayer::new(
                seed,
                IsmctsSearch::new(DEFAULT_ISMCTS_ITERATIONS),
                RolloutLeaf::new(RolloutPolicy::CleanSplit),
                UniformPrior::new(),
            )))),
            "ismcts-cs" => Some(BaselineAgent::Configured(Box::new(ComposedPlayer::new(
                seed,
                IsmctsSearch::new(DEFAULT_ISMCTS_ITERATIONS),
                RolloutLeaf::new(RolloutPolicy::CleanSplit),
                UniformPrior::new(),
            )))),
            "ismcts-gr" => Some(BaselineAgent::Configured(Box::new(ComposedPlayer::new(
                seed,
                IsmctsSearch::new(DEFAULT_ISMCTS_ITERATIONS),
                RolloutLeaf::new(RolloutPolicy::Greedy),
                UniformPrior::new(),
            )))),
            // `pimc-plug` and `pimc-plug-cs` go through the composed
            // player with `PimcSearch`. They are byte-equivalent to
            // `search` and `search-cs` respectively (equivalence tests
            // in `tests/compose_equivalence.rs` pin this), and useful
            // as ablation anchors on the plug surface itself.
            "pimc-plug" => Some(BaselineAgent::Configured(Box::new(ComposedPlayer::new(
                seed,
                PimcSearch::new(samples),
                RolloutLeaf::new(RolloutPolicy::Greedy),
                UniformPrior::new(),
            )))),
            "pimc-plug-cs" => Some(BaselineAgent::Configured(Box::new(ComposedPlayer::new(
                seed,
                PimcSearch::new(samples),
                RolloutLeaf::new(RolloutPolicy::CleanSplit),
                UniformPrior::new(),
            )))),
            _ => None,
        }
    }

    /// Load a TOML `ComposedConfig` from `path` and build a
    /// `BaselineAgent::Configured(Box<dyn Player>)` from it. A.3
    /// introduces this as the file-backed complement to
    /// [`BaselineAgent::from_name`]; the CLI routes anything that looks
    /// like a path (contains `/` or ends in `.toml`) through this
    /// factory and everything else through `from_name`.
    pub fn from_path(path: &Path, seed: u64) -> Result<Self, ConfigError> {
        let config = ComposedConfig::load(path)?;
        let player = build_player(&config, seed)?;
        Ok(BaselineAgent::Configured(player))
    }

    /// Can the agent called `name` play at a `seats`-seat table?
    ///
    /// `score-aware` and `clean-split-close` read the 2-player match
    /// equity table, so they are 2-player only (D62) and panic through
    /// [`crate::equity::require_two_seats`] if asked to act at a bigger
    /// table. A caller that takes both an agent name and a seat count
    /// from a user should check here first so the refusal is a message
    /// before the match rather than a panic during it. `search-br`
    /// inherits the restriction because `clean-split-close` is its
    /// rollout policy.
    pub fn supports_seats(name: &str, seats: usize) -> bool {
        seats == 2 || !matches!(name, "score-aware" | "clean-split-close" | "search-br")
    }

    pub fn names() -> &'static [&'static str] {
        &[
            "random",
            "greedy",
            "rule-based",
            "search",
            "score-aware",
            "clean-split-close",
            "policy",
            "search-cs",
            "search-br",
            "ismcts",
            "ismcts-cs",
            "ismcts-gr",
            "pimc-plug",
            "pimc-plug-cs",
        ]
    }
}

impl Player for BaselineAgent {
    fn act(&mut self, obs: &Observation, legal: &[Action]) -> Action {
        match self {
            BaselineAgent::Random(p) => p.act(obs, legal),
            BaselineAgent::Greedy(p) => p.act(obs, legal),
            BaselineAgent::RuleBased(p) => p.act(obs, legal),
            BaselineAgent::Search(p) => p.act(obs, legal),
            BaselineAgent::ScoreAware(p) => p.act(obs, legal),
            BaselineAgent::CleanSplitClose(p) => p.act(obs, legal),
            BaselineAgent::Policy(p) => p.act(obs, legal),
            BaselineAgent::Configured(p) => p.act(obs, legal),
        }
    }

    fn notify(&mut self, event: &Event) {
        match self {
            BaselineAgent::Random(p) => p.notify(event),
            BaselineAgent::Greedy(p) => p.notify(event),
            BaselineAgent::RuleBased(p) => p.notify(event),
            BaselineAgent::Search(p) => p.notify(event),
            BaselineAgent::ScoreAware(p) => p.notify(event),
            BaselineAgent::CleanSplitClose(p) => p.notify(event),
            BaselineAgent::Policy(p) => p.notify(event),
            BaselineAgent::Configured(p) => p.notify(event),
        }
    }
}

/// Aggregated statistics across a batch of paired matches.
#[derive(Debug, Clone, PartialEq)]
pub struct EvalReport {
    pub games: u32,
    pub a_wins: u32,
    pub b_wins: u32,
    pub draws: u32,
    pub mean_a_score: f64,
    pub mean_b_score: f64,
    pub hands_per_match: f64,
    pub duration_ms: u64,
    pub decisions_per_second: f64,
}

impl EvalReport {
    pub fn a_win_rate(&self) -> f64 {
        if self.games == 0 {
            0.0
        } else {
            self.a_wins as f64 / self.games as f64
        }
    }

    /// 95% Wilson score interval on agent A's win rate.
    pub fn a_win_rate_ci(&self) -> (f64, f64) {
        wilson_ci(self.a_wins, self.games, 1.96)
    }
}

/// Fold a list of `PairedResult`s plus the wall-clock duration into an
/// `EvalReport`. Each pair contributes exactly two matches; agent A is
/// seat 0 in the first match and seat 1 in the second.
pub fn report_from_pairs(pairs: &[PairedResult], duration: Duration) -> EvalReport {
    let mut a_wins = 0u32;
    let mut b_wins = 0u32;
    let mut draws = 0u32;
    let mut a_score_sum: i64 = 0;
    let mut b_score_sum: i64 = 0;
    let mut total_hands: u64 = 0;
    let mut total_decisions: u64 = 0;

    for pair in pairs {
        // Match 1: A is seat 0, B is seat 1.
        match pair.a_on_seat_0.winner_seat {
            Some(s) if s == Seat::new(0) => a_wins += 1,
            Some(s) if s == Seat::new(1) => b_wins += 1,
            _ => draws += 1,
        }
        if pair.a_on_seat_0.final_scores.len() >= 2 {
            a_score_sum += pair.a_on_seat_0.final_scores[0] as i64;
            b_score_sum += pair.a_on_seat_0.final_scores[1] as i64;
        }
        total_hands += pair.a_on_seat_0.hands_played as u64;
        total_decisions += pair.a_on_seat_0.decisions;

        // Match 2: A is seat 1, B is seat 0.
        match pair.a_on_seat_1.winner_seat {
            Some(s) if s == Seat::new(1) => a_wins += 1,
            Some(s) if s == Seat::new(0) => b_wins += 1,
            _ => draws += 1,
        }
        if pair.a_on_seat_1.final_scores.len() >= 2 {
            a_score_sum += pair.a_on_seat_1.final_scores[1] as i64;
            b_score_sum += pair.a_on_seat_1.final_scores[0] as i64;
        }
        total_hands += pair.a_on_seat_1.hands_played as u64;
        total_decisions += pair.a_on_seat_1.decisions;
    }

    let games = (pairs.len() as u32).saturating_mul(2);
    let games_f = games as f64;
    let duration_s = duration.as_secs_f64().max(1e-9);

    EvalReport {
        games,
        a_wins,
        b_wins,
        draws,
        mean_a_score: if games > 0 {
            a_score_sum as f64 / games_f
        } else {
            0.0
        },
        mean_b_score: if games > 0 {
            b_score_sum as f64 / games_f
        } else {
            0.0
        },
        hands_per_match: if games > 0 {
            total_hands as f64 / games_f
        } else {
            0.0
        },
        duration_ms: duration.as_millis() as u64,
        decisions_per_second: total_decisions as f64 / duration_s,
    }
}

/// Wilson score interval. Returns `(lo, hi)` clamped to `[0.0, 1.0]`.
/// `wins` is the number of successes out of `n` trials; `z` is the
/// standard-normal critical value (use 1.96 for a 95% interval). On
/// `n == 0` returns the vacuous interval `(0.0, 1.0)` so callers do
/// not have to special-case empty samples.
pub fn wilson_ci(wins: u32, n: u32, z: f64) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let n = n as f64;
    let p = wins as f64 / n;
    let z2 = z * z;
    let denom = 1.0 + z2 / n;
    let center = (p + z2 / (2.0 * n)) / denom;
    let margin = (z / denom) * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    (
        (center - margin).clamp(0.0, 1.0),
        (center + margin).clamp(0.0, 1.0),
    )
}

/// Play `pairs` paired matches using consecutive seeds starting at
/// `start_seed`. Total matches = `2 * pairs`.
pub fn run_batch<R, FA, FB, A, B>(
    rules: &R,
    mut builder_a: FA,
    mut builder_b: FB,
    pairs: u32,
    start_seed: u64,
    starting_dealer: Seat,
) -> Vec<PairedResult>
where
    R: RuleSet,
    FA: FnMut() -> A,
    FB: FnMut() -> B,
    A: Player,
    B: Player,
{
    let mut out = Vec::with_capacity(pairs as usize);
    for i in 0..pairs {
        let seed = start_seed.wrapping_add(i as u64);
        let pair = run_paired(rules, &mut builder_a, &mut builder_b, starting_dealer, seed);
        out.push(pair);
    }
    out
}

/// Parallel twin of [`run_batch`]: rayon across pairs with the same
/// per-pair seeds (`start_seed.wrapping_add(i)`), the same fresh
/// player pair per match and the same result order, so the output is
/// bit-identical to the serial loop at equal seeds. The builders must
/// be `Fn` (every thread re-calls them) and are shared by reference,
/// which `run_paired`'s `FnMut` bound accepts because `&F: Fn` when
/// `F: Fn`.
///
/// D76: Phase A's search measurements run at ~1 decision/sec per side
/// (A.1's measurement: 100 paired deals ≈ 20 CPU-hours release), which
/// puts a 2000-paired-deal exit regression at ~10 days serial. The
/// D73 compute split (rayon across games) therefore applies to the
/// bench harness; the serial `run_batch` stays untouched so every m3
/// to m8 regression keeps its pinned streams.
pub fn run_batch_parallel<R, FA, FB, A, B>(
    rules: &R,
    builder_a: FA,
    builder_b: FB,
    pairs: u32,
    start_seed: u64,
    starting_dealer: Seat,
) -> Vec<PairedResult>
where
    R: RuleSet,
    FA: Fn() -> A + Sync,
    FB: Fn() -> B + Sync,
    A: Player,
    B: Player,
{
    (0..pairs)
        .into_par_iter()
        .map(|i| {
            let seed = start_seed.wrapping_add(i as u64);
            run_paired(rules, &builder_a, &builder_b, starting_dealer, seed)
        })
        .collect()
}
