//! `conga-cli bench-agent` and `bench-grid` end-to-end checks (m9 A.3).
//!
//! Non-ignored tests cover what can be checked without paying for a
//! search: spec resolution (named and TOML path), the result-row
//! format over named agents, the Markdown table shape from fabricated
//! reports, and the refusal paths. Any match driven by a TOML config
//! runs a `ComposedPlayer` search, and every rollout ply pays the meld
//! solve inside `legal_actions`, so even a one-iteration config costs
//! minutes per match in a debug profile. Those runs are measurements,
//! not checks: they are `#[ignore]`d here and A.4 owns the real ones
//! through the `bench-grid` CLI.

use std::io::Cursor;
use std::path::PathBuf;

use conga_cli::bench_agent::{AgentSpec, BenchError, BenchOptions, BenchReport, run};
use conga_cli::bench_grid::{GridError, GridOptions, run as grid_run};

/// PIMC fixture used only through `AgentSpec::resolve` (no match
/// played): covers the CLI's path branch parsing the `pimc` search
/// kind. `conga-ai`'s `plug::config` tests load and build every
/// committed config the same way.
const PIMC_FIXTURE: &str = r#"
[search]
kind = "pimc"
samples = 1

[leaf]
kind = "rollout"
policy = "random"

[prior]
kind = "uniform"
"#;

/// ISMCTS fixture for the ignored end-to-end run: one iteration and a
/// `random` rollout leaf are the cheapest legal config, and still cost
/// minutes per debug-profile match.
const ISMCTS_FIXTURE: &str = r#"
[search]
kind = "ismcts"
iterations = 1

[leaf]
kind = "rollout"
policy = "random"

[prior]
kind = "uniform"
"#;

/// Create a fresh temp dir for throwaway fixture configs.
fn fixture_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("conga-bench-fixture-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn bench_agent_prints_a_row_for_random_vs_random() {
    let opts = BenchOptions {
        agent_spec: "random".into(),
        opponent_spec: "random".into(),
        deals: 10,
        seats: 2,
        seed: 1,
        samples: 50,
    };
    let mut out = Vec::new();
    let report = run(opts, Cursor::new(&mut out)).expect("bench ran");
    assert_eq!(report.seats, 2);
    assert_eq!(report.a_wins + report.b_wins + report.draws, report.games);

    let text = String::from_utf8(out).unwrap();
    assert!(
        text.contains("random vs random (seats=2):"),
        "missing label prefix in {text}"
    );
    assert!(text.contains("Wilson 95%"), "missing CI in {text}");
    assert!(text.contains("decisions/s"), "missing dec/s in {text}");
}

#[test]
fn bench_agent_rejects_unknown_shortcut() {
    let opts = BenchOptions {
        agent_spec: "no-such-agent".into(),
        opponent_spec: "random".into(),
        deals: 1,
        seats: 2,
        seed: 1,
        samples: 50,
    };
    let err = run(opts, Cursor::new(Vec::new())).expect_err("should refuse");
    match err {
        BenchError::UnknownAgent(name) => assert_eq!(name, "no-such-agent"),
        other => panic!("expected UnknownAgent, got {other:?}"),
    }
}

#[test]
fn bench_agent_resolves_named_and_path_specs() {
    // No match played: this pins the spec resolution (path detection,
    // TOML load, label) without paying for a search.
    let named = AgentSpec::resolve("random").expect("named spec");
    assert!(matches!(named, AgentSpec::Name(_)));
    assert_eq!(named.label(), "random");
    assert!(named.supports_seats(4));

    let dir = fixture_dir("resolve");
    let config_path = dir.join("fixture-pimc.toml");
    std::fs::write(&config_path, PIMC_FIXTURE).unwrap();
    let spec = AgentSpec::resolve(config_path.to_str().unwrap()).expect("path spec resolves");
    match &spec {
        AgentSpec::Config { label, .. } => {
            assert_eq!(label, "fixture-pimc");
        }
        other => panic!("expected Config spec, got {other:?}"),
    }
    // Configured players accept every seat count today (D62's refusals
    // apply to the equity-table agents, not to composed players).
    assert!(spec.supports_seats(4));
    // An unknown name is refused before any file access.
    let err = AgentSpec::resolve("no-such-agent").expect_err("unknown name should refuse");
    assert!(matches!(err, BenchError::UnknownAgent(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bench_agent_refuses_two_player_only_agent_above_two_seats() {
    // `clean-split-close` reads the 2-player equity table, so the bench
    // must refuse it at 3 seats the same way `eval` does (D62).
    let opts = BenchOptions {
        agent_spec: "clean-split-close".into(),
        opponent_spec: "random".into(),
        deals: 1,
        seats: 3,
        seed: 1,
        samples: 1,
    };
    let err = run(opts, Cursor::new(Vec::new())).expect_err("should refuse");
    match err {
        BenchError::TwoPlayerOnly { agent, seats } => {
            assert_eq!(agent, "clean-split-close");
            assert_eq!(seats, 3);
        }
        other => panic!("expected TwoPlayerOnly, got {other:?}"),
    }
}

fn fabricated_report(label_a: &str, a_wins: u32, games: u32) -> BenchReport {
    BenchReport {
        label_a: label_a.into(),
        label_b: "random".into(),
        seats: 2,
        games,
        a_wins,
        b_wins: games - a_wins,
        draws: 0,
        a_win_rate: a_wins as f64 / games as f64,
        a_lo: 0.4,
        a_hi: 0.6,
        mean_a_score: 85.4,
        mean_b_score: 90.6,
        decisions_per_second: 12.0,
        duration_ms: 3000,
    }
}

#[test]
fn bench_grid_formats_reports_as_a_markdown_table() {
    // Fabricated reports pin the table shape without playing matches;
    // the path label is shortened to the file stem in the Agent column.
    let reports = vec![
        fabricated_report("/configs/ismcts-cs.toml", 11, 20),
        fabricated_report("/configs/pimc-cs.toml", 9, 20),
    ];
    let mut out = Vec::new();
    conga_cli::bench_grid::write_markdown_table(&reports, &mut out).expect("table writes");
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("| Agent "), "no table header in {text}");
    // Header + separator + one row per report.
    let data_rows = text.lines().filter(|l| l.starts_with("| ")).count() - 2;
    assert_eq!(
        data_rows,
        reports.len(),
        "expected one data row per report in:\n{text}"
    );
    let ismcts_line = text
        .lines()
        .find(|l| l.starts_with("| ismcts-cs "))
        .unwrap_or_else(|| panic!("missing ismcts-cs row in:\n{text}"));
    assert!(
        ismcts_line.contains("| random | 2 | 11/20 | 55.0%"),
        "row content mismatch in {ismcts_line}"
    );
    assert!(
        text.lines().any(|l| l.starts_with("| pimc-cs ")),
        "missing pimc-cs row in:\n{text}"
    );
}

#[test]
fn bench_grid_rejects_empty_dir() {
    let dir = fixture_dir("empty");
    let opts = GridOptions {
        dir: dir.clone(),
        opponent_spec: "random".into(),
        deals: 1,
        seats: 2,
        seed: 1,
        samples: 1,
    };
    let err = grid_run(opts, Cursor::new(Vec::new())).expect_err("should fail on empty dir");
    match err {
        GridError::EmptyDir(_) => {}
        other => panic!("expected EmptyDir, got {other:?}"),
    }
    let _ = std::fs::remove_dir(&dir);
}

/// Manual bench, not a test-suite check: plays the cheapest legal
/// config (one ISMCTS iteration, random leaf) through a real paired
/// match against random. Still minutes in a debug profile, because
/// every rollout ply pays the meld solve inside `legal_actions`.
#[test]
#[ignore = "config-driven match; minutes even at the cheapest legal budget"]
fn bench_agent_plays_a_toml_config_end_to_end() {
    let dir = fixture_dir("play");
    let config_path = dir.join("fixture-ismcts.toml");
    std::fs::write(&config_path, ISMCTS_FIXTURE).unwrap();
    let opts = BenchOptions {
        agent_spec: config_path.to_str().unwrap().to_string(),
        opponent_spec: "random".into(),
        deals: 1,
        seats: 2,
        seed: 1,
        samples: 1,
    };
    let mut out = Vec::new();
    let report = run(opts, Cursor::new(&mut out)).expect("bench ran");
    assert_eq!(report.seats, 2);
    assert_eq!(report.games, 2);
    assert_eq!(report.a_wins + report.b_wins + report.draws, report.games);
    // The row keeps the spec as given; the grid table shortens it to
    // the file stem.
    assert_eq!(report.label_a, config_path.to_str().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Manual bench, not a test-suite check: runs every committed config
/// (including the 500-iteration ISMCTS ones) against random through the
/// full grid pipeline, dir listing through Markdown table.
#[test]
#[ignore = "full-budget manual bench over all committed configs; minutes per ISMCTS config"]
fn bench_grid_writes_a_markdown_table_over_all_committed_configs() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../conga-ai/configs");
    let opts = GridOptions {
        dir: dir.clone(),
        opponent_spec: "random".into(),
        deals: 2,
        seats: 2,
        seed: 1,
        samples: 2,
    };
    let mut out = Vec::new();
    let reports = grid_run(opts, Cursor::new(&mut out)).expect("grid ran");
    assert!(
        !reports.is_empty(),
        "committed configs dir {} produced no rows",
        dir.display()
    );
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("| Agent "), "no table header in {text}");
    // One row per config: header + separator + rows.
    let data_rows = text.lines().filter(|l| l.starts_with("| ")).count() - 2;
    assert_eq!(
        data_rows,
        reports.len(),
        "expected one data row per report in:\n{text}"
    );
}
