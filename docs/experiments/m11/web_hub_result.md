# m11 — web hub result

Date: 2026-12-02. Branch `m11-web-hub`, slices 0–6. Decisions D76–D94.

## What shipped

The engine, the rules and the agent ladder compile to WebAssembly
(`conga-wasm`) and run entirely in the browser. The site is a static
Zola build with three Svelte islands over the WASM surface:

- `/play` — match-to-100 against the five m6-era agents, the TUI's
  cursor interaction model (arrows point, Enter acts, Shift-arrows
  reorder, meld/add are legal-variant cycles), full mouse parity,
  an always-visible action bar whose enabled states are engine truth,
  and a six-line action log so fast bot replies stay readable.
  Matches persist in `localStorage`; a restored finished match shows
  its result instead of dealing on.
- `/replays` — three curated JSON-lines logs replayed in the browser
  with both hands face up: a clean-split-close win (seed 11), a
  score-aware comeback from 45 points down (seed 29), and a
  stalemate war (seed 4). Catalogue curation is pattern-scanned, not
  hand-picked: `cargo run -p conga-wasm --example gen_replays -- scan
  <a0> <a1> <pattern> <from-seed> <count>`.
- Home preview — a fixed-seed opening deal (seed 5: a dealt triple of
  eights) rendered by the same board component, engine-driven.

Static pages (tactics, research, replays index) stay zero-JS. The
brand kit's banner, favicons, marks and social cards are wired; the
monochrome mark is inline and follows `currentColor`.

## Measured bundle (D82: target ≤ 1 MB gzip for engine + AI + equity table)

| asset | raw | gzip |
| --- | ---: | ---: |
| `wasm/conga_wasm_bg.wasm` | 539 426 | 133 932 |
| `js/islands/board-*.js` (shared) | 56 117 | 20 848 |
| `js/islands/play.js` | 13 875 | 4 938 |
| `js/islands/replay.js` | 8 099 | 3 221 |
| `js/islands/logic-*.js` (shared) | 3 947 | 1 539 |
| `js/islands/home.js` | 1 301 | 725 |
| `js/islands/style.css` | 9 931 | 1 771 |

**Total gzip 166 087 bytes ≈ 162 KB**, against the 1 MB D82 budget. The wasm bundle
carries the equity table embedded (D85: +27 KB gzip over the
filesystem-free build that panicked; the 2 MB value model is dropped
by linker GC while no entry point references it and will land only
when an agent that needs it is whitelisted). CI prints this table in
the workflow summary on every deploy.

## Deployment

`push → main` builds and deploys in CI (`.github/workflows/web.yml`):
wasm-pack → islands (`npm ci && npm run build`) →
`zola build --base-url "$DEPLOY_BASE_URL"` → Pages. The origin is a
repository variable with the Pages URL as default, so a custom
domain is a settings change, not a code change (D92). `web/config.toml`
keeps `localhost` for local development; CI overrides it. The same
push runs the three Rust checks plus `svelte-check` and Vitest
(`ci.yml`).

One-time manual step: repo Settings → Pages → Source "GitHub Actions".

## Not covered / honest gaps

- The workflows are untested until the branch merges and Actions runs
  them; the local equivalents of every step were verified by hand.
- Mobile `/play` is deferred by D80. The replay viewer's two-board
  grid collapses to one column below 420 px but is untested on a
  phone.
- The agent roster is the five m6-era baselines; m7's and m9's agents
  join by whitelisting plus one entry in the WASM dispatcher.
- No screenshots in this doc: the site is hand-verified in Chromium
  (headless DOM checks in the slice commits) and by Simone's
  playthroughs, which drove five fix slices.
