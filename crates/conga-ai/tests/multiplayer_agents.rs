//! m8 slice 4: the agents on a shrinking table.
//!
//! Three things are checked here. A tracker built for one table is
//! rejected once the table shrinks, so the agents that carry one
//! rebuild it instead of sampling against a stale seat count (C5,
//! D60). `rule-based`'s discard-safety heuristic counts every opponent
//! rather than only the next seat. And `score-aware` /
//! `clean-split-close` refuse a bigger table outright rather than
//! reading the 2-player equity table against an arbitrary opponent
//! (D62).
//!
//! The last group pins the 2-seat outcomes of the affected agents on
//! fixed seeds, so the widened heuristic and the four rebuild
//! conditions are provably invisible at two seats and the m3/m5/m6
//! regressions keep their meaning.

use conga_ai::{
    BaselineAgent, BeliefTracker, GreedyPlayer, MatchOutcome, Player, RuleBasedPlayer, run_match,
    run_match_n,
};
use conga_core::{
    Action, Card, DrawSource, Event, Hand, Observation, Phase, RandomChance, Rank, RuleSet, Seat,
    Suit,
};
use conga_rules::StandardConga;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;

fn c(suit: Suit, rank: u8) -> Card {
    Card::new(suit, Rank::new(rank).unwrap())
}

/// A discard-phase observation for seat 0 at a table of `seats` seats.
fn obs(hand: &[Card], seats: usize) -> Observation {
    let mut hand_sizes = vec![7u8; seats];
    hand_sizes[0] = hand.len() as u8;
    Observation {
        own_seat: Seat::new(0),
        current_seat: Seat::new(0),
        phase: Phase::Discard,
        own_hand: Hand::from(hand),
        top_discard: None,
        discard_history: Vec::new(),
        stock_size: 20,
        melds_on_table: Vec::new(),
        scores: vec![0; seats],
        hand_sizes,
    }
}

// --- the tracker notices that the table changed -------------------

#[test]
fn a_tracker_does_not_fit_a_table_of_a_different_size() {
    let t = BeliefTracker::new(Seat::new(0), 4);
    let one = [c(Suit::Clubs, 1)];
    assert!(t.fits(&obs(&one, 4)));
    assert!(
        !t.fits(&obs(&one, 2)),
        "a 4-seat tracker must not claim a 2-seat table"
    );
    assert!(
        !t.fits(&obs(&one, 3)),
        "a 4-seat tracker must not claim a 3-seat table"
    );
}

#[test]
fn a_tracker_does_not_fit_a_different_seat() {
    let t = BeliefTracker::new(Seat::new(1), 3);
    let mut o = obs(&[c(Suit::Clubs, 1)], 3);
    o.own_seat = Seat::new(1);
    assert!(t.fits(&o));
    o.own_seat = Seat::new(0);
    assert!(
        !t.fits(&o),
        "a seat-1 tracker must not claim a seat-0 observation: own_seat \
         moves down when a seat below us is eliminated"
    );
}

#[test]
fn a_belief_sampling_agent_survives_the_table_shrinking_under_it() {
    // `SearchPlayer` is the strictest consumer of the tracker: every
    // act call runs `sample_state`, which asserts the observation's
    // seat count matches the tracker's. Before the rebuild condition
    // this panicked on the first hand after an elimination.
    //
    // One agent instance plays the opening turns of a 4-seat, then a
    // 3-seat, then a 2-seat hand, with no `HandEnded` in between. That
    // is harsher than a real match, where the tracker has at least
    // been cleared by the time the smaller table is dealt.
    let rules = StandardConga::default();
    let mut search =
        BaselineAgent::from_name_with_samples("search", 0x5EA, 2).expect("search is a known agent");
    let mut field = GreedyPlayer::new();
    for seats in [4usize, 3, 2] {
        let scores = vec![0i32; seats];
        let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seats as u64));
        let mut state = rules.new_hand(&scores, Seat::new(0), &mut chance);
        let mut actions = Vec::new();
        let mut events = Vec::new();
        let mut acted = 0;
        for _ in 0..(6 * seats) {
            if rules.hand_result(&state).is_some() {
                break;
            }
            let current = state.current_seat;
            let o = rules.observe(&state, current);
            actions.clear();
            rules.legal_actions(&state, &mut actions);
            let action = if current == Seat::new(0) {
                let a = search.act(&o, &actions);
                assert!(
                    actions.contains(&a),
                    "search returned an illegal action at {seats} seats: {a:?}"
                );
                acted += 1;
                a
            } else {
                field.act(&o, &actions)
            };
            events.clear();
            rules.apply(&mut state, action, &mut chance, &mut events);
            for e in &events {
                search.notify(e);
                field.notify(e);
            }
        }
        assert!(acted > 0, "seat 0 never acted at {seats} seats");
    }
}

// --- rule-based counts every opponent -----------------------------

#[test]
fn rule_based_risk_counts_an_opponent_that_is_not_the_next_seat() {
    // Seat 2 took the 6 of Clubs off the discard pile, so the belief
    // tracker knows *that* seat holds it. Seat 1, the next seat, is
    // unknown. Of two greedy-tied 7s, 7♣ is the one that could extend
    // seat 2's clubs, so rule-based must hand over 7♦ instead.
    let mut rb = RuleBasedPlayer::new();
    rb.notify(&Event::Discarded {
        seat: Seat::new(1),
        card: c(Suit::Clubs, 6),
    });
    rb.notify(&Event::Drew {
        seat: Seat::new(2),
        source: DrawSource::TopDiscard,
    });

    let hand = [
        c(Suit::Hearts, 1),
        c(Suit::Hearts, 2),
        c(Suit::Hearts, 3),
        c(Suit::Clubs, 7),
        c(Suit::Diamonds, 7),
        c(Suit::Spades, 4),
    ];
    let o = obs(&hand, 3);
    let legal = vec![
        Action::Discard(c(Suit::Clubs, 7)),
        Action::Discard(c(Suit::Diamonds, 7)),
    ];

    let mut gr = GreedyPlayer::new();
    assert_eq!(
        gr.act(&o, &legal),
        Action::Discard(c(Suit::Clubs, 7)),
        "greedy baseline picks 7♣ by index tiebreak"
    );
    assert_eq!(
        rb.act(&o, &legal),
        Action::Discard(c(Suit::Diamonds, 7)),
        "rule-based must avoid feeding seat 2, which is not the next seat"
    );
}

#[test]
fn rule_based_plays_three_and_four_seat_matches() {
    let rules = StandardConga::default();
    for seats in [3usize, 4] {
        let mut agents: Vec<BaselineAgent> = (0..seats)
            .map(|i| BaselineAgent::from_name("rule-based", i as u64).expect("rule-based is known"))
            .collect();
        let mut players: Vec<&mut dyn Player> =
            agents.iter_mut().map(|a| a as &mut dyn Player).collect();
        let out = run_match_n(&rules, &mut players, Seat::new(0), 11, 400);
        assert!(
            out.winner_seat.is_some(),
            "a {seats}-seat rule-based match should finish, got {out:?}"
        );
    }
}

// --- the equity agents refuse a bigger table (D62) ----------------

#[test]
fn supports_seats_names_the_two_player_only_agents() {
    for name in BaselineAgent::names() {
        assert!(
            BaselineAgent::supports_seats(name, 2),
            "{name} must support the 2-seat table it was built for"
        );
    }
    for seats in [3usize, 4] {
        assert!(!BaselineAgent::supports_seats("score-aware", seats));
        assert!(!BaselineAgent::supports_seats("clean-split-close", seats));
        for name in ["random", "greedy", "rule-based", "search", "policy"] {
            assert!(
                BaselineAgent::supports_seats(name, seats),
                "{name} is equity-free and should play at {seats} seats"
            );
        }
    }
}

/// Any non-empty legal set works: the seat-count refusal is the first
/// thing `act` does.
fn one_discard() -> (Observation, Vec<Action>) {
    let hand = [c(Suit::Clubs, 7)];
    (obs(&hand, 3), vec![Action::Discard(c(Suit::Clubs, 7))])
}

#[test]
#[should_panic(expected = "score-aware is 2-player only")]
fn score_aware_refuses_a_three_seat_table() {
    let mut a = BaselineAgent::from_name("score-aware", 1).expect("known agent");
    let (o, legal) = one_discard();
    a.act(&o, &legal);
}

#[test]
#[should_panic(expected = "clean-split-close is 2-player only")]
fn clean_split_close_refuses_a_three_seat_table() {
    let mut a = BaselineAgent::from_name("clean-split-close", 1).expect("known agent");
    let (o, legal) = one_discard();
    a.act(&o, &legal);
}

// --- two-seat behaviour is unchanged ------------------------------

/// `name` on seat 0 against its ladder neighbour on seat 1. The
/// expected values below were captured on the committed code *before*
/// slice 4 widened `rule_based`'s risk heuristic and changed the
/// rebuild conditions. Drift here means the 2-player ladder moved and
/// the m3/m5/m6 regressions no longer measure what they measured.
fn pinned(name: &str, seed: u64) -> MatchOutcome {
    let rules = StandardConga::default();
    let opponent = if name == "rule-based" {
        "greedy"
    } else {
        "rule-based"
    };
    let mut a = BaselineAgent::from_name(name, 0x11).expect("known agent");
    let mut b = BaselineAgent::from_name(opponent, 0x22).expect("known agent");
    run_match(&rules, &mut a, &mut b, Seat::new(0), seed)
}

fn assert_outcome(out: &MatchOutcome, winner: u8, hands: u32, decisions: u64, scores: &[i32]) {
    assert_eq!(out.winner_seat, Some(Seat::new(winner)));
    assert_eq!(out.hands_played, hands);
    assert_eq!(out.decisions, decisions);
    assert_eq!(out.final_scores, scores);
}

#[test]
fn rule_based_versus_greedy_is_unchanged_at_two_seats() {
    assert_outcome(&pinned("rule-based", 0), 0, 19, 581, &[76, 101]);
    assert_outcome(&pinned("rule-based", 1), 1, 14, 403, &[101, 62]);
}

#[test]
fn score_aware_versus_rule_based_is_unchanged_at_two_seats() {
    assert_outcome(&pinned("score-aware", 0), 0, 17, 532, &[68, 111]);
    assert_outcome(&pinned("score-aware", 1), 1, 19, 598, &[117, 95]);
}

#[test]
fn clean_split_close_versus_rule_based_is_unchanged_at_two_seats() {
    assert_outcome(&pinned("clean-split-close", 0), 0, 17, 530, &[55, 111]);
    assert_outcome(&pinned("clean-split-close", 1), 1, 19, 598, &[116, 95]);
}
