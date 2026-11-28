# Milestone 7 slice 5 — committed value model v1 result

## Deliverables that landed

- `training/` uv-managed Python package (CPU-only torch 2.15.0 via
  `[tool.uv.sources]`, Python 3.13 via `.python-version`, numpy
  2.5.5). `train_value_model.py` reads the slice-4 binary dataset,
  trains a 261 → 128 → 128 → 1 MLP (ReLU + sigmoid, Adam, MSE),
  exports the slice-2 JSON schema.
- Dataset: `data/value_model_v1_samples.bin`, 268 808 samples / 268.7
  MiB, from 400 paired matches of `greedy` vs `greedy` seeded with
  42. Not committed (`/data/` is in `.gitignore`).
- Trained weights: `crates/conga-ai/assets/value_model_v1.json`, 1.6
  MiB. Val MSE 0.0076, val Pearson 0.952 against the committed
  equity-table label. Byte-identical reproducible given pinned seeds.
- `ValueModel::committed_v1()` loader (same `OnceLock` +
  `fs::read_to_string` pattern as `equity::committed_table`, D44).
- `BaselineAgent::ValueSearch` dispatcher switched from
  `value_model::toy_proxy()` to `committed_v1()`; retained a second
  variant `BaselineAgent::ValueSearchToy` + `--ai value-search-toy`
  so slice 6 can A/B the hand-coded proxy against the trained model.

## Training curve

Twenty epochs, 42.6 s wall clock (CPU, `torch.set_num_threads(1)`,
`torch.use_deterministic_algorithms(True)`). Train/val split: 80/20
by shuffled sample index.

| Epoch | train MSE | val MSE | val corr |
| ---: | ---: | ---: | ---: |
|  1 | 0.02572 | 0.01946 | 0.887 |
|  5 | 0.01174 | 0.01799 | 0.916 |
| 10 | 0.00917 | 0.00980 | 0.938 |
| 15 | 0.00765 | 0.00825 | 0.947 |
| 20 | 0.00673 | 0.00764 | 0.952 |

The model fits its training signal cleanly. Val-set predictions are
tightly correlated with the committed equity-table label.

## Head-to-head gate (m7 exit gate 1)

At K=50, D=3 (D55 defaults), 10-20 paired matches per cell (seed 1):

| A \ B        | wins  | mean A | mean B | hands/match |
| ---          | ---:  | ---:   | ---:   | ---:        |
| value-search vs random     | 10/10 | 13.2  | 120.0 | 3.50 |
| value-search vs greedy     |  0/10 | 115.9 | 18.1  | 4.20 |
| value-search vs rule-based |  0/20 | 114.6 | 25.9  | 4.55 |
| value-search-toy vs rule-based | 1/10 | 114.9 | 41.7 | 6.40 |
| search (greedy-leaf) vs greedy | 1/10 | 112.9 | 59.0 | 8.20 |
| search (greedy-leaf) vs rule-based | 0/10 | 119.4 | 56.6 | 8.50 |
| search (greedy-leaf) vs random | 10/10 | 10.8 | 113.7 | 7.30 |

**Gate 1 misses.** `search+value` does not beat `rule-based` outside
the 95% Wilson CI; empirically it loses every match.

## Diagnosis

- **Not caused by the slice-5 model.** Both the trained `committed_v1`
  and the hand-coded `toy_proxy` lose by similar wide margins against
  rule-based (0% and 10% respectively). Plain PIMC with the greedy
  leaf + equity-units refactor loses at the same rate (0% at K=20).
  Even the m4 scaffolding (PIMC + greedy leaf with raw-points scoring,
  D37) could only reach 4% vs `greedy`.
- **Not a model-fit problem.** Val Pearson 0.952 and val MSE 0.008 on
  the equity target are healthy.
- **Root cause is the one D37 already identified: strategy fusion.**
  The rollout policy (greedy) is stronger than the root policy
  (PIMC-with-value-leaf): at argmax time, every candidate action's
  averaged value collapses toward ~0.5 ± noise because (a) real
  terminal equity from Close actions lives in [0.45, 0.60] for most
  non-eliminated states and (b) the value head's forward on
  post-draw/post-discard states also lives in the same narrow band
  (training labels cluster around the match's per-hand equity delta,
  which is small). The signal-to-noise for picking a specific action
  is too low — the search behaves close to random for mid-hand
  decisions, so the hand-closing opponents (greedy, rule-based) win
  the hand-timing race every hand.
- A richer value head alone probably won't fix this: the ceiling is
  "equity if we continue with greedy from here", which greedy itself
  realises anyway. We beat random because random fails to realise it.

## What slice 5 cannot ship

- The design-doc m7 exit test ("equal strength at lower cost, or
  higher strength at equal cost") is predicated on gate 1 being
  reachable with the rollout-leaf-model construction. It is not under
  the current combination of (greedy rollout + value-only leaf +
  argmax over averaged equities).
- D37's discharge is therefore also not met; the value model lands
  but the standalone search still cannot beat rule-based.

## Paths forward (for Simone's call before slice 6)

Not mutually exclusive. All involve more design work than slice 5's
remaining budget.

1. **Switch the leaf role.** Drop the rollout entirely. For each
   legal action, apply it to K sampled determinised worlds, encode
   each resulting state and average the model's forward output. This
   is `leaf_depth = 0` in the current code (tested, still 0% vs
   rule-based). So a one-ply value head alone with these labels is
   not enough.
2. **Train a policy prior**, not just a value head. Each labelled
   sample carries the action the training agent took; add an
   action-probability head and use it at argmax time (AlphaZero-style
   one-ply with a policy prior + value head). This is a Q2-answer
   revisit; the plan explicitly deferred it as "more moving parts".
3. **Train with end-of-match outcome labels** (0/1), not end-of-hand
   equity-table bootstraps. Removes the "assumes greedy continuation"
   bias. More label variance, needs more data.
4. **Change the search structure.** ISMCTS replaces flat PIMC.
   Different milestone-scale work.
5. **Ship m7 as a scaffolding milestone with no exit test cleared,**
   documenting the architectural gap, and reopen in m8.

Current recommendation: either **(2) policy + value, train a prior
head** or **(3) end-of-match labels**. Both are small-scope follow-ons
that preserve the slice-4 data pipeline and the slice-3 search seam.
