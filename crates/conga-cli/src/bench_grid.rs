//! `conga-cli bench-grid` (m9 slice A.3).
//!
//! Fans [`crate::bench_agent::run`] out over every `.toml` in a
//! directory, running each as `--a` against a shared `--opponent`, and
//! prints the results as a Markdown table (one row per config).
//!
//! Direct consumer of Phase A.4's ablation grid: drop a set of
//! `pimc-cs.toml`, `ismcts-cs.toml`, `ismcts-gr.toml` files into a
//! directory and let `bench-grid` produce the table.

use std::fs;
use std::io::{Sink, Write, sink};
use std::path::{Path, PathBuf};

use crate::bench_agent::{BenchError, BenchOptions, BenchReport};

#[derive(Debug)]
pub enum GridError {
    Bench(BenchError),
    Io(std::io::Error),
    EmptyDir(PathBuf),
}

impl std::fmt::Display for GridError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GridError::Bench(e) => write!(f, "{e}"),
            GridError::Io(e) => write!(f, "io: {e}"),
            GridError::EmptyDir(p) => {
                write!(f, "no *.toml configs found in {}", p.display())
            }
        }
    }
}

impl std::error::Error for GridError {}

impl From<BenchError> for GridError {
    fn from(e: BenchError) -> Self {
        GridError::Bench(e)
    }
}

impl From<std::io::Error> for GridError {
    fn from(e: std::io::Error) -> Self {
        GridError::Io(e)
    }
}

pub struct GridOptions {
    pub dir: PathBuf,
    pub opponent_spec: String,
    pub deals: u32,
    pub seats: u8,
    pub seed: u64,
    pub samples: u32,
}

pub fn run<W: Write>(opts: GridOptions, mut out: W) -> Result<Vec<BenchReport>, GridError> {
    let configs = list_tomls(&opts.dir)?;
    if configs.is_empty() {
        return Err(GridError::EmptyDir(opts.dir.clone()));
    }

    let mut reports = Vec::with_capacity(configs.len());
    for (i, path) in configs.iter().enumerate() {
        let agent_spec = path
            .to_str()
            .expect("config path is valid utf-8")
            .to_string();
        let bench = BenchOptions {
            agent_spec,
            opponent_spec: opts.opponent_spec.clone(),
            deals: opts.deals,
            seats: opts.seats,
            seed: opts.seed,
            samples: opts.samples,
        };
        // Swallow the per-row line that bench-agent writes to its
        // writer; the grid prints a single table to `out` at the end.
        // Row progress goes to stderr instead, so a long grid leaves
        // partial results visible (and a killed run still shows every
        // cell that finished) without polluting the stdout table for
        // piping into a file.
        let mut null: Sink = sink();
        let report = crate::bench_agent::run(bench, &mut null)?;
        eprintln!(
            "[{}/{}] {} vs {}: {}/{} = {:.1}%, duration {:.1}s",
            i + 1,
            configs.len(),
            report.label_a,
            report.label_b,
            report.a_wins,
            report.games,
            report.a_win_rate * 100.0,
            report.duration_ms as f64 / 1000.0,
        );
        reports.push(report);
    }

    write_markdown_table(&reports, &mut out)?;
    Ok(reports)
}

fn list_tomls(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext == "toml")
        })
        .collect();
    paths.sort();
    Ok(paths)
}

/// Write the results as a Markdown table, one row per report, the
/// agent shown as its config's file stem. Public so tests can pin the
/// table shape without playing matches: any config-driven match is a
/// search benchmark and costs minutes in a debug profile, since every
/// rollout ply pays `legal_actions`' meld solve.
pub fn write_markdown_table<W: Write>(reports: &[BenchReport], out: &mut W) -> std::io::Result<()> {
    writeln!(
        out,
        "| Agent | Opp | Seats | Wins/Games | Win % | 95% CI | Score A | Score B | dec/s | Duration |"
    )?;
    writeln!(
        out,
        "| --- | --- | ---: | ---: | ---: | --- | ---: | ---: | ---: | ---: |"
    )?;
    for r in reports {
        writeln!(
            out,
            "| {a} | {b} | {seats} | {wins}/{games} | {rate:.1}% | [{lo:.1}%, {hi:.1}%] | {ma:.1} | {mb:.1} | {dps:.0} | {sec}.{ms:03}s |",
            a = Path::new(&r.label_a)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&r.label_a),
            b = r.label_b,
            seats = r.seats,
            wins = r.a_wins,
            games = r.games,
            rate = r.a_win_rate * 100.0,
            lo = r.a_lo * 100.0,
            hi = r.a_hi * 100.0,
            ma = r.mean_a_score,
            mb = r.mean_b_score,
            dps = r.decisions_per_second,
            sec = r.duration_ms / 1000,
            ms = r.duration_ms % 1000,
        )?;
    }
    Ok(())
}
