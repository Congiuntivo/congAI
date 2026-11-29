//! `conga-cli eval` end-to-end: runs the subcommand's `run` fn against
//! real baselines and checks the report shape.

use std::io::Cursor;

use conga_cli::eval::{EvalError, EvalOptions, RotationOptions, run, run_rotation};

#[test]
fn eval_prints_a_report_for_random_vs_random() {
    let opts = EvalOptions {
        agent_a: "random".into(),
        agent_b: "random".into(),
        games: 20,
        seed: 1,
        samples: 50,
    };
    let mut out = Vec::new();
    let r = run(opts, Cursor::new(&mut out)).expect("eval ran");
    assert_eq!(r.games, 20);
    assert_eq!(r.a_wins + r.b_wins + r.draws, r.games);

    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("Eval: random vs random"));
    assert!(text.contains("95% Wilson CI"));
    assert!(text.contains("Hands per match"));
    assert!(text.contains("Decisions/sec"));
}

#[test]
fn eval_greedy_beats_random_cleanly_on_small_sample() {
    // Not the regression test — just a smoke check that the
    // pipeline produces a greedy-favoured result on a short run.
    let opts = EvalOptions {
        agent_a: "greedy".into(),
        agent_b: "random".into(),
        games: 50,
        seed: 0xC0FFEE,
        samples: 50,
    };
    let mut out = Vec::new();
    let r = run(opts, Cursor::new(&mut out)).expect("eval ran");
    assert!(
        r.a_wins > r.b_wins,
        "greedy should beat random on 50 games (got {} vs {})",
        r.a_wins,
        r.b_wins
    );
}

#[test]
fn eval_rejects_unknown_agent_names() {
    let opts = EvalOptions {
        agent_a: "mcts".into(),
        agent_b: "random".into(),
        games: 2,
        seed: 1,
        samples: 50,
    };
    let err = run(opts, Cursor::new(Vec::new())).expect_err("mcts should be rejected");
    assert!(matches!(err, EvalError::UnknownAgent(ref n) if n == "mcts"));
}

#[test]
fn eval_at_four_seats_reports_every_seat() {
    let opts = RotationOptions {
        solo: "greedy".into(),
        field: "random".into(),
        seats: 4,
        games: 8,
        seed: 3,
        samples: 50,
    };
    let mut out = Vec::new();
    let r = run_rotation(opts, Cursor::new(&mut out)).expect("rotation ran");
    // 8 games at 4 seats rounds up to 2 deals, i.e. 8 matches.
    assert_eq!(r.matches, 8);
    assert_eq!(r.matches_by_seat, vec![2, 2, 2, 2]);
    assert_eq!(r.solo_wins + r.field_wins + r.draws, r.matches);

    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("1x greedy vs 3x random at 4 seats"), "{text}");
    assert!(text.contains("fair share"), "{text}");
    assert!(text.contains("Per seat:"), "{text}");
    for seat in 0..4 {
        assert!(text.contains(&format!("seat {seat}:")), "{text}");
    }
}

#[test]
fn eval_refuses_the_two_player_only_agents_above_two_seats() {
    for agent in ["score-aware", "clean-split-close"] {
        let opts = RotationOptions {
            solo: agent.into(),
            field: "greedy".into(),
            seats: 3,
            games: 3,
            seed: 1,
            samples: 50,
        };
        let err = run_rotation(opts, Cursor::new(Vec::new()))
            .expect_err("{agent} should be refused at 3 seats");
        match &err {
            EvalError::TwoPlayerOnly { agent: a, seats } => {
                assert_eq!(a, agent);
                assert_eq!(*seats, 3);
            }
            other => panic!("expected a TwoPlayerOnly refusal, got {other:?}"),
        }
        // The message has to say why, not just that it failed.
        let text = err.to_string();
        assert!(text.contains("2-player only"), "{text}");
        assert!(text.contains("equity table"), "{text}");
    }
}

#[test]
fn eval_rejects_a_seat_count_the_engine_cannot_deal() {
    let opts = RotationOptions {
        solo: "greedy".into(),
        field: "random".into(),
        seats: 5,
        games: 5,
        seed: 1,
        samples: 50,
    };
    let err = run_rotation(opts, Cursor::new(Vec::new())).expect_err("5 seats should be rejected");
    assert!(matches!(err, EvalError::BadSeats(5)));
}

#[test]
fn eval_games_is_rounded_up_to_the_next_even_number_of_matches() {
    // Asking for 3 games means 2 paired matches (4 total matches).
    let opts = EvalOptions {
        agent_a: "random".into(),
        agent_b: "random".into(),
        games: 3,
        seed: 1,
        samples: 50,
    };
    let mut out = Vec::new();
    let r = run(opts, Cursor::new(&mut out)).expect("eval ran");
    assert_eq!(r.games, 4);
}
