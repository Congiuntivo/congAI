//! Unit tests for `MatchState`. Uses `StandardConga` as the rule set so
//! the `match_status` call goes through the real rule-16 logic.

use conga_core::{Bonus, HandResult, HandTerminal, MatchStatus, Seat};
use conga_rules::StandardConga;
use conga_server::MatchState;

fn rules() -> StandardConga {
    StandardConga::default()
}

#[test]
fn new_initialises_scores_dealer_and_status() {
    let m = MatchState::new(2, Seat::new(1));
    assert_eq!(m.seats_count, 2);
    assert_eq!(m.scores, vec![0, 0]);
    assert_eq!(m.dealer, Seat::new(1));
    assert_eq!(m.hands_played, 0);
    assert_eq!(m.status, MatchStatus::InProgress);
    assert!(!m.is_finished());
}

#[test]
fn finish_hand_folds_points_bumps_count_rotates_dealer() {
    let r = rules();
    let mut m = MatchState::new(3, Seat::new(0));
    let hand = HandResult {
        points: vec![5, 12, -10],
        closer: Some(Seat::new(2)),
        bonus: Some(Bonus::MinusTen),
        terminal: HandTerminal::Closed,
    };
    m.finish_hand(&r, &hand);
    assert_eq!(m.scores, vec![5, 12, -10]);
    assert_eq!(m.hands_played, 1);
    assert_eq!(m.dealer, Seat::new(1));
    assert_eq!(m.status, MatchStatus::InProgress);
}

#[test]
fn dealer_rotates_through_every_seat() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(0));
    let zero = HandResult {
        points: vec![0, 0, 0, 0],
        closer: None,
        bonus: None,
        terminal: HandTerminal::Stalemate,
    };
    for i in 0..4 {
        m.finish_hand(&r, &zero);
        assert_eq!(m.dealer, Seat::new(((i as u8) + 1) % 4));
    }
    assert_eq!(m.hands_played, 4);
}

#[test]
fn finish_hand_sets_status_to_winner_when_someone_passes_100() {
    let r = rules();
    let mut m = MatchState::new(2, Seat::new(0));
    let hand = HandResult {
        points: vec![0, 101],
        closer: Some(Seat::new(0)),
        bonus: None,
        terminal: HandTerminal::Closed,
    };
    m.finish_hand(&r, &hand);
    assert_eq!(m.status, MatchStatus::Winner(Seat::new(0)));
    assert!(m.is_finished());
}

#[test]
fn rule_16_tie_break_picks_lowest_score_on_simultaneous_elimination() {
    let r = rules();
    let mut m = MatchState::new(3, Seat::new(0));
    // Three-way simultaneous elimination, seat 2 has the lowest total.
    let hand = HandResult {
        points: vec![110, 105, 102],
        closer: None,
        bonus: None,
        terminal: HandTerminal::Closed,
    };
    m.finish_hand(&r, &hand);
    match m.status {
        MatchStatus::Winner(seat) => assert_eq!(seat, Seat::new(2)),
        other => panic!("expected Winner(seat 2), got {other:?}"),
    }
}

#[test]
#[should_panic(expected = "HandResult has wrong seat count")]
fn finish_hand_rejects_wrong_seat_count() {
    let r = rules();
    let mut m = MatchState::new(2, Seat::new(0));
    let hand = HandResult {
        points: vec![1, 2, 3],
        closer: None,
        bonus: None,
        terminal: HandTerminal::Closed,
    };
    m.finish_hand(&r, &hand);
}

#[test]
#[should_panic(expected = "seats_count must be in 2..=4")]
fn new_rejects_one_seat() {
    let _ = MatchState::new(1, Seat::new(0));
}

// --- Elimination removes the seat (C5 / D60) ---

/// A hand result with one entry per active seat.
fn hand(points: Vec<i32>) -> HandResult {
    HandResult {
        points,
        closer: None,
        bonus: None,
        terminal: HandTerminal::Closed,
    }
}

#[test]
fn a_fresh_match_seats_the_whole_table() {
    let m = MatchState::new(4, Seat::new(2));
    assert_eq!(
        m.active_seats(),
        &[Seat::new(0), Seat::new(1), Seat::new(2), Seat::new(3)]
    );
    assert_eq!(m.active_scores(), vec![0, 0, 0, 0]);
    assert_eq!(m.hand_dealer(), Seat::new(2));
    assert_eq!(m.table_seat(Seat::new(3)), Seat::new(3));
}

/// The point of the slice: as seats bust the next hand is dealt to fewer
/// seats, so a 4-player match plays out 4 → 3 → 2 handed.
#[test]
fn elimination_shrinks_the_next_hand() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(0));

    m.finish_hand(&r, &hand(vec![101, 10, 10, 10]));
    assert_eq!(m.status, MatchStatus::InProgress);
    assert_eq!(
        m.active_seats(),
        &[Seat::new(1), Seat::new(2), Seat::new(3)]
    );
    assert_eq!(m.active_scores(), vec![10, 10, 10]);

    // Three entries now, one per remaining seat: seat 1 busts.
    m.finish_hand(&r, &hand(vec![95, 5, 5]));
    assert_eq!(m.scores, vec![101, 105, 15, 15]);
    assert_eq!(m.active_seats(), &[Seat::new(2), Seat::new(3)]);
    assert_eq!(m.active_scores(), vec![15, 15]);

    // Two entries, and the last elimination ends the match.
    m.finish_hand(&r, &hand(vec![90, 5]));
    assert_eq!(m.status, MatchStatus::Winner(Seat::new(3)));
    assert_eq!(m.scores, vec![101, 105, 105, 20]);
}

/// Points from a shrunken hand must land on the table seats that played
/// it, not on hand seats 0..n.
#[test]
fn points_land_on_the_right_table_seats_after_a_remap() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(0));
    m.finish_hand(&r, &hand(vec![101, 0, 0, 0]));
    assert_eq!(
        m.active_seats(),
        &[Seat::new(1), Seat::new(2), Seat::new(3)]
    );

    m.finish_hand(&r, &hand(vec![1, 2, 3]));
    assert_eq!(m.scores, vec![101, 1, 2, 3]);
}

#[test]
fn table_seat_maps_hand_seats_back_onto_the_table() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(1));
    // Seats 0 and 2 bust together, leaving 1 and 3.
    m.finish_hand(&r, &hand(vec![101, 0, 102, 0]));
    assert_eq!(m.active_seats(), &[Seat::new(1), Seat::new(3)]);
    assert_eq!(m.table_seat(Seat::new(0)), Seat::new(1));
    assert_eq!(m.table_seat(Seat::new(1)), Seat::new(3));
}

#[test]
#[should_panic(expected = "outside the 2 active seats")]
fn table_seat_rejects_a_hand_seat_off_the_shrunken_table() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(0));
    m.finish_hand(&r, &hand(vec![101, 0, 102, 0]));
    let _ = m.table_seat(Seat::new(2));
}

/// Rule 12: exactly 100 stays in. The seat keeps playing and the match
/// keeps going.
#[test]
fn exactly_100_stays_at_the_table() {
    let r = rules();
    let mut m = MatchState::new(2, Seat::new(0));
    m.finish_hand(&r, &hand(vec![100, 40]));
    assert_eq!(m.status, MatchStatus::InProgress);
    assert_eq!(m.active_seats(), &[Seat::new(0), Seat::new(1)]);
    assert_eq!(m.active_scores(), vec![100, 40]);

    // One more point and the same seat is out.
    m.finish_hand(&r, &hand(vec![1, 0]));
    assert_eq!(m.status, MatchStatus::Winner(Seat::new(1)));
}

/// The dealer still advances by exactly one seat per hand, so when the
/// rotation lands on the seat that just busted the deal passes on to the
/// next seat still at the table.
#[test]
fn deal_passes_on_when_the_rotation_lands_on_a_dead_seat() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(0));
    m.finish_hand(&r, &hand(vec![10, 101, 10, 10]));

    assert_eq!(m.dealer, Seat::new(1), "dealer rotation is unconditional");
    assert_eq!(
        m.active_seats(),
        &[Seat::new(0), Seat::new(2), Seat::new(3)]
    );
    // Seat 1 is gone, so seat 2 deals: hand seat 1 of the 3-seat hand.
    assert_eq!(m.hand_dealer(), Seat::new(1));
    assert_eq!(m.table_seat(m.hand_dealer()), Seat::new(2));
}

#[test]
fn dealer_keeps_rotating_among_the_seats_left() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(3));
    m.finish_hand(&r, &hand(vec![0, 0, 0, 101]));
    assert_eq!(
        m.active_seats(),
        &[Seat::new(0), Seat::new(1), Seat::new(2)]
    );

    // Dealer rotated onto seat 0, which is alive, and from here on the
    // rotation never touches the dead seat again.
    assert_eq!(m.dealer, Seat::new(0));
    for expected in [1u8, 2, 0, 1] {
        m.finish_hand(&r, &hand(vec![0, 0, 0]));
        assert_eq!(m.dealer, Seat::new(expected));
        assert_eq!(m.table_seat(m.hand_dealer()), Seat::new(expected));
    }
}

/// Rule 16 ranks the seats that were still at the table. A seat
/// eliminated in an earlier hand cannot win on a lower score, even
/// though its score is also above the limit.
#[test]
fn rule_16_tie_break_ignores_seats_eliminated_earlier() {
    let r = rules();
    let mut m = MatchState::new(3, Seat::new(0));
    m.finish_hand(&r, &hand(vec![101, 0, 0]));
    assert_eq!(m.active_seats(), &[Seat::new(1), Seat::new(2)]);

    // Both survivors go out together on higher scores than seat 0's 101.
    m.finish_hand(&r, &hand(vec![120, 110]));
    assert_eq!(m.scores, vec![101, 120, 110]);
    assert_eq!(
        m.status,
        MatchStatus::Winner(Seat::new(2)),
        "the lowest of the seats still at the table wins, not the lowest overall"
    );
}

/// A caller that forgets the remap and hands over a full-table result
/// must be told, not silently mis-scored.
#[test]
#[should_panic(expected = "HandResult has wrong seat count")]
fn finish_hand_rejects_a_full_table_result_after_an_elimination() {
    let r = rules();
    let mut m = MatchState::new(4, Seat::new(0));
    m.finish_hand(&r, &hand(vec![101, 0, 0, 0]));
    m.finish_hand(&r, &hand(vec![0, 0, 0, 0]));
}

/// Nothing above is observable at two seats, because the match ends on
/// the first elimination. This pins that, which is what keeps the
/// 2-player regressions meaning what they meant.
#[test]
fn two_seat_matches_never_see_a_shrunken_table() {
    let r = rules();
    let mut m = MatchState::new(2, Seat::new(0));
    for i in 0..6 {
        assert_eq!(m.active_seats().len(), 2);
        assert_eq!(m.active_scores(), m.scores);
        assert_eq!(m.hand_dealer(), m.dealer);
        m.finish_hand(&r, &hand(vec![20, 10]));
        assert_eq!(m.dealer, Seat::new((i + 1) % 2));
        if m.is_finished() {
            break;
        }
    }
    assert_eq!(m.status, MatchStatus::Winner(Seat::new(1)));
    assert_eq!(m.scores, vec![120, 60]);
}

#[test]
#[should_panic(expected = "out of range")]
fn new_rejects_dealer_outside_range() {
    let _ = MatchState::new(2, Seat::new(2));
}
