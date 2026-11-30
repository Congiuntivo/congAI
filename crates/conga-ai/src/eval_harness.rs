//! Match-harness functions: run matches end-to-end headlessly, with or
//! without seat rotation. Separated from [`crate::eval`] because they
//! depend on [`conga_server::MatchState`] (and transitively on tokio),
//! which does not compile for `wasm32-unknown-unknown`. The light
//! statistics side of eval (`BaselineAgent`, `EvalReport`,
//! `report_from_pairs`, `wilson_ci`) stays in `eval.rs` so the WASM
//! build can pull it in.

use std::time::Duration;

use conga_core::{Action, Event, HandResult, MatchStatus, RandomChance, RuleSet, Seat};
use conga_server::MatchState;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;

use crate::eval::{MatchOutcome, PairedResult, wilson_ci};
use crate::player::Player;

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
