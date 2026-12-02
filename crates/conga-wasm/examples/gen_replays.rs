//! Replay-catalogue generator for the web hub (D81). Native only —
//! dev-deps never build for the wasm32 target.
//!
//! Runs agent-vs-agent matches through the real `conga-server` log
//! pipeline and writes the JSON-lines log, so the site's committed
//! replays are byte-identical in format to live server logs. Two
//! modes:
//!
//! ```text
//! cargo run -p conga-wasm --example gen_replays -- \
//!     match <agent0> <agent1> <seed> <out.jsonl>
//! cargo run -p conga-wasm --example gen_replays -- \
//!     scan <agent0> <agent1> <pattern> <from-seed> <count>
//! ```
//!
//! `scan` plays `<count>` matches from `<from-seed>` and prints the
//! seeds whose log matches a curation pattern, so the committed
//! catalogue is picked by content rather than by lucky seeds:
//!
//! - `clean-split` — seat 0 closes a hand with the -10 bonus and wins
//!   the match (the tactic the m6 milestone validated).
//! - `conga` — some seat closes a hand with the -50 bonus: a full
//!   conga laid down at once.
//! - `stalemate` — the match contains a stalemate hand (the C4
//!   reshuffle cap binding).
//! - `comeback` — the eventual winner trailed by 15+ points at a hand
//!   boundary and still took the match.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use conga_ai::{BaselineAgent, run_player};
use conga_core::{Bonus, HandTerminal, MatchStatus, Seat};
use conga_rules::StandardConga;
use conga_server::{GameServer, JsonLinesWriter, MatchLogRecord, in_memory_pair};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 5 && args[0] == "match" {
        let seed: u64 = args[3].parse().expect("seed must be a u64");
        run_to_file(&args[1], &args[2], seed, PathBuf::from(&args[4]));
        return;
    }
    if args.len() == 6 && args[0] == "scan" {
        let from: u64 = args[4].parse().expect("from-seed must be a u64");
        let count: u64 = args[5].parse().expect("count must be a u64");
        scan(&args[1], &args[2], &args[3], from, count);
        return;
    }
    eprintln!("usage:");
    eprintln!("  gen_replays match <agent0> <agent1> <seed> <out.jsonl>");
    eprintln!("  gen_replays scan <agent0> <agent1> <pattern> <from-seed> <count>");
    eprintln!("patterns: clean-split | conga | stalemate | comeback");
    std::process::exit(2);
}

fn run_to_file(agent0: &str, agent1: &str, seed: u64, out: PathBuf) {
    let file = File::create(&out).expect("create output file");
    let log = JsonLinesWriter::new(BufWriter::new(file));
    let (status, scores) = play_logged(agent0, agent1, seed, log);
    println!(
        "wrote {} — winner {:?}, final scores {:?}",
        out.display(),
        status,
        scores
    );
}

fn scan(agent0: &str, agent1: &str, pattern: &str, from: u64, count: u64) {
    // Compile the pattern once so a typo dies before any compute.
    assert!(
        matches!(pattern, "clean-split" | "conga" | "stalemate" | "comeback"),
        "unknown pattern: {pattern}"
    );
    let mut hits = 0;
    for seed in from..from + count {
        let bytes = play_to_bytes(agent0, agent1, seed);
        let records = parse_records(&bytes);
        if log_matches(&records, pattern) {
            let winner = records.iter().find_map(|r| match r {
                MatchLogRecord::MatchEnd { status, .. } => Some(*status),
                _ => None,
            });
            let scores = records.iter().find_map(|r| match r {
                MatchLogRecord::MatchEnd { final_scores, .. } => Some(final_scores.clone()),
                _ => None,
            });
            println!(
                "seed {seed}: pattern {pattern} — winner {winner:?}, final scores {:?}",
                scores.unwrap_or_default()
            );
            hits += 1;
        }
    }
    println!("scan done: {hits} hit(s) in {count} seeds from {from}");
}

/// One match through the real server + log pipeline. Agent RNGs are
/// derived from the match seed the same way `conga-cli`'s headless
/// match does, so a seed fully determines the log. Takes owned agent
/// names: they move into 'static tokio tasks.
fn play_logged<L>(agent0: &str, agent1: &str, seed: u64, log: L) -> (MatchStatus, Vec<i32>)
where
    L: conga_server::MatchLogWriter + 'static,
{
    let agent0 = agent0.to_string();
    let agent1 = agent1.to_string();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    rt.block_on(async move {
        let (s0, c0) = in_memory_pair();
        let (s1, c1) = in_memory_pair();

        let mut server = GameServer::new(
            StandardConga::new(),
            2,
            Seat::new(0),
            vec![s0, s1],
            seed,
            log,
        );

        let server_task = tokio::spawn(async move {
            server.run().await?;
            let status = server.match_state().status;
            let scores = server.match_state().scores.clone();
            Ok::<_, conga_server::ServerError>((status, scores))
        });

        let a_task = tokio::spawn(async move {
            let p = BaselineAgent::from_name(&agent0, seed ^ 0xA1A1_A1A1_A1A1_A1A1)
                .unwrap_or_else(|| panic!("unknown agent: {agent0}"));
            run_player(p, c0).await
        });
        let b_task = tokio::spawn(async move {
            let p = BaselineAgent::from_name(&agent1, seed ^ 0xB2B2_B2B2_B2B2_B2B2)
                .unwrap_or_else(|| panic!("unknown agent: {agent1}"));
            run_player(p, c1).await
        });

        let (status, scores) = server_task
            .await
            .expect("server task join")
            .expect("server run");
        a_task
            .await
            .expect("seat-0 task join")
            .expect("seat 0 played");
        b_task
            .await
            .expect("seat-1 task join")
            .expect("seat 1 played");
        (status, scores)
    })
}

fn play_to_bytes(agent0: &str, agent1: &str, seed: u64) -> Vec<u8> {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let _ = play_logged(agent0, agent1, seed, VecWriter(buf.clone()));
    let guard = buf.lock().expect("log buffer poisoned");
    guard.clone()
}

/// A `Write` into shared bytes, so the log survives the server
/// consuming the writer.
#[derive(Clone)]
struct VecWriter(Arc<Mutex<Vec<u8>>>);

impl Write for VecWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .expect("log buffer poisoned")
            .extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl conga_server::MatchLogWriter for VecWriter {
    fn write_record(&mut self, rec: &MatchLogRecord) -> std::io::Result<()> {
        let mut guard = self.0.lock().expect("log buffer poisoned");
        serde_json::to_writer(&mut *guard, rec)?;
        guard.push(b'\n');
        Ok(())
    }
}

fn parse_records(bytes: &[u8]) -> Vec<MatchLogRecord> {
    bytes
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).expect("log record parses"))
        .collect()
}

fn log_matches(records: &[MatchLogRecord], pattern: &str) -> bool {
    let winner = records.iter().find_map(|r| match r {
        MatchLogRecord::MatchEnd { status, .. } => Some(*status),
        _ => None,
    });

    match pattern {
        "clean-split" => {
            let clean_close = records.iter().any(|r| match r {
                MatchLogRecord::HandResult { result } => {
                    result.closer == Some(Seat::new(0)) && result.bonus == Some(Bonus::MinusTen)
                }
                _ => false,
            });
            clean_close && matches!(winner, Some(MatchStatus::Winner(s)) if s.index() == 0)
        }
        "conga" => records.iter().any(|r| match r {
            MatchLogRecord::HandResult { result } => result.bonus == Some(Bonus::MinusFifty),
            _ => false,
        }),
        "stalemate" => records.iter().any(|r| match r {
            MatchLogRecord::HandResult { result } => result.terminal == HandTerminal::Stalemate,
            _ => false,
        }),
        "comeback" => {
            let Some(MatchStatus::Winner(win)) = winner else {
                return false;
            };
            let lose = (win.index() + 1) % 2;
            let mut scores = [0i32; 2];
            for r in records {
                if let MatchLogRecord::HandResult { result } = r {
                    for (seat, pts) in result.points.iter().enumerate() {
                        scores[seat] += pts;
                    }
                    if scores[win.index() as usize] - scores[lose as usize] <= -15 {
                        return true;
                    }
                }
            }
            false
        }
        _ => unreachable!("pattern validated before compute"),
    }
}
