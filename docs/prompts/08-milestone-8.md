# Milestone 8 kickoff

Start a new Claude Code session in plan mode. Paste the text below the line as the first message.

---

We are starting milestone 8 from `docs/design.md`. **Before anything else, a scope question** that the m7 wrap left ambiguous:

- The design-doc milestones table (`docs/design.md:531`) has m8 as *"3 and 4 players, exploitability estimate"*.
- D58 (m7's acceptance) deferred the m7 exit test to "m8, which should address the search structure (ISMCTS or AlphaZero-style MCTS over information sets)". That sentence was written assuming the next slot in the sequence; it did not consult the design-doc table.
- The m10 plan committed on `main` (`78c5e36 docs: m10 plan — web hub + proposal 2 design`) explicitly says "milestone number appended as m10 after the engine ladder, per Simone's call to preserve existing m8/m9 (3-4 player, network)" — i.e. m8 and m9 keep their design-doc meaning, and the search architecture lives somewhere else.

So m8 is almost certainly **design-doc m8: 3 and 4 player support + exploitability estimate**, and the m7 gate-1 fix is a separate milestone to slot in later (m7.5 / m11 — Simone's call). Confirm that framing is correct before I build the plan; if not, I'll pivot.

What the m7 wrap delivered to `main` that m8 can either lean on or has to work around:
- Core engine, `RuleSet` trait, `StandardConga`, game server, protocol, TUI, headless eval harness with Wilson CI.
- Eight baseline agents dispatched via `BaselineAgent`: `random`, `greedy`, `rule-based`, `search` (plain PIMC + greedy leaf, D37 scaffolding), `search-cs` (PIMC + CleanSplit rollout policy, m7 slice 5d, 35% vs rule-based at K=50/20 games), `score-aware` (m5, D45), `clean-split-close` (m6, D50 — 55–57% vs rule-based), `policy` (m7 slice 5c — policy clone of ladder-top agents, 92.25% val accuracy, gate 1 miss).
- `BeliefTracker` (D32), 2-player match equity table (D44, `crates/conga-ai/assets/equity_2p.json`, N=50 per cell at 161×161).
- m7 primitives: `conga-ai::encoding` (261-float seat-relative, 2-to-4-player compatible shape, D53), `conga-ai::value_model` with `Vec<f32>` forward supporting both scalar value heads and 124-way policy heads (D52), `conga-ai::action_encoding` (D58-vintage 124-class action vocabulary), `conga-ai::dataset` binary pipeline + `conga-cli self-play-batch` CLI (D54), `conga-ai::policy::PolicyPlayer` with `Phase::Showdown` greedy fallback, `search::RolloutPolicy::CleanSplit`, `training/` uv-managed Python 3.13 pipeline with torch 2.15.0 CPU pinned via `[tool.uv.sources]`.
- Committed policy weights: `crates/conga-ai/assets/value_model_v1.json` (261 → 128 → 128 → 124 classifier; val accuracy 0.9225 on 338k samples from paired score-aware + clean-split-close self-play).
- Rule clarifications C1–C4 encoded. Decisions D1–D58 logged.

What m7 did NOT deliver, so m8 must live without:
- No `search+value` agent that beats rule-based. PIMC strategy fusion caps `search-cs` at 35% vs rule-based at K=50 (slice-5d measurement), 20 pp below direct `clean-split-close`'s 55%. The m7 exit test ("equal strength at lower cost, or higher strength at equal cost") is unmet. Design-doc m7 row stays open.
- No ISMCTS / AlphaZero MCTS. That's the architecture the m7 writeup (`docs/experiments/m7/slice5_result.md`) says the gate 1 fix needs.

Important m7 outcomes that shape m8 (design-doc m8 framing — 3 and 4 player support + exploitability estimate):
- **The encoding is already 2-to-4 player shaped** (D53). Absent seats are zero-masked via the seat-present slots. The committed policy weights are trained on 2-player data only, so 3-4 player inference is cheap-but-untrained. The engine and `RuleSet` trait already support 2-to-4 seats; `MatchState` likewise. What's NOT in place for 3-4 players: a 3-4 player equity table (design doc gap #10 at `docs/design.md:510` recommends a fitted function because a 3-D lookup is too large), 3-4 player training data generation, 3-4 player eval harness (paired seats don't generalise obviously).
- **D44's 2-player equity table was computed greedy-vs-greedy.** Design-doc gap flags a fitted function for 3-4 player match equity. Shape of that function is a decision m8 needs.
- **The m7 policy clone is deterministic and fast (~5–12 k decisions/sec).** It is a candidate baseline for the exploitability estimate — "train a fresh agent against the frozen one, its win rate is a lower bound on the weakness" (`docs/design.md:398`). The exploitability frozen-vs-trainee loop is architecturally the same thing the gate-1 architecture fix would need, so there is overlap between m8's exploitability estimate and the deferred m7 gate 1 even in the design-doc m8 framing.
- **Evaluation protocol for 3-4 players** is sketched at `docs/design.md:397` ("seat one copy of agent A among copies of agent B, then the reverse, over all seat orders"). The m3 eval harness (`run_match`, `run_paired`) is 2-seats-only; it needs generalising.

## Before the plan

Decisions to settle before slicing. Ask me each and record the answers in `docs/decisions.md`.

1. **Scope reconciliation.** Confirm m8 is design-doc m8 ("3 and 4 player support + exploitability estimate") and the m7 gate-1 fix is a separate future milestone (m7.5 / m11). If instead m8 is the gate-1 fix, re-plan. (My read: it's the former; see opening paragraph.)

2. **Player-count cover.** The design doc says "2 only. 2 to 4 everywhere" was the engine's commitment (D3). But the AI was "trained and validated on 2 first" (D3). Does m8 ship 3-player AND 4-player, or 3-player first with 4 as a stretch? Propose one.

3. **3-4 player match equity.** Options:
   - Fitted function (per design doc gap #10). A small MLP from `(scores_vector, dealer?)` → win probability per seat. Trained from greedy-vs-greedy self-play.
   - Coarse 3-D / 4-D lookup table at reduced resolution (say 5-point grid → `33^3 / 33^4` cells).
   - No match equity; use raw point residuals (lose score-aware's semantics).
   Pick one.

4. **Exploitability estimate.** The design-doc exit test for m8 includes "exploitability estimate … train a fresh agent against the frozen one, its win rate is a lower bound on the weakness." What agent do we treat as "frozen" and what architecture does the "trainee" use? Options:
   - Frozen = `clean-split-close` (strongest 2-player agent); trainee = policy clone retrained on games vs the frozen (a DAgger-adjacent loop).
   - Frozen = policy clone; trainee = a new policy trained against it with action-space CE.
   - Skip exploitability for m8 and ship it with 3-4 player support only.
   The m7 scaffolding gives us all the primitives for the first two.

5. **Evaluation harness generalisation.** The current `run_match` / `run_paired` is 2-seats-only. 3-4 player evaluation needs the "one A among copies of B, swap" protocol (`docs/design.md:397`). Scope: concrete signature change for `run_match`, or a separate `run_match_n` for N-seats? Propose one.

6. **What ships on the agent side for 3-4 players?** Minimal: the engine/eval harness + the baseline ladder (random, greedy, rule-based) running for N seats. Richer: also score-aware (needs a 3-4 player equity source) and the policy clone (works at inference without retraining but is out-of-distribution on 3-4 player observations). Pick the m8 scope.

7. **Exit test concretisation.** Design-doc row: "Results reported per seating for each player count." Concretise:
   - For N=3 and N=4, at least `random < greedy < rule-based` paired-seat Wilson LB > 0.5 at say 500 paired deals per seat permutation.
   - Plus the exploitability number if (4) is in scope.
   - Plus a single-page result doc under `docs/experiments/m8/`.

## Plan, with no code yet

1. Read `docs/progress.md`, `docs/decisions.md` (D1-D58), `docs/design.md` (the Milestone 8 row + the "Choices still open for discussion" row 3 if it touches 3-4 players + the "Gaps and risks" rows 9 and 10 at lines 509-510 + the Evaluation section at line 392-399), `docs/plans/m7.md` for shape of a milestone plan, the m7 experiment page at `docs/experiments/m7/slice5_result.md` (so you understand what to NOT replicate in m8), and `crates/conga-ai/src/eval.rs` (what's 2-seat-hardcoded) + `crates/conga-rules/` (what's already N-seat generic).
2. Confirm `main` holds `m7-accepted` and that the three CLAUDE.md checks pass. Report anything off.
3. List what you do not know yet: the exact 3-4 player showdown-rules behaviour (the engine supports 2-to-4 but may have seat-count-specific tests to extend); how `MatchState::finish_hand` and the dealer rotation generalise; whether `sample_state` is seat-count-general (D34); whether a fitted match-equity function needs to be seat-permutation-invariant or dealer-aware; what "paired deals" even means for 3+ seats. Research what you can and bring the rest as questions with options.
4. Propose the slices. For each one give the goal, the files, the tests, the check that proves it and how I can try it by hand. At least one slice must be a pre-code audit of 2-seat assumptions baked into the engine/eval/agents, because the m7 wrap exposed how many tests implicitly assume 2 seats (`conga-ai/tests/*.rs` for instance). Last slice runs the exit regressions at N=3 and N=4.
5. Wait for my approval. Then save the plan to `docs/plans/m8.md`, create the milestone branch (propose a name, e.g. `m8-multiplayer`) and start slice 1.

## What the plan must cover

Starting point. Propose a better cut if you see one.

- A `run_match_n` / `run_paired_n` generalisation of the eval harness. 3+-seat paired protocol per design doc evaluation section.
- Engine audit: where does `StandardConga` (and the showdown orchestrator) silently assume 2 seats? Any `hand_sizes.len() == 2` or `[_; 2]` arrays?
- Match equity for 3-4 players: fitted function or coarse grid or nothing. Trained from greedy-vs-greedy self-play for N=3 and N=4 if a fitted function is picked.
- 3-4 player extensions of the baselines: `random`, `greedy`, `rule-based` at minimum; `score-aware` and `clean-split-close` if the chosen match-equity approach supports them.
- Exit-test regressions under `#[ignore]`: per-seating Wilson LB > 0.5 for `random < greedy` and `greedy < rule-based` at N=3 and N=4.
- Optional exploitability measurement if that's in scope (question 4 above).
- One-page result doc at `docs/experiments/m8/`.
- No change to `RuleSet` or `Player::act`. If the 3-4 player work surfaces API churn, flag it as a deviation and ask.
- No speculative scope: the m7 gate-1 search-architecture fix is NOT this milestone. Keep it in the "Next" section of progress.md as a parallel open thread.

## Exit test

Per `docs/design.md:531`:

> Results reported per seating for each player count.

Concretised (confirm or override in the pre-slice decisions):

1. **N=3 regression**: `#[ignore]`d `greedy_beats_random_3p` and `rule_based_beats_greedy_3p_or_rule_based_beats_random_3p` (D35 taught us rule-based may not beat greedy; replicate the m3 compromise if needed) at 500 paired-seat-permutation deals.
2. **N=4 regression**: same shape at N=4.
3. **Per-seat reporting**: the result doc tabulates win rate per seat index, not just aggregate, so seat-position effects are visible.
4. **Exploitability**: if in scope, a single Wilson-LB-tagged number against the frozen opponent at some agreed sample count.

Follow the working loop in `CLAUDE.md`: one slice, checks, commit, stop report, then wait for me.
