//! Native-Rust slice-1 smoke: drive the `Game` handle through a full
//! hand with two greedy agents, then replay the resulting log.
//!
//! Deviation from the m11 plan: the plan calls for a
//! `wasm_bindgen_test`, which requires node or a headless browser.
//! Neither is on the dev machine (D83's deno choice replaces node),
//! so we cover the pure-Rust side of the bindings here and the
//! WASM/JS boundary in the deno smoke (`smoke.js`). Both run under
//! `cargo test --workspace` and `deno run`, respectively.

use conga_wasm::{Game, replay_log_to_step_inner};

const HAND_HARD_CAP: usize = 400;

fn play_full_hand(seed: u64) -> Game {
    let mut game = Game::new(seed, "conga-standard").expect("create game");
    for _ in 0..HAND_HARD_CAP {
        if game.hand_result().is_some() {
            return game;
        }
        let action = game
            .request_ai_move("greedy")
            .expect("greedy picks an action");
        game.submit_action(action).expect("apply greedy's action");
    }
    panic!("hand did not terminate within {HAND_HARD_CAP} actions (seed {seed})");
}

#[test]
fn two_greedies_play_to_terminal() {
    let game = play_full_hand(0xC0FFEE);
    let result = game.hand_result().expect("hand finished");
    assert_eq!(result.points.len(), 2, "two seats scored");
    let total: i32 = result.points.iter().sum();
    assert!(total >= 0, "no negative sum before bonus adjustment");
}

#[test]
fn deterministic_on_the_same_seed() {
    let g1 = play_full_hand(42);
    let g2 = play_full_hand(42);
    let r1 = g1.hand_result().expect("terminal");
    let r2 = g2.hand_result().expect("terminal");
    assert_eq!(
        r1.points, r2.points,
        "deterministic scoring on the same seed"
    );
    assert_eq!(r1.closer, r2.closer, "deterministic closer");
    assert_eq!(r1.terminal, r2.terminal, "deterministic terminal kind");
}

#[test]
fn log_replays_to_each_intermediate_step() {
    let game = play_full_hand(123);
    let log = game.log();
    let total_steps = log.actions.len();
    let log_json = serde_json::to_string(&log).expect("serialize log");

    // Endpoints and a sample mid-hand step: the per-seat observations
    // should be constructible and the terminal snapshot should expose
    // the HandResult.
    for step in [0, total_steps / 2, total_steps] {
        let snap = replay_log_to_step_inner(&log_json, step).expect("replay snapshot");
        assert_eq!(snap.step, step);
        assert_eq!(snap.observations_per_seat.len(), 2);
    }
    let terminal_snap = replay_log_to_step_inner(&log_json, total_steps).expect("replay terminal");
    assert!(
        terminal_snap.hand_result.is_some(),
        "hand result is non-null at the final step"
    );
}

#[test]
fn rejects_unknown_rules_id() {
    let err = match Game::new(0, "unknown") {
        Ok(_) => panic!("accepted an unknown rules id"),
        Err(e) => e,
    };
    let msg = format!("{err}");
    assert!(msg.contains("unknown rules id"), "message: {msg}");
}

#[test]
fn rejects_deferred_agents_at_slice_1() {
    let game = Game::new(0, "conga-standard").expect("create game");
    for name in ["policy", "search", "search-cs", "search-br", "nonexistent"] {
        let err = game.request_ai_move(name).unwrap_err();
        let msg = format!("{err}");
        assert!(msg.contains("unknown or deferred agent"), "{name}: {msg}");
    }
}

#[test]
fn all_whitelisted_agents_can_pick_a_first_action() {
    // The five m6-era agents each produce a legal starting action.
    // Builds every agent once to exercise the dispatcher.
    for name in [
        "random",
        "greedy",
        "rule-based",
        "score-aware",
        "clean-split-close",
    ] {
        let game = Game::new(7, "conga-standard").expect("create game");
        let action = game
            .request_ai_move(name)
            .unwrap_or_else(|e| panic!("{name} failed: {e}"));
        let legal = game.legal_actions();
        assert!(
            legal.contains(&action),
            "{name} picked an illegal action: {action:?}"
        );
    }
}
