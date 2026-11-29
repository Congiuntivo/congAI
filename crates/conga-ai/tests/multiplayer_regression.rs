//! m8 exit regressions at three and four seats (D61, D63).
//!
//! The protocol is the rotation one: one copy of the solo agent among
//! `N - 1` copies of the field agent, rotated through every seat on
//! the same deal, with the win rate read against the `1 / N` fair
//! share rather than 0.5. Every assertion is on a 95% Wilson interval
//! that sits wholly on one side of that share, so a pass is not a
//! coin flip.
//!
//! The asserted rows are the ones the design doc asks for: a strong
//! agent beats a weak field and a weak agent loses to a strong field,
//! at both seat counts. Rule-based against a greedy field is reported
//! without asserting a direction, following the D35 precedent where
//! rule-based turned out to lose to greedy at two seats.
//!
//! These are `#[ignore]`d because the four of them take around three
//! minutes in release. Run them with
//! `cargo test --release -p conga-ai --test multiplayer_regression -- --ignored --nocapture`.

use std::time::Instant;

use conga_ai::{
    BaselineAgent, RotationBatch, RotationReport, report_from_rotations, run_rotation_batch,
};
use conga_rules::StandardConga;

/// Deals per report. Each one is played `seats` times, so a report is
/// `DEALS * seats` matches. Sized from the slice-1 audit plus the
/// measured cost of a 20-deal run: 150 deals lands each report between
/// 40 and 90 s in release, in line with the m5 and m6 regressions.
const DEALS: u32 = 150;

const SEED_GREEDY_SOLO: u64 = 0x801;
const SEED_RANDOM_SOLO: u64 = 0x802;
const SEED_RULE_BASED_VS_RANDOM: u64 = 0x803;
const SEED_RULE_BASED_VS_GREEDY: u64 = 0x804;
const SEED_SEAT_GRADIENT: u64 = 0x805;

/// Agent RNG seeds are held fixed across every report so a change in
/// the deal seed does not move the agents' streams.
const SOLO_RNG: u64 = 0x5010;
const FIELD_RNG: u64 = 0xF1E1;

fn report(solo: &str, field: &str, seats: u8, deal_seed: u64) -> RotationReport {
    let rules = StandardConga::default();
    let start = Instant::now();
    let rotations = run_rotation_batch(
        &rules,
        || BaselineAgent::from_name(solo, SOLO_RNG).expect("known agent"),
        || BaselineAgent::from_name(field, FIELD_RNG).expect("known agent"),
        RotationBatch::new(seats, DEALS, deal_seed),
    );
    report_from_rotations(seats, &rotations, start.elapsed())
}

/// The per-seat table that the design-doc exit test asks for
/// ("results reported per seating for each player count"), plus the
/// shape assertions that make it a table rather than a total: every
/// seat is played the same number of times and the per-seat wins add
/// up to the total.
fn print_and_check_per_seat(label: &str, r: &RotationReport) {
    let (lo, hi) = r.solo_win_rate_ci();
    println!(
        "\n{label} at {} seats: {} / {} = {:.2}% [95% Wilson {:.2}%, {:.2}%], fair share {:.2}%",
        r.seats_count,
        r.solo_wins,
        r.matches,
        r.solo_win_rate() * 100.0,
        lo * 100.0,
        hi * 100.0,
        r.fair_share() * 100.0,
    );
    for seat in 0..r.seats_count {
        let (slo, shi) = r.solo_win_rate_ci_on_seat(seat);
        println!(
            "  seat {}: {} / {} = {:.2}% [{:.2}%, {:.2}%]",
            seat,
            r.solo_wins_by_seat[seat as usize],
            r.matches_by_seat[seat as usize],
            r.solo_win_rate_on_seat(seat) * 100.0,
            slo * 100.0,
            shi * 100.0,
        );
    }
    println!(
        "  hands/match {:.2}, draws {}, {:.0} decisions/sec, {}.{:03}s",
        r.hands_per_match,
        r.draws,
        r.decisions_per_second,
        r.duration_ms / 1000,
        r.duration_ms % 1000,
    );

    assert_eq!(
        r.matches_by_seat,
        vec![DEALS; r.seats_count as usize],
        "every seat must be played once per deal"
    );
    assert_eq!(
        r.solo_wins_by_seat.iter().sum::<u32>(),
        r.solo_wins,
        "per-seat wins must add up to the total"
    );
    assert_eq!(
        r.solo_wins + r.field_wins + r.draws,
        r.matches,
        "every match must be a solo win, a field win or a draw"
    );
}

// --- the asserted rows --------------------------------------------

#[test]
#[ignore = "runs 450 matches; ~40s in release"]
fn greedy_beats_a_random_field_at_three_seats() {
    let r = report("greedy", "random", 3, SEED_GREEDY_SOLO);
    print_and_check_per_seat("greedy solo vs a random field", &r);
    assert!(
        r.beats_fair_share(),
        "greedy's whole interval should sit above 1/3: {:?}",
        r.solo_win_rate_ci()
    );
}

#[test]
#[ignore = "runs 600 matches; ~50s in release"]
fn greedy_beats_a_random_field_at_four_seats() {
    let r = report("greedy", "random", 4, SEED_GREEDY_SOLO);
    print_and_check_per_seat("greedy solo vs a random field", &r);
    assert!(
        r.beats_fair_share(),
        "greedy's whole interval should sit above 1/4: {:?}",
        r.solo_win_rate_ci()
    );
}

#[test]
#[ignore = "runs 450 matches; ~40s in release"]
fn random_loses_to_a_greedy_field_at_three_seats() {
    let r = report("random", "greedy", 3, SEED_RANDOM_SOLO);
    print_and_check_per_seat("random solo vs a greedy field", &r);
    assert!(
        r.below_fair_share(),
        "random's whole interval should sit below 1/3: {:?}",
        r.solo_win_rate_ci()
    );
}

#[test]
#[ignore = "runs 600 matches; ~70s in release"]
fn random_loses_to_a_greedy_field_at_four_seats() {
    let r = report("random", "greedy", 4, SEED_RANDOM_SOLO);
    print_and_check_per_seat("random solo vs a greedy field", &r);
    assert!(
        r.below_fair_share(),
        "random's whole interval should sit below 1/4: {:?}",
        r.solo_win_rate_ci()
    );
}

#[test]
#[ignore = "runs 1050 matches; ~100s in release"]
fn rule_based_beats_a_random_field_at_three_and_four_seats() {
    for seats in [3u8, 4] {
        let r = report("rule-based", "random", seats, SEED_RULE_BASED_VS_RANDOM);
        print_and_check_per_seat("rule-based solo vs a random field", &r);
        assert!(
            r.beats_fair_share(),
            "rule-based's whole interval should sit above 1/{seats}: {:?}",
            r.solo_win_rate_ci()
        );
    }
}

// --- the reported row ---------------------------------------------

#[test]
#[ignore = "runs 1050 matches; ~120s in release"]
fn rule_based_versus_a_greedy_field_is_reported_not_asserted() {
    // D35 measured rule-based losing to greedy at two seats, so this
    // row is a measurement rather than a gate. Only the per-seat table
    // shape is asserted; the direction is whatever it is.
    for seats in [3u8, 4] {
        let r = report("rule-based", "greedy", seats, SEED_RULE_BASED_VS_GREEDY);
        print_and_check_per_seat("rule-based solo vs a greedy field", &r);
    }
}

#[test]
#[ignore = "runs 1050 matches; ~180s in release"]
fn identical_agents_measure_the_seat_gradient() {
    // The control for every per-seat table above. Greedy is
    // deterministic and ignores its seed, so the solo agent and the
    // field are the same policy and the `seats` matches of one
    // rotation are the same game: the solo agent wins exactly the one
    // where it happens to sit on the winning seat. The per-seat column
    // is therefore the distribution of *positional* advantage with the
    // agent held constant, which is what tells a seat effect apart
    // from an agent effect (design-doc gap #9).
    for seats in [3u8, 4] {
        let r = report("greedy", "greedy", seats, SEED_SEAT_GRADIENT);
        print_and_check_per_seat("greedy solo vs a greedy field (control)", &r);
        assert_eq!(
            r.solo_wins + r.draws / seats as u32,
            DEALS,
            "with one policy at every seat, each deal has exactly one \
             winning seat and the solo agent sits on it exactly once"
        );
    }
}

// --- fast shape check ---------------------------------------------

#[test]
fn a_small_rotation_batch_covers_every_seat_at_three_and_four() {
    let rules = StandardConga::default();
    for seats in [2u8, 3, 4] {
        let start = Instant::now();
        let rotations = run_rotation_batch(
            &rules,
            || BaselineAgent::from_name("greedy", SOLO_RNG).expect("known agent"),
            || BaselineAgent::from_name("random", FIELD_RNG).expect("known agent"),
            RotationBatch::new(seats, 3, 0x8F),
        );
        let r = report_from_rotations(seats, &rotations, start.elapsed());
        assert_eq!(r.matches, 3 * seats as u32);
        assert_eq!(r.matches_by_seat, vec![3; seats as usize]);
        assert_eq!(r.solo_wins + r.field_wins + r.draws, r.matches);
        assert!((r.fair_share() - 1.0 / seats as f64).abs() < 1e-12);
    }
}
