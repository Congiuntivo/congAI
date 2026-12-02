//! Phase A exit regression and grid wiring (m9 slice A.4, D76).
//!
//! D75: the primary metric is win rate vs `clean-split-close` at
//! matched decisions/sec. The Phase A champion is
//! `configs/phase_a/ismcts-cs-policy.toml`: SO-ISMCTS + CleanSplit
//! leaf + the m7 policy-net prior (D66). The `#[ignore]`d regression
//! asserts the champion beats `clean-split-close` with the Wilson 95%
//! lower bound above 0.5 over 2000 paired deals (4000 matches).
//!
//! Cost (D76): measured on this machine (release, seed 164), one
//! paired deal of the champion vs `clean-split-close` takes 780.8 s
//! (two matches, serial within the pair), so a match is ≈ 6.5 CPU-min
//! and 4000 matches is ≈ 430 CPU-hours — ≈ 18 days serial, ≈ 36 h
//! wall on 12 cores through `run_batch_parallel`. Never run it
//! through the serial `run_batch`.

use std::path::Path;

use conga_ai::{
    BaselineAgent, ComposedConfig, build_player, report_from_pairs, run_batch_parallel, wilson_ci,
};
use conga_core::Seat;
use conga_rules::StandardConga;

const Z: f64 = 1.96;

const CHAMPION_SEED: u64 = 0xA5E_9A4171;
const CSC_SEED: u64 = 0xB5E_9A4171;
/// Fresh match seed: m6's regression used 0x0 and 0x1, A.1's smoke 0x1.
const MATCH_SEED: u64 = 0xA4;

#[test]
fn phase_a_configs_all_load_and_build() {
    // Wiring check, no matches played (D76: a config-driven match is
    // a search benchmark). Eight cells = {PIMC, SO-ISMCTS} ×
    // {CleanSplit, Greedy leaf} × {Uniform, m7-policy prior}; the
    // seat counts are CLI arguments, not config fields.
    let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/configs/phase_a"));
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext == "toml")
        })
        .collect();
    paths.sort();
    assert_eq!(
        paths.len(),
        8,
        "the grid is eight cells; found {:?}",
        paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
    );
    for path in paths {
        let config =
            ComposedConfig::load(&path).unwrap_or_else(|e| panic!("load {}: {e}", path.display()));
        let _player =
            build_player(&config, 0x1).unwrap_or_else(|e| panic!("build {}: {e}", path.display()));
    }
}

#[test]
#[ignore = "slow: the Phase A exit gate at full budget, measured ≈430 CPU-hours (≈36 h wall on 12 cores, release, via run_batch_parallel). Run with --release --ignored --nocapture"]
fn ismcts_cs_policy_beats_clean_split_close() {
    let rules = StandardConga::default();
    let pairs = 2000;
    let champion = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/configs/phase_a/ismcts-cs-policy.toml"
    );
    let builder_champion = move || {
        BaselineAgent::from_path(Path::new(champion), CHAMPION_SEED).expect("champion config loads")
    };
    let builder_csc =
        move || BaselineAgent::from_name("clean-split-close", CSC_SEED).expect("csc resolves");

    let started = std::time::Instant::now();
    let results = run_batch_parallel(
        &rules,
        builder_champion,
        builder_csc,
        pairs,
        MATCH_SEED,
        Seat::new(0),
    );
    let elapsed = started.elapsed();
    let report = report_from_pairs(&results, elapsed);
    let (lo, hi) = wilson_ci(report.a_wins, report.games, Z);
    println!(
        "ismcts-cs-policy vs clean-split-close: {}/{} = {:.1}%, Wilson 95% [{:.1}%, {:.1}%], mean score {:.1} vs {:.1}, {:.1} decisions/s, {:.1}s wall",
        report.a_wins,
        report.games,
        report.a_win_rate() * 100.0,
        lo * 100.0,
        hi * 100.0,
        report.mean_a_score,
        report.mean_b_score,
        report.decisions_per_second,
        elapsed.as_secs_f64(),
    );
    assert!(
        lo > 0.5,
        "Phase A exit test not met: {}/{} = {:.1}%, Wilson 95% lower bound {:.1} <= 50%",
        report.a_wins,
        report.games,
        report.a_win_rate() * 100.0,
        lo * 100.0
    );
}
