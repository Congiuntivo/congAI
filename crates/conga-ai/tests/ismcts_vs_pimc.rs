//! m9 slice A.1 smoke: SO-ISMCTS vs PIMC head-to-head.
//!
//! Both agents share the same `RolloutPolicy::CleanSplit` leaf, so the
//! only axis under test is the search structure. PIMC runs at 50
//! samples per decision (its m7 configuration); ISMCTS runs at 500
//! iterations per decision, which matches PIMC's nominal rollout count
//! when `|legal| ≈ 10`. At smaller legal sets PIMC does fewer rollouts
//! total, which is the familiar PIMC-is-cheaper caveat and part of the
//! "same budget, same leaf" comparison this slice is here to establish.
//!
//! Pass criterion: ISMCTS wins strictly more than 50% of the paired
//! matches with the Wilson 95% lower bound above 0.5. If this clears,
//! the structural search fix shows up without any new networks; if it
//! does not, D66's MO-ISMCTS fallback (A1) is the next step.
//!
//! Marked `#[ignore]`: both agents do ~500 rollouts per decision, which
//! on CPU gives ~1 decision/sec per side. 100 paired deals sized at the
//! reduced Phase A iteration budget (100 iters ISMCTS / 10 samples PIMC)
//! is the next tractable measurement point; today's 500-iter / 50-sample
//! shape is the full A.4 cost per cell and runs once the value-head leaf
//! lands in Phase B. Run with
//! `cargo test -p conga-ai --test ismcts_vs_pimc --release -- --ignored --nocapture`.

use std::time::Instant;

use conga_ai::{
    IsmctsPlayer, RolloutPolicy, SearchPlayer, report_from_pairs, run_batch, wilson_ci,
};
use conga_core::Seat;
use conga_rules::StandardConga;

const Z: f64 = 1.96;

const ISMCTS_SEED: u64 = 0xA11_C7501;
const PIMC_SEED: u64 = 0xB11_C7501;
const MATCH_SEED: u64 = 0x1;

const ISMCTS_ITERATIONS: u32 = 500;
const PIMC_SAMPLES: u32 = 50;

#[test]
#[ignore = "slow (100 paired deals of PIMC+ISMCTS at full matched budget, ~20 CPU-hours on 1 core / ~2 h on 12 cores release). Run with --release --ignored --nocapture"]
fn ismcts_beats_pimc_at_matched_budget() {
    let rules = StandardConga::default();
    let pairs = 100;
    let builder_a = move || {
        IsmctsPlayer::new(ISMCTS_ITERATIONS, ISMCTS_SEED)
            .with_rollout_policy(RolloutPolicy::CleanSplit)
    };
    let builder_b = move || {
        SearchPlayer::new(PIMC_SAMPLES, PIMC_SEED).with_rollout_policy(RolloutPolicy::CleanSplit)
    };

    let started = Instant::now();
    let results = run_batch(
        &rules,
        builder_a,
        builder_b,
        pairs,
        MATCH_SEED,
        Seat::new(0),
    );
    let elapsed = started.elapsed();
    let report = report_from_pairs(&results, elapsed);

    let (lo, hi) = wilson_ci(report.a_wins, report.games, Z);
    eprintln!(
        "ismcts(iter={ISMCTS_ITERATIONS}, clean-split) vs pimc(samples={PIMC_SAMPLES}, clean-split): {}/{} = {:.1}%, Wilson 95% [{:.1}%, {:.1}%], mean score {:.1} vs {:.1}, decisions/s {:.0}, duration {}.{:03}s",
        report.a_wins,
        report.games,
        report.a_win_rate() * 100.0,
        lo * 100.0,
        hi * 100.0,
        report.mean_a_score,
        report.mean_b_score,
        report.decisions_per_second,
        report.duration_ms / 1000,
        report.duration_ms % 1000,
    );

    assert!(
        lo > 0.5,
        "ismcts_beats_pimc_at_matched_budget: wins {}/{}, Wilson lo {:.4} (expected > 0.5)",
        report.a_wins,
        report.games,
        lo,
    );
}
