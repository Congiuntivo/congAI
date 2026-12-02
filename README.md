<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/brand/readme-banner-frappe.svg">
  <img alt="conga/ — A Rust engine and AI for Conga, the Uruguayan card game." src="docs/brand/readme-banner-latte.svg">
</picture>

# Conga AI

A Rust engine and AI for Conga, the Uruguayan card game. The goal is an agent strong enough to explain its own decisions and surface tactics a human player can use at the table.

**Play it now — the site is live: [congiuntivo.github.io/congAI](https://congiuntivo.github.io/congAI/)**

Conga is an imperfect-information game: you see your hand, the discard history and the public melds, and nothing else. The agent has to reason about what each opponent could hold, and the rest of the design answers to that constraint.

## Play it in the browser

**[congiuntivo.github.io/congAI](https://congiuntivo.github.io/congAI)** — the engine and the agents compile to WebAssembly and run locally in the page, no backend:

- **[/play](https://congiuntivo.github.io/congAI/play/)** — a match-to-100 against any agent of the ladder. Keyboard-first, with the same cursor model as the terminal client: arrows point, `Enter` acts, `c` closes, `m`/`a` cycle the legal melds, Shift-arrows reorder your hand. The mouse works everywhere.
- **[/tactics](https://congiuntivo.github.io/congAI/tactics/)** — human-usable patterns the AI validated against the baselines, with the measurements attached.
- **[/research](https://congiuntivo.github.io/congAI/research/)** — the milestone log. Honest null results included.
- **[/replays](https://congiuntivo.github.io/congAI/replays/)** — curated matches scrubbed action by action, both hands face up.

## Play it in the terminal

Rust 1.99+, edition 2024.

```
cargo run -p conga-cli -- play --seed 42 --ai clean-split-close --log /tmp/match.jsonl
cargo run -p conga-cli -- replay /tmp/match.jsonl
cargo run -p conga-cli -- eval --p1 clean-split-close --p2 rule-based --games 200
```

Agents: `random`, `greedy`, `rule-based`, `score-aware`, `clean-split-close`, `search`, `policy`. `play` is 2-player by design; `debug-hand --players N` plays a single hand at 3 or 4 seats. `eval` runs paired deals and prints win rates with Wilson confidence intervals; the heavyweight regressions are `#[ignore]`d and run at milestone wraps. `replay` proves every hand in a log reproduces exactly.

## Status

Milestones m1–m8 are accepted and merged:

- **m1–m2** the core engine (exact-replay guarantees, conformance tests) and the server/TUI stack.
- **m3–m4** the baseline ladder and paired-deal eval harness; the belief tracker and PIMC search, shipped honestly as scaffolding after it could not beat greedy.
- **m5** the 2-player match equity table (573 800 Monte Carlo matches) and the score-aware agent built on it.
- **m6** the first validated tactic: `clean-split-close` beats rule-based 57.3% [54.2%, 60.3%] over 1000 paired deals, and its edge is the close-card choice, explained on the site's tactics page.
- **m7** the value-model exploration — an honest null; four architectures, none cleared the gate, all findings written up.
- **m8** 3 and 4 player support, and the exploitability floor: plain `greedy` beats the frozen top tactic 53.9% [50.8%, 57.0%], so the ladder is measured, not presumed.

m9 (information-set search, value models, self-play RL) is in progress on its own branch. m11, the web hub, wraps up here. Every result — including the failures — lives under `docs/experiments/`.

## Design notes

The engine does no I/O, reads no clock and uses no unseeded randomness. A game is stored as a ruleset id, every shuffle result and the action list; the exact-replay property is checked by a conformance test over thousands of random games. Library code uses no `unsafe` and no `unwrap` outside tests.

Rules are pluggable through the `RuleSet` trait. `StandardConga` is the first one and lives in `conga-rules`. No crate outside `conga-rules` hard-codes a rule of the variant.

The search agent uses PIMC: it samples complete states from the belief tracker, solves each determinization with a short rollout, and aggregates. The belief tracker starts from a uniform prior over opponent hands consistent with the deal and tightens on every public event. The match equity table is baked into the WASM build so the browser agents see the same numbers the native ones do.

## Workspace

| Crate | Role |
| --- | --- |
| `conga-core` | Shared types, the `RuleSet` trait, the meld solver, logs, replay. No I/O. |
| `conga-rules` | Rule-set modules. `StandardConga` is the first and currently the only one. |
| `conga-ai` | `Player` trait, the agent ladder, `BeliefTracker`, PIMC search, the headless eval harness. |
| `conga-protocol` | Wire messages and a versioned envelope over JSON lines. |
| `conga-server` | Authoritative match loop, `Transport` trait with an in-memory implementation, the JSON-lines match log. |
| `conga-tui` | Terminal client: card tiles, cursor navigation, meld cycle modes. |
| `conga-cli` | Entry points: `debug-hand`, `play`, `replay`, `build-equity`, `eval`, and the explanation tools. |
| `conga-wasm` | WebAssembly bindings over the engine and the agents; also ships the replay-catalogue generator as a native example. |
| `web/` | The site: Zola pages plus three Svelte islands (`/play`, `/replays`, the home preview) over the WASM engine. |
| `training/` | The uv-managed Python training loop (PyTorch) for the m7/m9 models. |

## Development

Three checks pass before every commit on a milestone branch:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The web stack builds the same way locally as in CI:

```
wasm-pack build crates/conga-wasm --target web --release
cp crates/conga-wasm/pkg/* web/static/wasm/
cd web && npm run build && zola serve      # http://localhost:1111
npm test                                   # the islands' Vitest suite
```

Pushes to `main` run the same checks in CI and deploy the site to GitHub Pages; the bundle size lands in the workflow summary against a 1 MB gzip budget.

## Docs

- [`docs/design.md`](docs/design.md): rules, architecture, stack, milestones.
- [`docs/decisions.md`](docs/decisions.md): every decision taken after the design doc.
- [`docs/progress.md`](docs/progress.md): current milestone, slice and branch.
- [`docs/plans/`](docs/plans): the approved slice plan per milestone.
- [`docs/experiments/`](docs/experiments): the measurements behind every claim above.
- [`CLAUDE.md`](CLAUDE.md): the slice-by-slice loop this repo runs on.

## License

MIT. See [`LICENSE`](LICENSE).
