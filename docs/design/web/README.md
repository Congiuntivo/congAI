# Web hub — Proposal 2 design export

Static HTML export of the design chosen for the web hub milestone (see `docs/plans/m10.md`).

Produced by Claude Design on 2026-11-28 from a brief at `docs/prompts/09-milestone-10.md` (if present) or by the design conversation that led to m10.

## What's here

- `P2Home.dc.html` — home page, Frappé (dark)
- `P2HomeLatte.dc.html` — home page, Latte (light)
- `P2Tactic.dc.html` — Clean-split close tactic page, Frappé
- `P2TacticLatte.dc.html` — Clean-split close tactic page, Latte
- `_runtime/` — React runtime used only to preview the exported HTML locally; not part of the implementation

## Viewing locally

Serve this folder with a local web server (the `_runtime/` scripts are blocked when opening the files directly):

```
cd docs/design/web
python3 -m http.server 8080
# then open http://localhost:8080/P2Home.dc.html
```

## Status

Reference only. The real site (Zola + WASM, see `docs/plans/m10.md`) rebuilds these pages against the engine's real state, not the hand-coded ASCII block in the export.
