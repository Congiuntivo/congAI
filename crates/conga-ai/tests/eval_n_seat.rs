//! m8 slice 2: the N-seat evaluation harness (D63).
//!
//! The load-bearing test here is `run_match_n_matches_run_match`. The
//! m3, m5 and m6 regressions are all phrased in terms of the 2-seat
//! `run_match` / `run_paired` pair, which this slice leaves untouched;
//! proving the new N-seat path reproduces the old one on two seats is
//! what lets later slices build on it without quietly re-defining what
//! those regressions measured.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use conga_ai::{
    DEFAULT_MAX_HANDS, GreedyPlayer, Player, RandomPlayer, RotationReport, RotationResult,
    RuleBasedPlayer, report_from_rotations, run_match, run_match_n, run_rotation_n,
};
use conga_core::{Action, Event, Observation, Seat};
use conga_rules::StandardConga;
use rand_chacha::ChaCha8Rng;

/// Records every seat this agent was ever asked to act from, into a
/// shared log. Delegates the decision to greedy so matches still
/// terminate normally.
struct SeatProbe {
    inner: GreedyPlayer,
    seats_seen: Arc<Mutex<Vec<u8>>>,
}

impl Player for SeatProbe {
    fn act(&mut self, obs: &Observation, legal: &[Action]) -> Action {
        let mut log = self.seats_seen.lock().expect("probe log poisoned");
        if !log.contains(&obs.own_seat.index()) {
            log.push(obs.own_seat.index());
        }
        drop(log);
        self.inner.act(obs, legal)
    }

    fn notify(&mut self, event: &Event) {
        self.inner.notify(event);
    }
}

/// The reason this slice exists: the N-seat path must not change what a
/// 2-seat match does, or the m3, m5 and m6 regressions silently change
/// meaning. Checked on asymmetric pairs too, so an accidental seat swap
/// in the dispatch would show up.
#[test]
fn run_match_n_matches_run_match() {
    let rules = StandardConga::default();

    for seed in 0..2u64 {
        for dealer in 0..2u8 {
            let dealer = Seat::new(dealer);

            let mut a = GreedyPlayer::new();
            let mut b = RuleBasedPlayer::new();
            let expected = run_match(&rules, &mut a, &mut b, dealer, seed);

            let mut a_n = GreedyPlayer::new();
            let mut b_n = RuleBasedPlayer::new();
            let mut players: Vec<&mut dyn Player> = vec![&mut a_n, &mut b_n];
            let actual = run_match_n(&rules, &mut players, dealer, seed, DEFAULT_MAX_HANDS);

            assert_eq!(
                expected,
                actual,
                "greedy vs rule-based diverged at seed {seed}, dealer {}",
                dealer.index()
            );
        }
    }
}

/// Same equivalence with a seeded stochastic agent, which consumes its
/// own RNG per decision: if the two paths called `act` a different
/// number of times, or in a different order, the random agent's stream
/// would desynchronise and the outcomes would differ.
#[test]
fn run_match_n_matches_run_match_with_a_random_agent() {
    let rules = StandardConga::default();

    for seed in 0..4u64 {
        let dealer = Seat::new(0);

        let mut a = RandomPlayer::<ChaCha8Rng>::from_seed(seed ^ 0xa5a5);
        let mut b = GreedyPlayer::new();
        let expected = run_match(&rules, &mut a, &mut b, dealer, seed);

        let mut a_n = RandomPlayer::<ChaCha8Rng>::from_seed(seed ^ 0xa5a5);
        let mut b_n = GreedyPlayer::new();
        let mut players: Vec<&mut dyn Player> = vec![&mut a_n, &mut b_n];
        let actual = run_match_n(&rules, &mut players, dealer, seed, DEFAULT_MAX_HANDS);

        assert_eq!(expected, actual, "random vs greedy diverged at seed {seed}");
    }
}

/// Three and four seat matches run to a winner and the final score line
/// has one entry per seat.
#[test]
fn run_match_n_plays_three_and_four_seats() {
    let rules = StandardConga::default();

    for seats in 3u8..=4 {
        let mut agents: Vec<GreedyPlayer> = (0..seats).map(|_| GreedyPlayer::new()).collect();
        let mut players: Vec<&mut dyn Player> =
            agents.iter_mut().map(|p| p as &mut dyn Player).collect();
        let outcome = run_match_n(&rules, &mut players, Seat::new(0), 11, DEFAULT_MAX_HANDS);

        assert_eq!(outcome.final_scores.len(), seats as usize);
        assert!(
            outcome.winner_seat.is_some(),
            "{seats}-seat match did not reach a winner"
        );
        assert!(outcome.hands_played > 0);
        assert!(outcome.decisions > 0);
    }
}

/// The hands cap surfaces as `winner_seat: None` instead of a hang. One
/// hand cannot put anyone over 100 from a 0 score line, so a cap of 1
/// always binds.
#[test]
fn hands_cap_surfaces_as_no_winner() {
    let rules = StandardConga::default();
    let mut agents: Vec<GreedyPlayer> = (0..4).map(|_| GreedyPlayer::new()).collect();
    let mut players: Vec<&mut dyn Player> =
        agents.iter_mut().map(|p| p as &mut dyn Player).collect();

    let outcome = run_match_n(&rules, &mut players, Seat::new(0), 3, 1);

    assert_eq!(outcome.hands_played, 1, "cap should stop after one hand");
    assert_eq!(
        outcome.winner_seat, None,
        "a capped match reports no winner"
    );
}

/// A rotation seats the solo agent at every seat exactly once, and
/// nowhere else. Capped at two hands per match: the solo agent acts
/// from its seat in the first hand, so seat coverage is already decided
/// and playing the matches out would only cost time.
#[test]
fn rotation_seats_the_solo_agent_once_per_seat() {
    let rules = StandardConga::default();

    for seats in 2u8..=4 {
        let seats_seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seats_seen);

        let rotation = run_rotation_n(
            &rules,
            move || SeatProbe {
                inner: GreedyPlayer::new(),
                seats_seen: Arc::clone(&log),
            },
            GreedyPlayer::new,
            seats,
            Seat::new(0),
            21,
            2,
        );

        assert_eq!(rotation.seats_count, seats);
        assert_eq!(rotation.solo_outcomes.len(), seats as usize);

        let mut seen = seats_seen.lock().expect("probe log poisoned").clone();
        seen.sort_unstable();
        assert_eq!(
            seen,
            (0..seats).collect::<Vec<u8>>(),
            "{seats} seats: solo agent should act from every seat exactly once"
        );

        assert_eq!(
            rotation.solo_wins() + rotation.field_wins() + rotation.draws(),
            seats as u32,
            "{seats} seats: every match is a solo win, a field win or a draw"
        );
    }
}

/// A rotation is a pure function of its seed, so a reported number can
/// be reproduced. The solo agent is the stochastic one, which is the
/// case that would break if the builders leaked state between matches.
#[test]
fn rotations_are_reproducible_from_the_seed() {
    let rules = StandardConga::default();
    let build = || {
        run_rotation_n(
            &rules,
            || RandomPlayer::<ChaCha8Rng>::from_seed(0xd1ce),
            GreedyPlayer::new,
            3,
            Seat::new(1),
            99,
            DEFAULT_MAX_HANDS,
        )
    };
    assert_eq!(build(), build());
}

/// Per-seat tallies must account for every match exactly once.
#[test]
fn report_tallies_sum_to_the_match_count() {
    let rules = StandardConga::default();
    const ROTATIONS: u32 = 2;

    for seats in 2u8..=4 {
        let rotations: Vec<RotationResult> = (0..ROTATIONS)
            .map(|i| {
                run_rotation_n(
                    &rules,
                    GreedyPlayer::new,
                    || RandomPlayer::<ChaCha8Rng>::from_seed(0x5eed + i as u64),
                    seats,
                    Seat::new(0),
                    1000 + i as u64,
                    DEFAULT_MAX_HANDS,
                )
            })
            .collect();

        let report = report_from_rotations(seats, &rotations, Duration::from_millis(1));

        assert_eq!(report.seats_count, seats);
        assert_eq!(report.matches, ROTATIONS * seats as u32);
        assert_eq!(
            report.solo_wins + report.field_wins + report.draws,
            report.matches
        );
        assert_eq!(
            report.solo_wins_by_seat.iter().sum::<u32>(),
            report.solo_wins
        );
        assert_eq!(
            report.matches_by_seat,
            vec![ROTATIONS; seats as usize],
            "{seats} seats: each seat hosts the solo agent once per rotation"
        );
        assert!(report.hands_per_match > 0.0);
        assert!(report.decisions_per_second > 0.0);
    }
}

/// Greedy solo against a random field clears the `1 / N` fair share at
/// every seat count. A smoke at a small rotation count; the real
/// regression lands in slice 5.
#[test]
fn greedy_solo_beats_a_random_field() {
    let rules = StandardConga::default();
    const ROTATIONS: u32 = 3;

    for seats in 2u8..=4 {
        let rotations: Vec<RotationResult> = (0..ROTATIONS)
            .map(|i| {
                run_rotation_n(
                    &rules,
                    GreedyPlayer::new,
                    || RandomPlayer::<ChaCha8Rng>::from_seed(0xbeef + i as u64),
                    seats,
                    Seat::new(0),
                    7000 + i as u64,
                    DEFAULT_MAX_HANDS,
                )
            })
            .collect();

        let report = report_from_rotations(seats, &rotations, Duration::from_millis(1));
        assert_eq!(
            report.solo_wins, report.matches,
            "{seats} seats: greedy lost a match to the random field ({} of {})",
            report.solo_wins, report.matches
        );
        assert!(
            report.beats_fair_share(),
            "{seats} seats: win rate {:.3} CI {:?} should clear the {:.3} fair share",
            report.solo_win_rate(),
            report.solo_win_rate_ci(),
            report.fair_share()
        );
    }
}

/// The null the N-seat protocol tests against is `1 / N`, not 0.5.
/// Hand-checked counts, so a change to the statistic shows up here.
#[test]
fn fair_share_is_one_over_n() {
    // 40 of 120 wins at 3 seats is exactly the fair share, so neither
    // direction can be claimed.
    let even = report_with(3, &[14, 13, 13], &[40, 40, 40]);
    assert!((even.fair_share() - 1.0 / 3.0).abs() < 1e-12);
    assert!((even.solo_win_rate() - 1.0 / 3.0).abs() < 1e-12);
    assert!(!even.beats_fair_share());
    assert!(!even.below_fair_share());

    // 60 of 120 at 3 seats is below a coin flip but well above the
    // fair share: the 2-player statistic would call this a loss.
    let strong = report_with(3, &[20, 20, 20], &[40, 40, 40]);
    assert!((strong.solo_win_rate() - 0.5).abs() < 1e-12);
    assert!(strong.beats_fair_share());
    assert!(!strong.below_fair_share());

    // 12 of 120 at 3 seats is clearly worse than the field.
    let weak = report_with(3, &[4, 4, 4], &[40, 40, 40]);
    assert!(weak.below_fair_share());
    assert!(!weak.beats_fair_share());

    // At 4 seats the same 60 of 120 clears a 0.25 null by more.
    let four = report_with(4, &[15, 15, 15, 15], &[30, 30, 30, 30]);
    assert!((four.fair_share() - 0.25).abs() < 1e-12);
    assert!(four.beats_fair_share());
}

/// Win rates and intervals are reported per seat, so a seat-position
/// effect is visible rather than averaged away (gap #9).
#[test]
fn per_seat_rates_are_reported_separately() {
    let report = report_with(3, &[30, 15, 0], &[30, 30, 30]);

    assert!((report.solo_win_rate_on_seat(0) - 1.0).abs() < 1e-12);
    assert!((report.solo_win_rate_on_seat(1) - 0.5).abs() < 1e-12);
    assert!((report.solo_win_rate_on_seat(2) - 0.0).abs() < 1e-12);

    let (lo, _) = report.solo_win_rate_ci_on_seat(0);
    assert!(lo > 1.0 / 3.0, "seat 0 is clearly above the fair share");
    let (_, hi) = report.solo_win_rate_ci_on_seat(2);
    assert!(hi < 1.0 / 3.0, "seat 2 is clearly below the fair share");

    // Out-of-range seats report nothing rather than panicking.
    assert_eq!(report.solo_win_rate_on_seat(7), 0.0);
    assert_eq!(report.solo_win_rate_ci_on_seat(7), (0.0, 1.0));
}

/// Build a report from hand-written tallies, bypassing match play.
fn report_with(
    seats_count: u8,
    solo_wins_by_seat: &[u32],
    matches_by_seat: &[u32],
) -> RotationReport {
    let matches: u32 = matches_by_seat.iter().sum();
    let solo_wins: u32 = solo_wins_by_seat.iter().sum();
    RotationReport {
        seats_count,
        matches,
        matches_by_seat: matches_by_seat.to_vec(),
        solo_wins_by_seat: solo_wins_by_seat.to_vec(),
        solo_wins,
        field_wins: matches - solo_wins,
        draws: 0,
        hands_per_match: 0.0,
        duration_ms: 0,
        decisions_per_second: 0.0,
    }
}
