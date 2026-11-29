//! `conga-cli eval` — run `games` matches between two baseline agents,
//! print a 95% Wilson confidence interval on A's win rate, mean scores
//! and timing. Headless and single-threaded.
//!
//! At two seats that is a head-to-head over paired deals ([`run`]). At
//! three or four it is the rotation protocol instead ([`run_rotation`],
//! D63): one copy of A against a field of B, rotated through every
//! seat on the same deal, and the win rate is read against the `1 / N`
//! fair share rather than 0.5.

use std::io::Write;
use std::time::Instant;

use conga_ai::{
    BaselineAgent, EvalReport, RotationBatch, RotationReport, report_from_pairs,
    report_from_rotations, run_batch, run_rotation_batch,
};
use conga_core::Seat;
use conga_rules::StandardConga;

/// AI-seed derivations so a single `--seed` reproduces the whole run.
/// Each agent gets its own stream so match-seed changes do not shift
/// the agent's RNG and vice versa.
const SEED_A_SALT: u64 = 0xA1A1_A1A1_A1A1_A1A1;
const SEED_B_SALT: u64 = 0xB2B2_B2B2_B2B2_B2B2;

#[derive(Debug)]
pub enum EvalError {
    UnknownAgent(String),
    /// A seat count outside the engine's 2 to 4.
    BadSeats(u8),
    /// The agent reads the 2-player match equity table and has no
    /// meaning at a bigger table (D62). Refused here so the run fails
    /// before the first deal rather than panicking mid-match.
    TwoPlayerOnly {
        agent: String,
        seats: u8,
    },
    Io(std::io::Error),
}

impl std::fmt::Display for EvalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EvalError::UnknownAgent(name) => write!(f, "unknown agent: {name}"),
            EvalError::BadSeats(n) => write!(f, "players must be 2, 3 or 4, got {n}"),
            EvalError::TwoPlayerOnly { agent, seats } => write!(
                f,
                "{agent} is 2-player only: it reads the 2-player match equity table, \
                 which has no meaning at a {seats}-seat table (D62). \
                 Use greedy or rule-based above two seats."
            ),
            EvalError::Io(e) => write!(f, "io: {e}"),
        }
    }
}

impl std::error::Error for EvalError {}

impl From<std::io::Error> for EvalError {
    fn from(value: std::io::Error) -> Self {
        EvalError::Io(value)
    }
}

pub struct EvalOptions {
    pub agent_a: String,
    pub agent_b: String,
    pub games: u32,
    pub seed: u64,
    /// Belief-samples per decision for the `search` agent on either
    /// side. Ignored by the deterministic / random agents.
    pub samples: u32,
}

/// Run the eval and write a human-readable report to `out`. Returns
/// the computed `EvalReport` so tests can assert on numbers directly.
pub fn run<W: Write>(opts: EvalOptions, mut out: W) -> Result<EvalReport, EvalError> {
    validate_agent(&opts.agent_a)?;
    validate_agent(&opts.agent_b)?;

    let rules = StandardConga::default();
    let pairs = opts.games.div_ceil(2);
    let seed_a = opts.seed.wrapping_add(SEED_A_SALT);
    let seed_b = opts.seed.wrapping_add(SEED_B_SALT);
    let agent_a_name = opts.agent_a.clone();
    let agent_b_name = opts.agent_b.clone();
    let samples = opts.samples;

    let start = Instant::now();
    let results = run_batch(
        &rules,
        || {
            BaselineAgent::from_name_with_samples(&agent_a_name, seed_a, samples)
                .expect("validated above")
        },
        || {
            BaselineAgent::from_name_with_samples(&agent_b_name, seed_b, samples)
                .expect("validated above")
        },
        pairs,
        opts.seed,
        Seat::new(1),
    );
    let duration = start.elapsed();
    let report = report_from_pairs(&results, duration);
    write_report(&opts, &report, &mut out)?;
    Ok(report)
}

fn validate_agent(name: &str) -> Result<(), EvalError> {
    if BaselineAgent::names().contains(&name) {
        Ok(())
    } else {
        Err(EvalError::UnknownAgent(name.to_string()))
    }
}

fn validate_agent_at(name: &str, seats: u8) -> Result<(), EvalError> {
    validate_agent(name)?;
    if BaselineAgent::supports_seats(name, seats as usize) {
        Ok(())
    } else {
        Err(EvalError::TwoPlayerOnly {
            agent: name.to_string(),
            seats,
        })
    }
}

/// The N-seat protocol: `solo` sits among `seats - 1` copies of
/// `field`. See [`run_rotation`].
pub struct RotationOptions {
    pub solo: String,
    pub field: String,
    pub seats: u8,
    /// Matches to play, rounded up to a whole number of deals. Each
    /// deal is played `seats` times, once per solo seat.
    pub games: u32,
    pub seed: u64,
    pub samples: u32,
}

/// Run the rotation protocol and write a per-seat report to `out`.
/// Returns the `RotationReport` so tests can assert on numbers.
pub fn run_rotation<W: Write>(
    opts: RotationOptions,
    mut out: W,
) -> Result<RotationReport, EvalError> {
    if !(2..=4).contains(&opts.seats) {
        return Err(EvalError::BadSeats(opts.seats));
    }
    validate_agent_at(&opts.solo, opts.seats)?;
    validate_agent_at(&opts.field, opts.seats)?;

    let rules = StandardConga::default();
    let rotations = opts.games.div_ceil(opts.seats as u32).max(1);
    let seed_solo = opts.seed.wrapping_add(SEED_A_SALT);
    let seed_field = opts.seed.wrapping_add(SEED_B_SALT);
    let solo_name = opts.solo.clone();
    let field_name = opts.field.clone();
    let samples = opts.samples;

    let start = Instant::now();
    let results = run_rotation_batch(
        &rules,
        || {
            BaselineAgent::from_name_with_samples(&solo_name, seed_solo, samples)
                .expect("validated above")
        },
        || {
            BaselineAgent::from_name_with_samples(&field_name, seed_field, samples)
                .expect("validated above")
        },
        RotationBatch::new(opts.seats, rotations, opts.seed),
    );
    let duration = start.elapsed();
    let report = report_from_rotations(opts.seats, &results, duration);
    write_rotation_report(&opts, &report, &mut out)?;
    Ok(report)
}

fn write_rotation_report<W: Write>(
    opts: &RotationOptions,
    r: &RotationReport,
    out: &mut W,
) -> std::io::Result<()> {
    let (lo, hi) = r.solo_win_rate_ci();
    writeln!(
        out,
        "Eval: 1x {} vs {}x {} at {} seats",
        opts.solo,
        r.seats_count - 1,
        opts.field,
        r.seats_count,
    )?;
    writeln!(
        out,
        "Matches: {} ({} deals x {} seatings, seed 0x{:X})",
        r.matches,
        r.matches / r.seats_count.max(1) as u32,
        r.seats_count,
        opts.seed,
    )?;
    writeln!(
        out,
        "{} wins: {} ({:.2}%, 95% Wilson CI [{:.2}%, {:.2}%]) vs a {:.2}% fair share",
        opts.solo,
        r.solo_wins,
        r.solo_win_rate() * 100.0,
        lo * 100.0,
        hi * 100.0,
        r.fair_share() * 100.0,
    )?;
    writeln!(
        out,
        "{} field wins: {} ({:.2}%)",
        opts.field,
        r.field_wins,
        if r.matches > 0 {
            r.field_wins as f64 / r.matches as f64 * 100.0
        } else {
            0.0
        },
    )?;
    if r.draws > 0 {
        writeln!(out, "Draws (hit the hands cap): {}", r.draws)?;
    }
    writeln!(out, "Per seat:")?;
    for seat in 0..r.seats_count {
        let (slo, shi) = r.solo_win_rate_ci_on_seat(seat);
        writeln!(
            out,
            "  seat {}: {} / {} = {:.2}% (95% Wilson CI [{:.2}%, {:.2}%])",
            seat,
            r.solo_wins_by_seat.get(seat as usize).copied().unwrap_or(0),
            r.matches_by_seat.get(seat as usize).copied().unwrap_or(0),
            r.solo_win_rate_on_seat(seat) * 100.0,
            slo * 100.0,
            shi * 100.0,
        )?;
    }
    writeln!(out, "Hands per match: {:.2}", r.hands_per_match)?;
    writeln!(out, "Decisions/sec: {:.0}", r.decisions_per_second)?;
    writeln!(
        out,
        "Duration: {}.{:03}s",
        r.duration_ms / 1000,
        r.duration_ms % 1000
    )?;
    Ok(())
}

fn write_report<W: Write>(opts: &EvalOptions, r: &EvalReport, out: &mut W) -> std::io::Result<()> {
    let (lo, hi) = r.a_win_rate_ci();
    let pairs = r.games / 2;
    writeln!(out, "Eval: {} vs {}", opts.agent_a, opts.agent_b)?;
    writeln!(
        out,
        "Games: {} ({} paired deals, seed 0x{:X})",
        r.games, pairs, opts.seed
    )?;
    writeln!(
        out,
        "{} wins: {} ({:.2}%, 95% Wilson CI [{:.2}%, {:.2}%])",
        opts.agent_a,
        r.a_wins,
        r.a_win_rate() * 100.0,
        lo * 100.0,
        hi * 100.0,
    )?;
    writeln!(
        out,
        "{} wins: {} ({:.2}%)",
        opts.agent_b,
        r.b_wins,
        if r.games > 0 {
            r.b_wins as f64 / r.games as f64 * 100.0
        } else {
            0.0
        },
    )?;
    if r.draws > 0 {
        writeln!(out, "Draws: {}", r.draws)?;
    }
    writeln!(
        out,
        "Mean final score: {} {:.1}  |  {} {:.1}",
        opts.agent_a, r.mean_a_score, opts.agent_b, r.mean_b_score,
    )?;
    writeln!(out, "Hands per match: {:.2}", r.hands_per_match)?;
    writeln!(out, "Decisions/sec: {:.0}", r.decisions_per_second)?;
    writeln!(
        out,
        "Duration: {}.{:03}s",
        r.duration_ms / 1000,
        r.duration_ms % 1000
    )?;
    Ok(())
}
