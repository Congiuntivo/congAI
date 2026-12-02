//! m11 slice 5: the three committed replays must replay exactly.
//! Each `web/content/replays/*.jsonl` is parsed back into
//! `MatchLogRecord`s, regrouped into per-hand `GameLog`s and replayed
//! through the real engine; the recomputed `HandResult` must equal the
//! logged one and the accumulated scores must equal the logged
//! `MatchEnd`. If the rules ever change, this test is what forces the
//! catalogue to be regenerated.

use conga_core::{
    Action, Bonus, Card, GameLog, HandResult, HandTerminal, MatchStatus, RuleSet, Seat,
};
use conga_rules::StandardConga;
use conga_server::MatchLogRecord;

const LOGS: &[(&str, u8)] = &[
    ("clean-split-close.jsonl", 0),
    ("comeback.jsonl", 0),
    ("stalemate.jsonl", 0),
];

fn log_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/content/replays")
        .join(name)
}

fn parse(path: &std::path::Path) -> Vec<MatchLogRecord> {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("committed replay {} unreadable: {e}", path.display()));
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).expect("log record parses"))
        .collect()
}

/// One hand regrouped from the log records.
struct LoggedHand {
    dealer: Seat,
    starting_scores: Vec<i32>,
    shuffles: Vec<Vec<Card>>,
    actions: Vec<Action>,
    result: HandResult,
}

fn regroup(records: &[MatchLogRecord]) -> (conga_core::RuleSetId, Vec<LoggedHand>) {
    let mut ruleset_id = None;
    let mut hands: Vec<LoggedHand> = Vec::new();
    for rec in records {
        match rec {
            MatchLogRecord::MatchHeader { ruleset_id: id, .. } => {
                ruleset_id = Some(id.clone());
            }
            MatchLogRecord::HandHeader {
                dealer,
                starting_scores,
                ..
            } => hands.push(LoggedHand {
                dealer: *dealer,
                starting_scores: starting_scores.clone(),
                shuffles: Vec::new(),
                actions: Vec::new(),
                result: HandResult {
                    points: Vec::new(),
                    closer: None,
                    bonus: None,
                    terminal: HandTerminal::Closed,
                },
            }),
            MatchLogRecord::Shuffle { cards } => {
                hands
                    .last_mut()
                    .expect("shuffle before HandHeader")
                    .shuffles
                    .push(cards.clone());
            }
            MatchLogRecord::Action { action, .. } => {
                hands
                    .last_mut()
                    .expect("action before HandHeader")
                    .actions
                    .push(action.clone());
            }
            MatchLogRecord::HandResult { result } => {
                hands.last_mut().expect("result before HandHeader").result = result.clone();
            }
            MatchLogRecord::MatchEnd { .. } => {}
        }
    }
    (ruleset_id.expect("no MatchHeader"), hands)
}

#[test]
fn committed_replays_replay_to_their_logged_terminals() {
    for (name, expected_winner) in LOGS {
        let records = parse(&log_path(name));
        let (ruleset_id, hands) = regroup(&records);
        let rules = StandardConga::new();
        assert_eq!(
            ruleset_id,
            rules.id(),
            "replay {name} was logged under a different ruleset"
        );

        let mut scores = vec![0i32; 2];
        for hand in &hands {
            let log = GameLog {
                ruleset_id: ruleset_id.clone(),
                seats: 2,
                dealer: hand.dealer,
                starting_scores: hand.starting_scores.clone(),
                actions: hand.actions.clone(),
                shuffles: hand.shuffles.clone(),
            };
            let replayed = conga_core::replay(&rules, &log);
            let final_state = replayed.states.last().expect("empty replay");
            let recomputed = rules
                .hand_result(final_state)
                .expect("replayed hand has no terminal");
            assert_eq!(
                recomputed, hand.result,
                "replay {name}: hand {} terminal disagrees with the log",
                hand.starting_scores[0],
            );
            assert_eq!(
                hand.starting_scores, scores,
                "replay {name}: hand starting scores do not continue the match"
            );
            for (seat, pts) in recomputed.points.iter().enumerate() {
                scores[seat] += pts;
            }
        }

        let end = records
            .iter()
            .find_map(|r| match r {
                MatchLogRecord::MatchEnd {
                    status,
                    final_scores,
                } => Some((*status, final_scores.clone())),
                _ => None,
            })
            .expect("no MatchEnd");
        assert_eq!(end.1, scores, "replay {name}: final scores disagree");
        assert_eq!(
            end.0,
            MatchStatus::Winner(Seat::new(*expected_winner)),
            "replay {name}: winner disagrees"
        );
    }
}

#[test]
fn clean_split_replay_contains_the_validated_tactic() {
    let records = parse(&log_path("clean-split-close.jsonl"));
    let clean_closes = records
        .iter()
        .filter(|r| matches!(r, MatchLogRecord::HandResult { result } if result.bonus == Some(Bonus::MinusTen)))
        .count();
    assert!(
        clean_closes >= 3,
        "the curated clean-split replay lost its clean splits: {clean_closes}"
    );
}
