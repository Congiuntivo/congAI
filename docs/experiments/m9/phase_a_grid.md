# m9 Phase A: ablation grid (slice A.4)

Dec 2, 2026 · branch `m9-search-rl` · D76

## What this slice measures and what it defers

D76 (Simone's option (c)): the full 24-cell grid at the plan's budget
(500 paired deals at N=2, 300 at N=3 and N=4) is **deferred to after
slice B.3**, when the value-net leaf turns a 500-rollout leaf into one
forward pass and the grid re-runs cheaply. What ran in A.4:

1. **Exit regression** (committed, `#[ignore]`d):
   `ismcts_cs_policy_beats_clean_split_close` at 2000 paired deals in
   `crates/conga-ai/tests/phase_a_exit.rs`. This is the Phase A gate
   (D75): the champion config beats `clean-split-close` with the
   Wilson 95% lower bound above 0.5.
2. **Exit diagnostic** (this page): the same cell at 100 paired deals
   (200 matches), release, seed 164, through `bench-agent`.
3. **Smoke grid** (this page): all eight plug cells at 5 paired deals
   (10 matches) each against `clean-split-close`, release, seed 164,
   through `bench-grid`. This is pipeline evidence plus a first
   direction, not statistics: 10 matches give a Wilson half-width of
   about ±31 pp.

The plan's `ismcts_cs_beats_pimc_cs` at 1000 paired deals was dropped
(D76): A.1's committed 100-paired smoke already carries the
search-swap evidence.

## Cost accounting

- Measured on this machine (release, 12 cores, seed 164): one paired
  deal of `ismcts-cs-policy` vs `clean-split-close` takes 780.8 s
  (two matches, serial within the pair), ≈ 1 decision/s combined. A
  match against `clean-split-close` costs ≈ 6.5 CPU-min — roughly the
  both-sides-searching rate A.1 measured for ISMCTS vs PIMC, because
  the defensive opponent stretches matches over more hands.
- The exit regression: 4000 matches ≈ 430 CPU-hours. ≈ 18 days
  serial; ≈ 36 h wall on 12 cores through `run_batch_parallel`. Run
  it as `cargo test -p conga-ai --test phase_a_exit --release --
  --ignored --nocapture`.
- The serial `run_batch` stays untouched; `run_batch_parallel` is
  bit-identical to it (same per-pair seeds, same order) and
  `run_batch_parallel_matches_the_serial_stream` pins that.
- Correction: A.1's ignore-note claimed "~2 h on 12 cores" for a
  smoke that runs the serial `run_batch`; the true serial cost is
  ~20 h. Re-time A.1's smoke under the parallel path when it next
  runs.
- The runs on this page were launched concurrently on 12 cores, so
  their decisions/s and duration columns are contended; win rates and
  mean scores are seed-deterministic and unaffected.
- `bench-grid` streams each cell's row to stderr as it completes, so
  an interrupted grid keeps its finished cells visible; the stdout
  table stays clean for piping into a file.

## Smoke grid (N=2, 6 paired deals each, vs clean-split-close, seed 164)

Launched concurrently with the exit diagnostic, so durations are
contended; wins and scores are seed-deterministic.

| Agent | Opp | Seats | Wins/Games | Win % | 95% CI | Score A | Score B | dec/s |
| --- | --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| ismcts-cs-policy | clean-split-close | 2 | 6/12 | 50.0% | [25.4%, 74.6%] | 94.9 | 81.9 | 1 |
| ismcts-cs | clean-split-close | 2 | 6/12 | 50.0% | [25.4%, 74.6%] | 94.9 | 81.9 | 1 |
| ismcts-gr-policy | clean-split-close | 2 | 5/12 | 41.7% | [19.3%, 68.0%] | 107.1 | 63.8 | 1 |
| ismcts-gr | clean-split-close | 2 | 5/12 | 41.7% | [19.3%, 68.0%] | 107.1 | 63.8 | 2 |
| pimc-cs-policy | clean-split-close | 2 | 4/12 | 33.3% | [13.8%, 60.9%] | 97.8 | 67.5 | 6 |
| pimc-cs | clean-split-close | 2 | 4/12 | 33.3% | [13.8%, 60.9%] | 97.8 | 67.5 | 5 |
| pimc-gr-policy | clean-split-close | 2 | 4/12 | 33.3% | [13.8%, 60.9%] | 95.7 | 70.2 | 5 |
| pimc-gr | clean-split-close | 2 | 4/12 | 33.3% | [13.8%, 60.9%] | 95.7 | 70.2 | 5 |

Three readings, one of them a discovery:

- **Leaf axis, real and large.** The CleanSplit leaf beats the Greedy
  leaf on mean score at both searches: with ISMCTS the champion-side
  mean is 94.9 vs 107.1 (a 12-point swing on own score, and the
  Greedy-leaf cells average above the 100-point elimination line).
  m7's D37 diagnosis (the leaf is the binding constraint) reproduces
  under the new search frame.
- **Search axis, directionally positive.** At the same CleanSplit
  leaf, ISMCTS's mean-score gap is −13.0 vs PIMC's −29.8 (wins 6/12
  vs 4/12). The search swap helps against `clean-split-close`, but
  n=12 cannot order the cells; the A.1 smoke at n=20 points the same
  way on mean score.
- **Prior axis: measured zero because it is not wired.** The
  policy-prior rows are bit-identical to the uniform rows (same
  wins, same mean scores to every digit) for both searches. This is
  not a finding about the prior's strength: `IsmctsSearch::choose`
  receives the prior as `_prior` (`search/ismcts.rs:660`) and
  `select_puct` hard-codes `P(a) = 1/|legal|`
  (`search/ismcts.rs:715`), so A.2 preserved A.1's uniform PUCT and
  `PolicyNetPrior` has never influenced an ISMCTS decision. PIMC
  ignores the prior by design (flat sampling, no tree to order).
  Behaviorally, `ismcts-cs-policy.toml` is `ismcts-cs.toml`; the
  Phase A champion as named in D66/D75 does not exist yet, and the
  exit diagnostic therefore measured ISMCTS + CleanSplit leaf with a
  uniform prior.

## Exit diagnostic (ismcts-cs-policy vs clean-split-close, 100 paired deals, seed 164)

```
crates/conga-ai/configs/phase_a/ismcts-cs-policy.toml vs clean-split-close (seats=2):
33/100 = 33.0%, Wilson 95% [24.6%, 42.7%], mean score 102.8 vs 71.5,
decisions/s 3, duration 11832.5s (release, contended with the grid run)
```

Single-pair ground measurement first (uncontended): one paired deal =
780.8 s, ≈ 1 decision/s, champion lost 0/2 with mean score 119.5 vs
91.0. The 100-pair run confirms it at precision: the champion's mean
score (102.8) sits above the 100-point elimination line while the
opponent's (71.5) does not.

## Reading

**The Phase A exit test is not met at diagnostic precision.** The
best real Phase A configuration (SO-ISMCTS + CleanSplit leaf; the
policy prior is currently a no-op, see the grid section) loses to
`clean-split-close` 33/100 with the entire Wilson interval below 50%
and a 31-point mean-score gap. Launching the full 2000-paired-deal
regression on this evidence would burn ≈ 430 CPU-hours to confirm a
result whose interval already excludes the gate; Simone decides
whether to run it anyway for the record, and the regression's champion
cell should not be re-run as named until the prior is wired.

What the numbers say, carefully:

- **It is the same figure m7 produced, from a different search
  frame.** m7's `search-cs` (PIMC + CleanSplit leaf) scored 35%
  against direct `clean-split-close` at 55% on the same cell (D58).
  A.1's ISMCTS-vs-PIMC smoke could not separate the two searches
  (50% [29.9%, 70.1%], a 2.4-point mean-score edge to ISMCTS). A.4
  now shows that swapping the search frame does not move the
  `clean-split-close` number: fixing root-level strategy fusion alone
  does not repair the deficit.
- **The pattern matches D37's original diagnosis at a different
  layer.** In PIMC the rollout policy was stronger than the root
  policy, and the search dragged it down. Here the rollout policy
  (`CleanSplit`, m7's strongest hand-crafted leaf) is itself weaker
  than `clean-split-close` — a wrapper around rule-based whose
  close-card selection is exactly the judgment the search would need
  at its leaf. A 500-rollout leaf built from a policy weaker than
  the opponent caps the tree's judgment of close decisions, the
  highest-leverage decision in the game (D41, D45). The searching
  side's mean score sitting above the elimination line is consistent
  with losing the close race repeatedly.
- **The prior gap is unmeasured, not measured-zero.** Wiring
  `ActionPrior` into `select_puct` is required before the D66/D75
  champion exists, and Phase B depends on the same wiring
  (`PolicyNetPrior` would reach PUCT only through it). The wiring
  has a real design choice in it: a root-only prior (one policy-net
  forward per decision, ordering the root's PUCT) versus a per-node
  prior (a forward pass at every expansion, AlphaZero-style, but over
  determinized states whose observations differ from the root's —
  materially more expensive and a different information model).
- **What this does not yet rule out:** the search swap's value at
  matched cost against other searches (the grid's mean-score gaps
  favor ISMCTS at both leaves), the prior's value once wired, and
  the N=3/4 legs. The deferred post-B.3 grid answers all three with
  a cheap leaf.
- **Consequence for the plan:** Phase B is now the load-bearing
  phase, and the leaf is the indicted component — which is Phase B's
  exact thesis (a learned value head replaces the rollout leaf).
  Phase A's fallback A1 (MO-ISMCTS) does not touch the indicted
  component. The honest options at the phase gate are (i) accept
  Phase A as scaffolding on the m4/m7 precedent (D37, D58) with the
  plug surface, the configs, the parallel harness, the diagnostic and
  the prior-gap discovery as the deliverables, then open B.1, and
  (ii) spend the fallback budget on A1 (MO-ISMCTS) first. I
  recommend (i), with a small A.5 wiring the prior into root PUCT so
  the champion name is honest before Phase B builds on it.

## A.5 follow-up: the prior wired, the champion re-measured

A.5 (D77) wires `ActionPrior` into ISMCTS root PUCT (root-only, one
`prior` call per decision; inner nodes stay uniform; uniform
behaviour pinned bit-identical by the A.2 equivalence tests plus
`tests/ismcts_prior.rs`). `ismcts-cs-policy.toml` now behaves
differently from `ismcts-cs.toml`, so the A.4 exit diagnostic (which
measured the champion *as an alias of* `ismcts-cs`) no longer
describes the champion. The re-measure:

- **Cost, one paired deal (seed 164, release):** 4344 s ≈ 72 min,
  ≈ 36 CPU-min per match — 5.5x the pre-wire rate. One policy-net
  forward per decision cannot explain that; the prior changes the
  champion's play so matches run far longer (more hands, more
  decisions on both sides). `decisions/s` dropped below 0.5.
- **Single pair:** 0/2, mean score 102.5 vs 76.5. Same direction as
  every Phase A cell against `clean-split-close`: the searching side
  ends above the elimination line.

<!-- A5_DIAGNOSTIC -->

**30 paired deals (seed 164, release, 12 cores):**

```
crates/conga-ai/configs/phase_a/ismcts-cs-policy.toml vs clean-split-close (seats=2):
19/60 = 31.7%, Wilson 95% [21.3%, 44.2%], mean score 100.1 vs 68.4,
decisions/s 4 (parallel aggregate), duration 8092.1s
```

Against the uniform-prior diagnostic (33.0% [24.6%, 42.7%], mean
102.8 vs 71.5): the intervals overlap almost entirely and the
mean-score gap is unchanged (−31.7 vs −31.3). The m7 policy prior
does not move the `clean-split-close` number; it multiplies the
cost. The prior axis is a Phase A dead end, consistent with the m7
history (the clone scored 1/20 against rule-based in the m7
ladder, D54's dataset ceiling). Phase B's learned leaf is the
remaining in-plan lever, and the exit gate waits for it.

Cost, measured from the 30-pair batch: 8092 s wall on 12 cores for
60 matches ⇒ ≈ 27 CPU-min per match, 4x the pre-wire rate (the
single-pair reading of 72 min was contended by this batch and is an
upper bound). The split between "matches run longer" and "each
decision is dearer" is unmeasured; the macro number is what
matters: at ≈ 27 CPU-min per match the committed 2000-pair exit
regression is ≈ 1800 CPU-hours, ≈ 7.5 days on 12 cores, and is not
runnable before Phase B's cheap leaf.

Consequences, stated plainly:

- The committed exit regression's cost note (≈ 430 CPU-hours for
  2000 pairs) was written for the pre-wire rate. At ≈ 36 CPU-min per
  match the same 2000 paired deals is ≈ 2400 CPU-hours, ≈ 8 days on
  12 cores. The full-budget exit gate is not runnable at Phase A's
  per-decision cost, prior or no prior; this is the same wall the
  Phase A performance note predicted and the reason the plan's
  budget decision (D76) deferred the heavy grids to Phase B.
- The m7 policy net is a behavioural clone of the m6-era ladder
  (D54, and m7's slice-5 attempt C scored 1/20 against rule-based).
  A root prior drawn from a weak clone plausibly drags the search
  toward the clone's preferences when the prior is peaked and the
  exploration term concentrates visits on the prior's argmax. The
  re-measured win rate below tests that directly: if the wired
  champion is at or below the uniform champion's 33%, the prior axis
  is a Phase A dead end and Phase B's learned leaf is the last
  in-plan lever.

## Next (updated after A.5)

- The exit regression as committed (2000 paired deals) is not
  runnable at Phase A's per-decision cost: pre-wire ≈ 430 CPU-hours,
  wired ≈ 2400 CPU-hours (≈ 8 days on 12 cores). Any exit-gate run
  waits for Phase B's cheap leaf, or runs at a reduced pair count
  Simone chooses.
- The phase gate is decided (D77): Phase A accepted as scaffolding,
  the A1 fallback is not taken, Phase B opens next (B.1, dataset
  producer).
- The N=3 and N=4 leg of the Phase A exit test needs a decision: the
  plan words it as "does not regress against `clean-split-close` at
  N=3 or N=4", but `clean-split-close` refuses above 2 seats (D62).
  Options: define the N>2 leg against a capable field (e.g. beats
  the `rule-based` rotation field with Wilson lower bound above
  `1/N`, the m8 exit-regression pattern), or fold the N>2 evidence
  into the post-B.3 grid.
- The rotation path of `bench-agent` is still serial; parallelize it
  when the post-B.3 grid runs (D76 note).
