# m7 value-model training

Reproducible pipeline for the committed value-model weights at
`crates/conga-ai/assets/value_model_v1.json` (D51, D52, D54, D57).

## Tooling

Python managed with `uv` (not pip / venv / requirements.txt) — per the
project-wide pareto-dominant tool rule. CPU-only PyTorch wheel pinned
via `[tool.uv.sources]` in `pyproject.toml`. Python 3.13 pinned via
`.python-version`.

```
uv sync                        # one-off; installs deps into crates/conga-lab/.venv
```

## Pipeline

1. Generate the labelled dataset from paired self-play of the current
   ladder top (Rust side, rayon-parallel). ~200 matches-each gives
   ~500 k samples in ~1 minute on 12 cores:

   ```
   cargo run --release -p conga-cli -- self-play-batch \
     --matches-each 200 --seed 42 --out data/value_model_v1_samples.bin
   ```

2. Train the 261 → 128 → 128 → 1 MLP and export JSON weights. Pinned
   seeds and `torch.set_num_threads(1)` give byte-identical output
   across re-runs on the same dataset:

   ```
   uv run python train_value_model.py \
     --data ../../data/value_model_v1_samples.bin \
     --out  ../conga-ai/assets/value_model_v1.json \
     --train-seed 0 --epochs 20
   ```

## Reproducibility

- Python pinned via `.python-version` (3.13) and `uv.lock`.
- Model, optimizer, dataloader shuffler all seeded off `--train-seed`.
- `torch.set_num_threads(1)` and `torch.use_deterministic_algorithms(True)`
  remove the nondeterministic reduction order that multi-threaded BLAS
  introduces. Day-to-day iteration may drop the thread pin for speed;
  the committed-weights run goes through the pinned path.
- `data/value_model_v1_samples.bin` is not committed (`/data/` is in
  `.gitignore`). Regenerating with `--seed 42` reproduces it exactly
  (D54's dataset generation is deterministic).

## Schema

Exported JSON matches the Rust-side `conga_ai::value_model::ValueModel`
schema (D57). `weights[j][k]` is the weight from input `k` to output
`j` for that layer — row-major, out × in — which maps directly from
`torch.nn.Linear.weight.detach().cpu().numpy().tolist()`.
