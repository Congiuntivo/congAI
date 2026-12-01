//! Slice-4 native test: drive `conga_wasm::Game` through a full
//! match-to-100 by looping hands, calling `new_with_scores` for each
//! new hand with the accumulated scores and the rotated dealer, and
//! asserting the match terminates with a winner. Mirrors the hand
//! loop the Svelte `/play` controller runs (D80, D84).

use conga_wasm::Game;

/// Match terminates when a seat's score exceeds this value.
///
/// Mirrors `StandardConga::elimination_score`, which is `100` in
/// `crates/conga-rules/src/standard.rs`. A duplicate is acceptable
/// here because this test documents the match contract visible at
/// the WASM surface: the JS controller runs the same loop and uses
/// the same cap.
const ELIMINATION_SCORE: i32 = 100;

const HANDS_HARD_CAP: u32 = 500;
const HAND_ACTIONS_CAP: u32 = 400;

/// Drive one match to a winner between two agents. Returns the
/// final match scores and the number of hands played.
fn play_match(seat_0: &str, seat_1: &str, start_seed: u64) -> (Vec<i32>, u32) {
    let mut scores = vec![0i32, 0];
    let mut dealer: u8 = 0;
    let mut hand_num: u32 = 0;

    while !match_is_over(&scores) && hand_num < HANDS_HARD_CAP {
        let seed = start_seed.wrapping_add(hand_num as u64);
        let mut game = Game::new_with_scores(seed, "conga-standard", scores.clone(), dealer)
            .expect("new_with_scores");

        for _ in 0..HAND_ACTIONS_CAP {
            if game.hand_result().is_some() {
                break;
            }
            let acting = game.current_seat().index();
            let agent_name = if acting == 0 { seat_0 } else { seat_1 };
            let action = game
                .request_ai_move(agent_name)
                .unwrap_or_else(|e| panic!("{agent_name} failed: {e}"));
            game.submit_action(action)
                .unwrap_or_else(|e| panic!("submit failed: {e}"));
        }

        let result = game
            .hand_result()
            .unwrap_or_else(|| panic!("hand {hand_num} did not terminate"));
        for (i, points) in result.points.iter().enumerate() {
            scores[i] = scores[i].saturating_add(*points);
        }
        dealer = (dealer + 1) % 2;
        hand_num += 1;
    }

    (scores, hand_num)
}

fn match_is_over(scores: &[i32]) -> bool {
    scores.iter().any(|&s| s > ELIMINATION_SCORE)
}

#[test]
fn match_to_100_greedy_vs_clean_split_close() {
    let (scores, hands) = play_match("greedy", "clean-split-close", 0xA5A5);
    assert!(
        match_is_over(&scores),
        "match did not terminate in {hands} hands (scores {scores:?})"
    );
    let winner = scores
        .iter()
        .enumerate()
        .max_by_key(|&(_, &s)| s)
        .map(|(i, _)| i)
        .expect("non-empty scores");
    assert_eq!(scores.len(), 2);
    assert!(
        scores[winner] > ELIMINATION_SCORE,
        "winning seat should have exceeded {ELIMINATION_SCORE}, scores {scores:?}"
    );
}

#[test]
fn match_is_deterministic_on_the_same_seed() {
    let (scores_a, hands_a) = play_match("greedy", "clean-split-close", 42);
    let (scores_b, hands_b) = play_match("greedy", "clean-split-close", 42);
    assert_eq!(scores_a, scores_b, "deterministic match scores");
    assert_eq!(hands_a, hands_b, "deterministic hand count");
}

#[test]
fn rejects_wrong_seat_count_in_new_with_scores() {
    for bad_scores in [vec![0], vec![0, 0, 0]] {
        match Game::new_with_scores(0, "conga-standard", bad_scores.clone(), 0) {
            Ok(_) => panic!("accepted bad scores {bad_scores:?}"),
            Err(e) => {
                let msg = format!("{e}");
                assert!(msg.contains("out of range"), "{msg}");
            }
        }
    }
}

#[test]
fn rejects_out_of_range_dealer() {
    match Game::new_with_scores(0, "conga-standard", vec![0, 0], 2) {
        Ok(_) => panic!("accepted dealer 2 for a 2-seat table"),
        Err(e) => assert!(format!("{e}").contains("out of range")),
    }
}
