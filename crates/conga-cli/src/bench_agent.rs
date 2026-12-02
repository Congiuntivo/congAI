//! `conga-cli bench-agent` (m9 slice A.3).
//!
//! Resolves two agent specs (each a `BaselineAgent::names()` entry or a
//! path to a `ComposedConfig` TOML) and plays them against each other
//! over `deals` paired matches at 2 seats or `deals` rotations at 3 or
//! 4. Writes a single result row: wins, Wilson 95% CI, mean scores,
//! decisions/sec, duration.
//!
//! Composable building block for A.4's ablation grid: `bench-grid` fans
//! out over a directory of configs and tables up the rows.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use conga_ai::{
    BaselineAgent, ComposedConfig, ConfigError, DEFAULT_MAX_HANDS, DEFAULT_SEARCH_SAMPLES,
    RotationBatch, RotationReport, build_player as build_configured_player, report_from_pairs,
    report_from_rotations, run_batch_parallel, run_rotation_batch, wilson_ci,
};
use conga_core::Seat;
use conga_rules::StandardConga;

const SEED_A_SALT: u64 = 0xA1A1_A1A1_A1A1_A1A1;
const SEED_B_SALT: u64 = 0xB2B2_B2B2_B2B2_B2B2;
const Z: f64 = 1.96;

#[derive(Debug)]
pub enum BenchError {
    UnknownAgent(String),
    Config(ConfigError),
    BadSeats(u8),
    TwoPlayerOnly { agent: String, seats: u8 },
    Io(std::io::Error),
}

impl std::fmt::Display for BenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BenchError::UnknownAgent(name) => write!(f, "unknown agent: {name}"),
            BenchError::Config(e) => write!(f, "{e}"),
            BenchError::BadSeats(n) => write!(f, "seats must be 2, 3 or 4, got {n}"),
            BenchError::TwoPlayerOnly { agent, seats } => write!(
                f,
                "{agent} is 2-player only; refused at {seats} seats (D62)"
            ),
            BenchError::Io(e) => write!(f, "io: {e}"),
        }
    }
}

impl std::error::Error for BenchError {}

impl From<std::io::Error> for BenchError {
    fn from(e: std::io::Error) -> Self {
        BenchError::Io(e)
    }
}

impl From<ConfigError> for BenchError {
    fn from(e: ConfigError) -> Self {
        BenchError::Config(e)
    }
}

/// A resolved agent spec. Either a named shortcut (resolved through
/// `BaselineAgent::from_name_with_samples`) or a loaded TOML config
/// (built fresh each time through `build_configured_player`).
#[derive(Debug, Clone)]
pub enum AgentSpec {
    Name(String),
    Config {
        /// Display label (file stem) used in result rows.
        label: String,
        config: ComposedConfig,
    },
}

impl AgentSpec {
    /// Parse a spec string. Treats the string as a path if it contains a
    /// slash or ends in `.toml`; otherwise looks it up in
    /// `BaselineAgent::names()`.
    pub fn resolve(s: &str) -> Result<Self, BenchError> {
        if looks_like_path(s) {
            let path = Path::new(s);
            let config = ComposedConfig::load(path)?;
            let label = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(s)
                .to_string();
            Ok(AgentSpec::Config { label, config })
        } else if BaselineAgent::names().contains(&s) {
            Ok(AgentSpec::Name(s.to_string()))
        } else {
            Err(BenchError::UnknownAgent(s.to_string()))
        }
    }

    pub fn label(&self) -> &str {
        match self {
            AgentSpec::Name(n) => n,
            AgentSpec::Config { label, .. } => label,
        }
    }

    pub fn supports_seats(&self, seats: u8) -> bool {
        match self {
            AgentSpec::Name(n) => BaselineAgent::supports_seats(n, seats as usize),
            // Configured players all accept N seats today; nothing in
            // the A.3 TOML schema reads the 2-player equity table.
            AgentSpec::Config { .. } => true,
        }
    }

    pub fn build(&self, seed: u64, samples: u32) -> BaselineAgent {
        match self {
            AgentSpec::Name(n) => BaselineAgent::from_name_with_samples(n, seed, samples)
                .expect("validated at resolve time"),
            AgentSpec::Config { config, .. } => BaselineAgent::Configured(
                build_configured_player(config, seed).expect("validated at resolve time"),
            ),
        }
    }
}

fn looks_like_path(s: &str) -> bool {
    s.contains('/') || s.contains('\\') || s.ends_with(".toml")
}

pub struct BenchOptions {
    pub agent_spec: String,
    pub opponent_spec: String,
    pub deals: u32,
    pub seats: u8,
    pub seed: u64,
    pub samples: u32,
}

#[derive(Debug)]
pub struct BenchReport {
    pub label_a: String,
    pub label_b: String,
    pub seats: u8,
    pub games: u32,
    pub a_wins: u32,
    pub b_wins: u32,
    pub draws: u32,
    pub a_win_rate: f64,
    pub a_lo: f64,
    pub a_hi: f64,
    pub mean_a_score: f64,
    pub mean_b_score: f64,
    pub decisions_per_second: f64,
    pub duration_ms: u64,
}

pub fn run<W: Write>(opts: BenchOptions, mut out: W) -> Result<BenchReport, BenchError> {
    if !(2..=4).contains(&opts.seats) {
        return Err(BenchError::BadSeats(opts.seats));
    }
    let agent = AgentSpec::resolve(&opts.agent_spec)?;
    let opponent = AgentSpec::resolve(&opts.opponent_spec)?;
    for spec in [&agent, &opponent] {
        if !spec.supports_seats(opts.seats) {
            return Err(BenchError::TwoPlayerOnly {
                agent: spec.label().to_string(),
                seats: opts.seats,
            });
        }
    }

    let report = if opts.seats == 2 {
        run_paired(&opts, &agent, &opponent)
    } else {
        run_rotation(&opts, &agent, &opponent)
    };
    write_row(&report, &mut out)?;
    Ok(report)
}

fn run_paired(opts: &BenchOptions, agent: &AgentSpec, opponent: &AgentSpec) -> BenchReport {
    let rules = StandardConga::default();
    let pairs = opts.deals.max(1);
    let seed_a = opts.seed.wrapping_add(SEED_A_SALT);
    let seed_b = opts.seed.wrapping_add(SEED_B_SALT);
    let agent = agent.clone();
    let opponent = opponent.clone();
    let samples = opts.samples;
    let builder_a = move || agent.build(seed_a, samples);
    let builder_b = move || opponent.build(seed_b, samples);
    let started = Instant::now();
    // D76: parallel across pairs, bit-identical to the serial
    // `run_batch` at the same seed (same per-pair streams, same
    // order). One ISMCTS-500 match costs minutes of CPU, so the serial
    // loop does not fit any full-budget bench.
    let results = run_batch_parallel(&rules, builder_a, builder_b, pairs, opts.seed, Seat::new(1));
    let elapsed = started.elapsed();
    let report = report_from_pairs(&results, elapsed);
    let (lo, hi) = wilson_ci(report.a_wins, report.games, Z);
    BenchReport {
        label_a: opts.agent_spec.clone(),
        label_b: opts.opponent_spec.clone(),
        seats: 2,
        games: report.games,
        a_wins: report.a_wins,
        b_wins: report.b_wins,
        draws: report.draws,
        a_win_rate: report.a_win_rate(),
        a_lo: lo,
        a_hi: hi,
        mean_a_score: report.mean_a_score,
        mean_b_score: report.mean_b_score,
        decisions_per_second: report.decisions_per_second,
        duration_ms: report.duration_ms,
    }
}

fn run_rotation(opts: &BenchOptions, agent: &AgentSpec, opponent: &AgentSpec) -> BenchReport {
    let rules = StandardConga::default();
    let seats = opts.seats;
    let rotations = opts.deals.div_ceil(seats as u32).max(1);
    let seed_solo = opts.seed.wrapping_add(SEED_A_SALT);
    let seed_field = opts.seed.wrapping_add(SEED_B_SALT);
    let agent = agent.clone();
    let opponent = opponent.clone();
    let samples = opts.samples;
    let builder_solo = move || agent.build(seed_solo, samples);
    let builder_field = move || opponent.build(seed_field, samples);
    let started = Instant::now();
    let batch = RotationBatch {
        seats_count: seats,
        rotations,
        start_seed: opts.seed,
        starting_dealer: Seat::new(0),
        max_hands: DEFAULT_MAX_HANDS,
    };
    let results = run_rotation_batch(&rules, builder_solo, builder_field, batch);
    let elapsed = started.elapsed();
    let rr: RotationReport = report_from_rotations(seats, &results, elapsed);
    let (lo, hi) = wilson_ci(rr.solo_wins, rr.matches, Z);
    // Per-match scores are not tracked by RotationReport today; the
    // bench row reports NaN so the Markdown cell stays aligned and the
    // consumer can filter. A.4 adds score aggregation to the rotation
    // harness if it turns out to matter.
    BenchReport {
        label_a: opts.agent_spec.clone(),
        label_b: opts.opponent_spec.clone(),
        seats,
        games: rr.matches,
        a_wins: rr.solo_wins,
        b_wins: rr.field_wins,
        draws: rr.draws,
        a_win_rate: rr.solo_win_rate(),
        a_lo: lo,
        a_hi: hi,
        mean_a_score: f64::NAN,
        mean_b_score: f64::NAN,
        decisions_per_second: rr.decisions_per_second,
        duration_ms: rr.duration_ms,
    }
}

fn write_row<W: Write>(report: &BenchReport, out: &mut W) -> std::io::Result<()> {
    writeln!(
        out,
        "{a} vs {b} (seats={seats}): {wins}/{games} = {rate:.1}%, Wilson 95% [{lo:.1}%, {hi:.1}%], mean score {ma:.1} vs {mb:.1}, decisions/s {dps:.0}, duration {sec}.{ms:03}s",
        a = report.label_a,
        b = report.label_b,
        seats = report.seats,
        wins = report.a_wins,
        games = report.games,
        rate = report.a_win_rate * 100.0,
        lo = report.a_lo * 100.0,
        hi = report.a_hi * 100.0,
        ma = report.mean_a_score,
        mb = report.mean_b_score,
        dps = report.decisions_per_second,
        sec = report.duration_ms / 1000,
        ms = report.duration_ms % 1000,
    )
}

/// `DEFAULT_SEARCH_SAMPLES` re-exported here as the bench-agent default
/// so the CLI layer does not pull a workspace-crate constant through a
/// second path.
pub const DEFAULT_BENCH_SAMPLES: u32 = DEFAULT_SEARCH_SAMPLES;
