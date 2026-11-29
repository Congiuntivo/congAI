//! m8 slice 1: measure how 3 and 4 player hands actually behave before
//! any of the multiplayer work is designed around a guess.
//!
//! The deal is `7N + 1` cards (C3: the starter gets one extra), so the
//! stock shrinks fast as seats are added: 25 cards at 2 seats, 18 at 3,
//! 11 at 4. C4 caps reshuffles at 3 per hand. If 4-player hands mostly
//! stalemate then every seat scores 0, nobody is ever eliminated and a
//! match cannot terminate at all — which would re-cut the rest of the
//! milestone, so it gets measured first.
//!
//! Hands are driven directly through `new_hand` → `legal_actions` →
//! `act` → `apply` with no `MatchState` and no eval harness, so the
//! hand-level measurements depend on nothing built in the later slices.
//! The match-level measurement needs `MatchState` to know who is still at
//! the table, so it deals each hand to the active seats; it was written
//! against the pre-C5 behaviour where an eliminated seat kept playing and
//! was moved onto the C5 mappings when slice 3 landed them.

use conga_ai::{GreedyPlayer, Player};
use conga_core::{
    Action, Event, HandResult, HandTerminal, MatchStatus, RandomChance, RuleSet, Seat,
};
use conga_rules::StandardConga;
use conga_server::MatchState;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;

/// Hard stop for the match-level measurement. A match whose every hand
/// stalemates never changes a score and so never eliminates anyone;
/// without a cap that is an infinite loop.
const MAX_HANDS: u32 = 500;

struct HandStats {
    stalemated: bool,
    actions: u32,
    reshuffles: u8,
}

/// Play one hand of `seats_count` greedy agents from `scores`, driving
/// the engine directly.
fn play_hand(
    rules: &StandardConga,
    seats_count: u8,
    scores: &[i32],
    dealer: Seat,
    chance: &mut RandomChance<ChaCha8Rng>,
) -> (HandStats, HandResult) {
    let mut agents: Vec<GreedyPlayer> = (0..seats_count).map(|_| GreedyPlayer::new()).collect();
    let mut state = rules.new_hand(scores, dealer, chance);
    let mut actions_buf: Vec<Action> = Vec::new();
    let mut events_buf: Vec<Event> = Vec::new();
    let mut actions = 0u32;

    let result = loop {
        if let Some(result) = rules.hand_result(&state) {
            break result;
        }
        let current = state.current_seat;
        let obs = rules.observe(&state, current);
        actions_buf.clear();
        rules.legal_actions(&state, &mut actions_buf);
        assert!(
            !actions_buf.is_empty(),
            "engine produced no legal actions mid-hand at {seats_count} seats"
        );
        let action = agents[current.index() as usize].act(&obs, &actions_buf);
        actions += 1;
        events_buf.clear();
        rules.apply(&mut state, action, chance, &mut events_buf);
        for event in &events_buf {
            for agent in agents.iter_mut() {
                agent.notify(event);
            }
        }
    };

    let stats = HandStats {
        stalemated: result.terminal == HandTerminal::Stalemate,
        actions,
        reshuffles: state.reshuffles_this_hand,
    };
    (stats, result)
}

/// Non-ignored: pins the deal arithmetic the whole slice reasons about.
/// A 4-seat hand deals 29 of the 40 cards and leaves an 11-card stock.
#[test]
fn deal_leaves_a_thin_stock_at_four_seats() {
    let rules = StandardConga::default();
    let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(7));
    for seats in 2u8..=4 {
        let scores = vec![0; seats as usize];
        let state = rules.new_hand(&scores, Seat::new(0), &mut chance);
        let dealt: usize = state.hands.iter().map(|h| h.len() as usize).sum();
        assert_eq!(
            dealt,
            7 * seats as usize + 1,
            "{seats} seats: expected 7N+1 cards dealt (C3)"
        );
        assert!(state.discard_pile.is_empty(), "C3: pile starts empty");
        assert_eq!(
            state.stock.len(),
            40 - dealt,
            "{seats} seats: stock is the rest of the deck"
        );
    }
}

/// Hand-level measurement: stalemate rate and hand length per seat
/// count, under greedy play from a fresh 0-0 score line.
#[test]
#[ignore = "measurement, run with --ignored --nocapture"]
fn measure_hand_outcomes_by_seat_count() {
    let rules = StandardConga::default();
    const HANDS: u32 = 3000;

    println!("\n== hand-level, {HANDS} hands per seat count, greedy ==");
    println!("seats  stock  stalemate%  mean actions  mean reshuffles");
    for seats in 2u8..=4 {
        let scores = vec![0; seats as usize];
        let mut stalemates = 0u32;
        let mut total_actions = 0u64;
        let mut total_reshuffles = 0u64;
        let stock_after_deal = 40 - (7 * seats as usize + 1);

        for seed in 0..HANDS {
            let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seed as u64));
            let dealer = Seat::new((seed % seats as u32) as u8);
            let (stats, _) = play_hand(&rules, seats, &scores, dealer, &mut chance);
            if stats.stalemated {
                stalemates += 1;
            }
            total_actions += stats.actions as u64;
            total_reshuffles += stats.reshuffles as u64;
        }

        println!(
            "{seats:>5}  {stock_after_deal:>5}  {:>9.1}%  {:>12.1}  {:>15.2}",
            100.0 * stalemates as f64 / HANDS as f64,
            total_actions as f64 / HANDS as f64,
            total_reshuffles as f64 / HANDS as f64,
        );
    }
}

/// Match-level measurement: can a 3 or 4 player match reach a winner at
/// all, and how many hands does it take? Runs on the pre-C5 behaviour
/// where eliminated seats keep playing, so these numbers are the
/// baseline slice 3 changes.
#[test]
#[ignore = "measurement, run with --ignored --nocapture"]
fn measure_match_length_by_seat_count() {
    let rules = StandardConga::default();
    const MATCHES: u32 = 200;

    println!("\n== match-level, {MATCHES} matches per seat count, greedy ==");
    println!("seats  finished%  mean hands  mean actions  hands/s");
    for seats in 2u8..=4 {
        let mut finished = 0u32;
        let mut total_hands = 0u64;
        let mut total_actions = 0u64;
        let start = std::time::Instant::now();

        for seed in 0..MATCHES {
            let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seed as u64));
            let mut match_state = MatchState::new(seats, Seat::new(0));
            while !match_state.is_finished() && match_state.hands_played < MAX_HANDS {
                let active = match_state.active_scores();
                let (stats, result) = play_hand(
                    &rules,
                    active.len() as u8,
                    &active,
                    match_state.hand_dealer(),
                    &mut chance,
                );
                total_actions += stats.actions as u64;
                match_state.finish_hand(&rules, &result);
            }
            if matches!(match_state.status, MatchStatus::Winner(_)) {
                finished += 1;
            }
            total_hands += match_state.hands_played as u64;
        }

        let secs = start.elapsed().as_secs_f64();
        println!(
            "{seats:>5}  {:>8.1}%  {:>10.1}  {:>12.1}  {:>7.0}",
            100.0 * finished as f64 / MATCHES as f64,
            total_hands as f64 / MATCHES as f64,
            total_actions as f64 / MATCHES as f64,
            total_hands as f64 / secs,
        );
    }
}
