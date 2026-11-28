# Milestone 7 slice 5 — committed model v1 result

m7 ships as **scaffolding**. Gate 1 (search+value beats rule-based,
discharging D37) is not cleared under any of the three architectures
explored. The learned agents, the training pipeline, the encoding,
the committed weights and the policy player all land — but none
climb the ladder to rule-based. The three attempts and their
failure modes are documented below.

## Deliverables that landed

- `training/` uv-managed Python package (CPU-only torch 2.15.0 via
  `[tool.uv.sources]`, Python 3.13 pinned, numpy 2.5.5).
  `train_value_model.py` reads the slice-4 binary dataset, trains the
  committed MLP with CE loss, exports the slice-2 JSON schema.
- Dataset: `data/value_model_v1_samples.bin`, 338 196 samples / 338
  MiB, from 200 paired matches of `score-aware` vs `score-aware`
  plus `clean-split-close` vs `clean-split-close`. Not committed
  (`/data/` is in `.gitignore`).
- Trained weights: `crates/conga-ai/assets/value_model_v1.json`,
  1.9 MiB. 261 → 128 → 128 → 124 MLP (policy classifier), 20
  epochs, val CE 0.236, val accuracy 92.25%.
- `ValueModel::committed_v1()` loader (OnceLock + runtime
  `fs::read_to_string`, mirrors `equity::committed_table`).
- New `conga-ai::action_encoding` module (`NUM_ACTION_CLASSES = 124`,
  canonical action-to-class map).
- New `conga-ai::policy::PolicyPlayer`: one-ply policy clone with
  `Phase::Showdown` greedy fallback. `BaselineAgent::Policy` +
  `--ai policy`. Fast: ~5-12 k decisions / sec (vs ~10 /sec for
  score-aware).

## Attempt A: value head, hand-end equity labels (initial slice 5)

Labels: `committed_table().lookup(own_total, opp_total)` at hand end.
Model: 261 → 128 → 128 → 1 sigmoid. Val MSE 0.0076, val Pearson
0.952.

Head-to-head at K=50, D=3:

| A \ B | wins | mean A | mean B |
| --- | ---: | ---: | ---: |
| value-search vs random | 10/10 | 13.2 | 120.0 |
| value-search vs greedy | 0/10 | 115.9 | 18.1 |
| value-search vs rule-based | 0/20 | 114.6 | 25.9 |

Diagnosis: argmax over averaged equities collapses to noise when the
per-action equity delta is small (hand-end equities for non-eliminated
states live in a narrow [0.4, 0.6] band). Close actions (real
terminal equity ~0.55) lose the argmax to Draw/Discard actions whose
model predictions wobble above. The agent refuses to close against
aggressive closers.

## Attempt B: value head, end-of-match 0/1 labels

Labels: 1.0 if acting seat eventually won the match, else 0.0.
Model: same architecture. Val MSE 0.094, val Pearson 0.80. Stronger
label variance by design (std 0.5 vs 0.3 for equity); correlation is
weaker but there's no "assumes-continuation" bias to work around.

| A \ B | wins |
| --- | ---: |
| value-search vs rule-based | 0/20 |

Same failure mode as (A). Bigger label spread didn't help — the
narrowness is in the model's **per-action** output, not its overall
calibration. PIMC's argmax still can't discriminate well.

## Attempt C: policy clone, cross-entropy labels (slice 5c, shipped)

Labels: the acting agent's chosen action class (124-class vocabulary;
`conga_ai::action_encoding::action_class`). Model: 261 → 128 → 128
→ 124 linear logits. Val CE 0.236, val accuracy 92.25%. No PIMC,
no rollouts — just encode-forward-argmax-over-legal.

Head-to-head at seed 1 (20 games each, no `--samples` since the
model is deterministic per observation):

| A \ B | wins | mean A | mean B | hands/match | decisions/sec |
| --- | ---: | ---: | ---: | ---: | ---: |
| policy vs random | 20/20 | −5.9 | 117.4 | 3.05 | 12 849 |
| policy vs rule-based | 1/20 | 108.5 | 48.0 | 14.55 | 6 681 |
| policy vs greedy | 1/20 | 109.3 | 38.4 | 14.00 | 6 100 |
| policy vs clean-split-close | 0/20 | 107.2 | 34.2 | 14.65 | 6 115 |

Mean scores vs random go negative (closing with the −10 bonus every
hand); 3.05 hands/match. The agent is clearly playing its teacher's
style on in-distribution states.

Diagnosis: classic imitation-learning compounding error. 92% per-
decision agreement with the teacher means (0.92)^N over a long match
diverges. The 8% deviations put the agent in states the teacher
never visited, where the model's predictions are OOD; subsequent
decisions compound the error.

Known coarse-grained collapses in the action vocabulary (`LayMeld`
flattens all melds to class 122, `AddToMeld` drops `meld_index`) add
to the deviation rate inside the hand, but the Showdown greedy
fallback (added after the first smoke) absorbs most of their impact
— the agent now plays a full 14-hand match before losing rather than
a 4-hand cascade.

## Scope that would be needed to clear gate 1

Already out of slice-budget, worth stating so m8 opens with the
right shape:

1. **DAgger-style self-correction.** Replay the current policy
   through self-play, label its states with the teacher's choices
   (score-aware's action per state), retrain. Iterate. Standard fix
   for compounding imitation errors. ~1-2 days of work.
2. **AlphaZero-style policy + value + search.** One shared trunk,
   two heads, plug the policy prior into UCB-style tree search.
   Fundamentally better architecture; much more scope. ~1 week+.
3. **Richer action vocabulary.** Encode `LayMeld` by its exact
   meld; stop collapsing `AddToMeld`'s `meld_index`. Reduces within-
   class ambiguity. Would help the policy-clone path specifically.
4. **ISMCTS.** Different search algorithm. Design-doc notes it
   (`docs/design.md:390`); scope-wise it's an m8+ bet.

## Shipped state

- `conga-ai` has: `action_encoding`, `policy::PolicyPlayer`,
  `BaselineAgent::Policy`, `--ai policy` wired across `play` / `eval`.
- `value_model::ValueModel::forward` now returns `Vec<f32>` (scalar
  path is `forward_scalar`) so the same type serves scalar value
  heads (slice 3 `toy_proxy`, still used in the scaffolding search
  tests) and vector policy heads (slice 5c).
- `search.rs` `LeafEvaluator::ValueModel` stays — it still works for
  scalar models — but isn't wired into any committed agent anymore
  (A and B's value heads are gone from the dispatcher).
- Three CLAUDE.md checks green (378 passed / 11 ignored).
- No exit regression added. Gate 1 would fail; filing an ignored
  regression that's known-red is worse than filing none.

## Decision requested from Simone

Choose how to close m7:

1. **Accept slice 5 as m7's terminal state**, tag `m7-accepted`
   with a documented exit-test miss, and reopen the "beat rule-based"
   target in m8 under one of DAgger / AlphaZero / richer action
   vocabulary / ISMCTS.
2. **Extend m7** with a DAgger iteration as a slice 5d. ~1-2 days.
   Risk: still might not clear gate 1 against the strongest ladder
   agents (clean-split-close, score-aware) even if it beats
   rule-based.
3. **Extend m7** with AlphaZero-style architecture. ~1 week+.
   Highest probability of clearing gate 1 but by far the largest
   scope.
