//! m8 slice 3: elimination removes the seat (C5 / D60), seen from the
//! harness rather than from `MatchState`.
//!
//! `crates/conga-server/tests/match_state.rs` pins the bookkeeping. What
//! those tests cannot show is that a real 4-player match is actually
//! dealt to a shrinking table and that the agents are routed to the
//! right seats while it shrinks, because both only become visible once
//! hands are played. That is what this file checks.

use std::sync::{Arc, Mutex};

use conga_ai::{DEFAULT_MAX_HANDS, GreedyPlayer, Player, run_match_n};
use conga_core::{Action, Event, Observation, Seat};
use conga_rules::StandardConga;

/// One entry per decision: how many seats the hand was dealt to, and
/// which of them the agent was sitting at.
type ProbeLog = Vec<(usize, u8)>;
type SharedLog = Arc<Mutex<ProbeLog>>;

/// Records the shape of the table every time this agent acts. Decisions
/// are delegated to greedy so matches terminate normally.
struct TableProbe {
    inner: GreedyPlayer,
    log: SharedLog,
}

impl Player for TableProbe {
    fn act(&mut self, obs: &Observation, legal: &[Action]) -> Action {
        assert_eq!(
            obs.scores.len(),
            obs.hand_sizes.len(),
            "the score line and the hand-size line must describe the same table"
        );
        self.log
            .lock()
            .expect("probe log poisoned")
            .push((obs.hand_sizes.len(), obs.own_seat.index()));
        self.inner.act(obs, legal)
    }

    fn notify(&mut self, event: &Event) {
        self.inner.notify(event);
    }
}

/// Play one match of probes and return each table seat's log plus the
/// winner and the final score line.
fn play(seats: u8, dealer: u8, seed: u64) -> (Vec<ProbeLog>, Option<Seat>, Vec<i32>) {
    let rules = StandardConga::default();
    let logs: Vec<SharedLog> = (0..seats)
        .map(|_| Arc::new(Mutex::new(Vec::new())))
        .collect();
    let mut probes: Vec<TableProbe> = logs
        .iter()
        .map(|log| TableProbe {
            inner: GreedyPlayer::new(),
            log: Arc::clone(log),
        })
        .collect();
    let mut players: Vec<&mut dyn Player> =
        probes.iter_mut().map(|p| p as &mut dyn Player).collect();

    let outcome = run_match_n(
        &rules,
        &mut players,
        Seat::new(dealer),
        seed,
        DEFAULT_MAX_HANDS,
    );

    let recorded = logs
        .iter()
        .map(|log| log.lock().expect("probe log poisoned").clone())
        .collect();
    (recorded, outcome.winner_seat, outcome.final_scores)
}

/// The distinct table sizes each seat played, in order.
fn table_sizes(logs: &[ProbeLog]) -> Vec<Vec<usize>> {
    logs.iter()
        .map(|log| {
            let mut counts: Vec<usize> = log.iter().map(|(n, _)| *n).collect();
            counts.dedup();
            counts
        })
        .collect()
}

/// The point of the slice: a 4-player match is dealt to fewer seats as
/// seats go out, and an `n`-seat hand is played by exactly `n` seats.
/// Seats can go out together, so a match need not visit every size on
/// the way down; the last assertion pins that at least one of these
/// seeds plays the full 4 → 3 → 2 ladder.
#[test]
fn a_four_player_match_is_dealt_to_a_shrinking_table() {
    let mut ladders = 0;

    for seed in 0..12u64 {
        let (logs, winner, scores) = play(4, 0, seed);
        let winner = winner.expect("4-seat match should reach a winner");
        let seat_counts = table_sizes(&logs);

        for (seat, counts) in seat_counts.iter().enumerate() {
            assert!(
                counts.windows(2).all(|w| w[0] > w[1]),
                "seed {seed}, seat {seat}: table sizes {counts:?} are not strictly shrinking"
            );
            assert_eq!(
                counts.first(),
                Some(&4),
                "seed {seed}, seat {seat} should start on a full table"
            );
        }

        let saw = |n: usize| seat_counts.iter().filter(|c| c.contains(&n)).count();
        for n in 2..=4usize {
            let played_by = saw(n);
            assert!(
                played_by == n || played_by == 0,
                "seed {seed}: an {n}-seat hand was played by {played_by} seats"
            );
        }

        let smallest = seat_counts
            .iter()
            .flatten()
            .min()
            .copied()
            .expect("every seat acts at least once");
        assert!(
            seat_counts[winner.index() as usize].contains(&smallest),
            "seed {seed}: the winner must have played the final hand"
        );
        assert!(
            scores[winner.index() as usize] <= 100,
            "seed {seed}: the winner is the seat still under the limit: {scores:?}"
        );
        assert_eq!(
            scores.iter().filter(|s| **s <= 100).count(),
            1,
            "seed {seed}: exactly one seat survives: {scores:?}"
        );

        if saw(3) == 3 && saw(2) == 2 {
            ladders += 1;
            break;
        }
    }

    assert!(
        ladders > 0,
        "none of the seeds played a hand at every seat count from 4 down to 2"
    );
}

/// A seat's hand-relative index is its position among the seats still at
/// the table, so it only ever moves down, and it stays in range of the
/// table it is playing.
#[test]
fn a_seats_hand_index_only_moves_down_as_seats_below_it_go_out() {
    for seed in 0..2u64 {
        let (logs, _, _) = play(4, 0, seed);
        for (seat, log) in logs.iter().enumerate() {
            let mut own: Vec<u8> = log.iter().map(|(_, s)| *s).collect();
            own.dedup();
            assert!(
                own.windows(2).all(|w| w[0] > w[1]),
                "seed {seed}, table seat {seat}: hand index went {own:?}"
            );
            assert_eq!(
                own.first(),
                Some(&(seat as u8)),
                "seed {seed}: on a full table the hand index is the table seat"
            );
            for (seats_in_hand, hand_seat) in log {
                assert!(
                    (*hand_seat as usize) < *seats_in_hand,
                    "seed {seed}, table seat {seat}: hand index {hand_seat} \
                     outside a {seats_in_hand}-seat hand"
                );
            }
        }
    }
}

/// Three-seat matches shrink too, and every seat count from 3 down to 2
/// is actually played.
#[test]
fn a_three_player_match_is_played_down_to_two_seats() {
    let (logs, winner, _) = play(3, 2, 13);
    assert!(winner.is_some());

    let seat_counts = table_sizes(&logs);
    assert_eq!(
        seat_counts.iter().filter(|c| c.contains(&2)).count(),
        2,
        "the match ends two handed: {seat_counts:?}"
    );
}
