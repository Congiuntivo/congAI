use std::io::IsTerminal;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

use conga_ai::BaselineAgent;
use conga_cli::{
    bench_agent, bench_grid, build_equity, counterfactual_sweep, debug_hand, eval,
    mine_disagreements, play, replay, self_play_batch, validate_tactic,
};

#[derive(Parser)]
#[command(name = "conga-cli", about = "Conga engine command-line tools")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Play one hand of Conga in the terminal, with every seat's hand
    /// visible. Useful for checking the rules by hand before the TUI
    /// exists.
    DebugHand {
        /// RNG seed. Same seed reproduces the same shuffle.
        #[arg(long)]
        seed: u64,
        /// Number of seats (2..=4).
        #[arg(long, default_value_t = 2)]
        players: u8,
    },
    /// Play a full match in the TUI against a baseline agent. Writes a
    /// JSON-lines log that `replay` can read back.
    Play {
        /// RNG seed for the match's shuffles and the AI's choices.
        #[arg(long)]
        seed: u64,
        /// Number of players. m2 only supports 2.
        #[arg(long, default_value_t = 2)]
        players: u8,
        /// Where to write the JSON-lines match log.
        #[arg(long)]
        log: PathBuf,
        /// Suit glyphs: `french` (default) uses ♣♦♥♠, `spanish` uses ✦●♡✚.
        #[arg(long, default_value = "french", value_parser = ["french", "spanish", "f", "s"])]
        suits: String,
        /// Opponent agent: `random`, `greedy`, `rule-based`, `search`, `score-aware`, `clean-split-close` or `policy`.
        #[arg(long, default_value = "random", value_parser = clap::builder::PossibleValuesParser::new(BaselineAgent::names()))]
        ai: String,
        /// Belief-samples per decision for the `search` agent. Ignored
        /// by the other agents.
        #[arg(long, default_value_t = 50)]
        samples: u32,
    },
    /// Read a JSON-lines match log and print each hand's state
    /// sequence plus the final match status.
    Replay {
        /// Path to a JSON-lines match log written by `play`.
        log_file: PathBuf,
    },
    /// Build the 2-player match equity table by greedy-vs-greedy
    /// Monte Carlo (D40). Use `--smoke` to time 1000 matches at a
    /// mid-range cell and get an ETA for the full run before
    /// committing the artefact.
    BuildEquity {
        /// Matches simulated per cell in full mode.
        #[arg(long, default_value_t = 100)]
        games_per_cell: u32,
        /// Where the resulting equity JSON lands. Ignored under
        /// `--smoke`.
        #[arg(long)]
        out: PathBuf,
        /// Base RNG seed for the simulations.
        #[arg(long)]
        seed: u64,
        /// Measure matches/sec at one cell and print an ETA for the
        /// full build; do not write any file.
        #[arg(long, default_value_t = false)]
        smoke: bool,
    },
    /// Probe each position in a disagreements CSV for counterfactual
    /// sensitivity (score ±5/±10 on both sides, close-card swaps).
    /// Writes the aggregated sweep as JSON (D46).
    CounterfactualSweep {
        /// Disagreements CSV produced by `mine-disagreements`.
        #[arg(long)]
        from: PathBuf,
        /// Number of positions to probe (reads the top-N rows of the
        /// CSV).
        #[arg(long, default_value_t = 10)]
        n: u32,
        /// Belief-samples per equity lookup. Matches the score-aware
        /// agent's default (20).
        #[arg(long, default_value_t = 20)]
        samples: u32,
        /// Where to write the sweep JSON.
        #[arg(long)]
        out: PathBuf,
    },
    /// Mine positions where `score-aware` and `rule-based` disagree
    /// (D46). Writes a CSV to `--out`.
    MineDisagreements {
        /// Number of seeds to mine. Seeds run `0..seeds`.
        #[arg(long, default_value_t = 50)]
        seeds: u32,
        /// Cap on rows collected per seed; the match breaks early once
        /// hit.
        #[arg(long, default_value_t = 5)]
        max_per_seed: u32,
        /// Where to write the CSV.
        #[arg(long)]
        out: PathBuf,
    },
    /// Validate a candidate tactic through the m6 loop (D47, D49).
    /// Runs paired matches vs the unchanged baseline and vs the
    /// strong baseline, prints both reports and the pass decision.
    ValidateTactic {
        /// Candidate name. Current support: `clean-split-close`.
        #[arg(long, value_parser = ["clean-split-close"])]
        candidate: String,
        /// Paired deals per gate (so `2*pairs` total matches per
        /// gate). Default matches the m5 regression precision.
        #[arg(long, default_value_t = 500)]
        pairs: u32,
        /// Base seed for both gates' paired matches. Belief sampling
        /// inside the candidate derives from the same seed per match.
        #[arg(long, default_value_t = 0)]
        seed: u64,
        /// Belief samples per Close decision (candidate + strong).
        #[arg(long, default_value_t = 20)]
        samples: u32,
    },
    /// Generate a labelled self-play dataset for the m7 value-model
    /// trainer (D54). Plays `matches_each` paired-deal matches of
    /// `score-aware` vs `score-aware` plus `clean-split-close` vs
    /// `clean-split-close`, labels every Draw/Discard decision with
    /// the hand-end equity lookup, writes the binary dataset file.
    SelfPlayBatch {
        /// Paired-deal matches per agent style. Total matches run =
        /// `2 * matches_each * len(SELF_PLAY_AGENTS)`; see
        /// `conga_ai::dataset::SELF_PLAY_AGENTS`.
        #[arg(long, default_value_t = 20)]
        matches_each: u32,
        /// Base RNG seed. Per-match seeds are derived deterministically.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Where to write the binary dataset file.
        #[arg(long)]
        out: PathBuf,
    },
    /// m9 slice A.3: run two plug-surface agents against each other.
    /// Each `--a` / `--opponent` is either a `BaselineAgent::names()`
    /// shortcut (e.g. `ismcts-cs`) or a path to a `ComposedConfig` TOML.
    BenchAgent {
        /// Agent spec: shortcut name or path to a .toml config.
        /// `--config` is the m9-plan spelling; `--a` matches `eval`.
        #[arg(long = "a", visible_alias = "config")]
        agent: String,
        /// Opponent spec: shortcut name or path to a .toml config.
        #[arg(long = "opponent")]
        opponent: String,
        /// Number of paired deals (2 seats) or rotations (3-4 seats).
        #[arg(long, default_value_t = 100)]
        deals: u32,
        /// Seats at the table.
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(2..=4))]
        seats: u8,
        /// Base RNG seed. The agents' RNGs are derived from this.
        #[arg(long)]
        seed: u64,
        /// Belief-samples per decision for named `search`-family
        /// shortcuts. Ignored by configs that set their own budget.
        #[arg(long, default_value_t = 50)]
        samples: u32,
    },
    /// m9 slice A.3: run every `*.toml` in `--dir` against a shared
    /// opponent, write results as a Markdown table.
    BenchGrid {
        /// Directory of `*.toml` configs to run.
        #[arg(long)]
        dir: PathBuf,
        /// Shared opponent (shortcut name or path to a .toml config).
        #[arg(long = "opponent")]
        opponent: String,
        /// Number of paired deals (2 seats) or rotations (3-4 seats)
        /// per config.
        #[arg(long, default_value_t = 100)]
        deals: u32,
        /// Seats at the table.
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(2..=4))]
        seats: u8,
        /// Base RNG seed. The agents' RNGs are derived from this.
        #[arg(long)]
        seed: u64,
        /// Belief-samples per decision for named `search`-family
        /// shortcuts. Ignored by configs that set their own budget.
        #[arg(long, default_value_t = 50)]
        samples: u32,
    },
    /// Head-to-head evaluation of two baseline agents.
    Eval {
        /// First agent: `random`, `greedy`, `rule-based`, `search`, `score-aware`, `clean-split-close` or `policy`.
        #[arg(long = "a", value_parser = clap::builder::PossibleValuesParser::new(BaselineAgent::names()))]
        agent_a: String,
        /// Second agent.
        #[arg(long = "b", value_parser = clap::builder::PossibleValuesParser::new(BaselineAgent::names()))]
        agent_b: String,
        /// Number of matches to play (rounded up to the nearest even
        /// number so every chance stream is run with seats swapped).
        #[arg(long, default_value_t = 1000)]
        games: u32,
        /// Base RNG seed. The agents' RNGs are derived from this.
        #[arg(long)]
        seed: u64,
        /// Belief-samples per decision for the `search` agent. Ignored
        /// by the other agents.
        #[arg(long, default_value_t = 50)]
        samples: u32,
        /// Seats at the table. At 2 this is a head-to-head over paired
        /// deals; at 3 or 4 it is the rotation protocol, with one copy
        /// of `--a` among a field of `--b` moved through every seat
        /// (D63). `score-aware` and `clean-split-close` are refused
        /// above 2 seats (D62).
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(2..=4))]
        players: u8,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Command::DebugHand { seed, players } => {
            let use_color = std::io::stdout().is_terminal();
            let stdin = std::io::stdin().lock();
            let stdout = std::io::stdout().lock();
            let opts = debug_hand::Options {
                seed,
                players,
                use_color,
            };
            if let Err(e) = debug_hand::run(opts, stdin, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::Play {
            seed,
            players,
            log,
            suits,
            ai,
            samples,
        } => {
            let theme = conga_tui::SuitTheme::parse(&suits).unwrap_or_default();
            let opts = play::PlayOptions {
                seed,
                players,
                log_path: log,
                theme,
                ai,
                samples,
            };
            match play::run(opts) {
                Ok((status, scores)) => {
                    // Printed after the TUI has torn down its raw mode.
                    println!("match end: {status:?}  scores: {scores:?}");
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Command::Replay { log_file } => {
            let opts = replay::ReplayOptions { log_path: log_file };
            let stdout = std::io::stdout().lock();
            match replay::run(opts, stdout) {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Command::BuildEquity {
            games_per_cell,
            out,
            seed,
            smoke,
        } => {
            let opts = build_equity::BuildEquityOptions {
                games_per_cell,
                out,
                seed,
                smoke,
            };
            let stdout = std::io::stdout().lock();
            if let Err(e) = build_equity::run(opts, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::CounterfactualSweep {
            from,
            n,
            samples,
            out,
        } => {
            let opts = counterfactual_sweep::SweepOptions {
                from,
                n,
                samples,
                out,
            };
            let stdout = std::io::stdout().lock();
            if let Err(e) = counterfactual_sweep::run(opts, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::MineDisagreements {
            seeds,
            max_per_seed,
            out,
        } => {
            let opts = mine_disagreements::MineOptions {
                seeds,
                max_per_seed,
                out,
            };
            let stdout = std::io::stdout().lock();
            if let Err(e) = mine_disagreements::run(opts, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::ValidateTactic {
            candidate,
            pairs,
            seed,
            samples,
        } => {
            let opts = validate_tactic::ValidateOptions {
                candidate,
                pairs,
                seed,
                samples,
            };
            let stdout = std::io::stdout().lock();
            if let Err(e) = validate_tactic::run(opts, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::SelfPlayBatch {
            matches_each,
            seed,
            out,
        } => {
            let opts = self_play_batch::SelfPlayBatchOptions {
                matches_each,
                seed,
                out,
            };
            let stdout = std::io::stdout().lock();
            if let Err(e) = self_play_batch::run(opts, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::Eval {
            agent_a,
            agent_b,
            games,
            seed,
            samples,
            players,
        } => {
            let stdout = std::io::stdout().lock();
            let result = if players == 2 {
                eval::run(
                    eval::EvalOptions {
                        agent_a,
                        agent_b,
                        games,
                        seed,
                        samples,
                    },
                    stdout,
                )
                .map(|_| ())
            } else {
                eval::run_rotation(
                    eval::RotationOptions {
                        solo: agent_a,
                        field: agent_b,
                        seats: players,
                        games,
                        seed,
                        samples,
                    },
                    stdout,
                )
                .map(|_| ())
            };
            if let Err(e) = result {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::BenchAgent {
            agent,
            opponent,
            deals,
            seats,
            seed,
            samples,
        } => {
            let stdout = std::io::stdout().lock();
            let opts = bench_agent::BenchOptions {
                agent_spec: agent,
                opponent_spec: opponent,
                deals,
                seats,
                seed,
                samples,
            };
            if let Err(e) = bench_agent::run(opts, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Command::BenchGrid {
            dir,
            opponent,
            deals,
            seats,
            seed,
            samples,
        } => {
            let stdout = std::io::stdout().lock();
            let opts = bench_grid::GridOptions {
                dir,
                opponent_spec: opponent,
                deals,
                seats,
                seed,
                samples,
            };
            if let Err(e) = bench_grid::run(opts, stdout) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
    }
}
