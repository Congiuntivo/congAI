# m8 slice 1: 3 and 4 player audit

Status: **measured** (2026-11-29). No plan change needed — the thin stock degrades hand quality at 4 seats but every match still terminates.

## Why this ran first

The deal is `7N + 1` cards (C3 gives the starter one extra), so the stock shrinks as seats are added while the reshuffle cap stays at 3 per hand (C4). The worry was that 4-player hands would mostly stalemate: every seat scores 0, nobody is ever eliminated, and `while !match_state.is_finished()` becomes an infinite loop. That would have re-cut slices 2 to 5, so it was measured before anything was designed around it.

## Setup

- Hands driven directly through `new_hand` → `legal_actions` → `act` → `apply`, no `MatchState` and no eval harness, so the measurement depends on nothing built later in the milestone.
- All seats play `GreedyPlayer`. Greedy is the right probe here: it is deterministic, it is the weakest agent that still tries to meld, and D40 already uses greedy-vs-greedy as the reference population for the equity table.
- Hand-level: 3000 seeded hands per seat count from a fresh 0-0 score line, dealer rotating with the seed.
- Match-level: 200 seeded matches per seat count, capped at 500 hands. First measured on the pre-C5 behaviour where an eliminated seat kept playing, then re-measured on the shipped C5 behaviour once slice 3 landed it (see the table note).
- Release build, single-threaded per seat count.

Reproduce:

```
cargo test --release -p conga-ai --test multiplayer_audit -- --ignored --nocapture --test-threads=1
```

## Hand-level results

| Seats | Stock after deal | Stalemate rate | Mean actions | Mean reshuffles |
| --- | --- | --- | --- | --- |
| 2 | 25 | 0.3% | 30.7 | 0.02 |
| 3 | 18 | 3.0% | 45.4 | 0.29 |
| 4 | 11 | 26.4% | 61.4 | 1.30 |

## Match-level results

| Seats | Matches reaching a winner | Mean hands | Mean actions | Hands/sec |
| --- | --- | --- | --- | --- |
| 2 | 100.0% | 14.0 | 432.4 | 169 |
| 3 | 100.0% | 13.1 | 575.9 | 110 |
| 4 | 100.0% | 14.4 | 787.7 | 88 |

These are the shipped C5 numbers. The first run of this table, before slice 3 existed, dealt every hand to every seat and read 12.6 hands / 599.8 actions at 3 seats and 14.3 / 880.2 at 4; the 2-seat row is identical either way, because a 2-player match ends on the first elimination. Removing eliminated seats costs a few more hands and saves the actions those seats were spending after they were out, which is the endgame C5 was written to fix. The conclusion the slice was run to reach does not move: every match terminates at every seat count.

## Findings

1. **Termination is safe.** Every match at every seat count reached a winner, none came near the 500-hand cap, and mean match length barely moves with seat count (13.1 to 14.4 hands). The milestone plan stands as written. The cap in D63 stays in the harness as a guard rather than a load-bearing mechanism.

2. **The thin stock is real and it scales sharply.** Stalemates go 0.3% → 3.0% → 26.4% as seats go 2 → 3 → 4, and mean reshuffles go 0.02 → 0.29 → 1.30. At 4 seats the cap of 3 reshuffles is frequently binding: **roughly a quarter of 4-player hands end with nobody closing and every seat scoring zero.** This is a property of the variant at 4 players under greedy play, not a bug — 29 of the 40 cards sit in hands, so there is little stock left to improve a hand from.

3. **The stalemate rate does not stall matches** because the surviving three quarters of hands still move scores, and the per-hand points at 4 seats are larger (more opponents each counting residuals against the closer's bonus). Net effect: 4-player matches take about as many hands as 2-player ones, with roughly twice the actions per match.

4. **Cost for slice 5 sizing.** At 4 seats, greedy-vs-greedy runs ~88 hands/sec, i.e. ~6.1 matches/sec single-threaded in release. A regression of 200 deals × 4 rotations × 2 directions = 1600 matches would land near 260 s, at the top of the m5 (268 s) and m6 (126 s) precedent. Slice 5 should start at 150 deals for N=4 and confirm against a measured run; stronger agents than greedy will be slower. (It did, and shipped at 150.)

5. **Open question for Simone, not blocking.** A quarter of 4-player hands being dead ends is a game-quality observation worth a decision later: whether C4's reshuffle cap should scale with the seat count (say `3 + N - 2`) so 4-player hands get comparable room to develop. It changes the variant, so it is not something m8 should decide unilaterally, and nothing in m8 depends on it. Logged under Next in `docs/progress.md`.

## Inventory of 2-seat assumptions above the engine

The engine layer is genuinely seat-count generic — `Seat::next`, `new_hand`, the showdown loop, `hand_result`, `match_status`, `sample_state` and `MatchState::finish_hand` all take the count from their inputs, and 3-seat and 4-seat tests already pass. Everything 2-seat-bound sits above it:

| Site | What assumes 2 seats | Slice |
| --- | --- | --- |
| `conga-ai/src/eval.rs:150` | `unreachable!("run_match only supports 2 seats")` in the agent dispatch | 2 |
| `conga-ai/src/eval.rs:44-77` | `PairedResult` hardcodes the seat-0/seat-1 swap | 2 |
| `conga-ai/src/eval.rs:338-432` | `EvalReport` is two-agent shaped (`a_wins`/`b_wins`, `final_scores[0]`/`[1]`) | 2 |
| `conga-server/src/match_state.rs` | No active-seat tracking, so eliminated seats keep being dealt in (C5) | 3 |
| `conga-ai/src/rule_based.rs:40`, `candidates/clean_split_close.rs:54`, `search.rs:177` | `ensure_belief` freezes the seat count from the first observation; `belief.rs:186` then asserts it matches, so the first hand after an elimination panics | 4 |
| `conga-ai/src/rule_based.rs:125` | Risk heuristic only considers `(own + 1) % seats`, i.e. one opponent | 4 |
| `conga-ai/src/score_aware.rs:74` | `opp_seat` picks a single opponent and looks it up in the 2-player equity table (D62: gated above 2 seats) | 4 |
| `conga-ai/src/search.rs:193-208` | `score_terminal` already branches on `seats_count == 2` and falls back to an `opp_weight` sum above it | n/a, already handled |
| `conga-ai/src/dataset.rs:217,259`, `conga-cli/src/build_equity.rs:87`, `counterfactual.rs:244`, `disagreement.rs:87` | Construct `MatchState::new(2, ...)` | n/a, 2-player tools by design |
