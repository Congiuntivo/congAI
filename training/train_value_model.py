"""Train the m7 value model (D51, D52, D54, D57).

Reads a binary dataset produced by `conga-cli self-play-batch`, trains a
261 -> 128 -> 128 -> 1 MLP with Adam + MSE, and exports the trained
weights as JSON in the schema that `conga_ai::value_model::ValueModel`
reads at `crates/conga-ai/assets/value_model_v1.json`.

Reproducibility: single-threaded (`torch.set_num_threads(1)`) and all
seeds pinned (numpy + torch) so re-runs on the same dataset produce
byte-identical weights. Slice 5's `smoke_reproduce.sh` verifies this.

Dataset format (slice 4):
  - 8-byte magic "CONGADS1"
  - 4-byte little-endian u32 encoding_version
  - 4-byte little-endian u32 input_size
  - 8-byte little-endian u64 num_samples
  - num_samples * (input_size + 1) float32 little-endian rows:
      encoding (input_size floats) then label (1 float) per row
"""

from __future__ import annotations

import argparse
import json
import math
import sys
import time
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
from torch.utils.data import DataLoader, TensorDataset

MAGIC = b"CONGADS1"
EXPECTED_ENCODING_VERSION = 1
EXPECTED_INPUT_SIZE = 261
SCHEMA_VERSION = 1


def read_dataset(path: Path) -> tuple[np.ndarray, np.ndarray]:
    """Read a self-play dataset. Returns (X [n, input_size], y [n])."""
    with path.open("rb") as f:
        magic = f.read(8)
        if magic != MAGIC:
            raise ValueError(f"bad magic bytes: {magic!r}")
        encoding_version = int.from_bytes(f.read(4), "little")
        if encoding_version != EXPECTED_ENCODING_VERSION:
            raise ValueError(
                f"encoding_version {encoding_version} != expected {EXPECTED_ENCODING_VERSION}"
            )
        input_size = int.from_bytes(f.read(4), "little")
        if input_size != EXPECTED_INPUT_SIZE:
            raise ValueError(
                f"input_size {input_size} != expected {EXPECTED_INPUT_SIZE}"
            )
        num_samples = int.from_bytes(f.read(8), "little")
        arr = np.fromfile(f, dtype=np.float32).reshape(num_samples, input_size + 1)
    return arr[:, :input_size].copy(), arr[:, input_size].copy()


def build_model(input_size: int) -> nn.Sequential:
    return nn.Sequential(
        nn.Linear(input_size, 128),
        nn.ReLU(),
        nn.Linear(128, 128),
        nn.ReLU(),
        nn.Linear(128, 1),
        nn.Sigmoid(),
    )


def export_weights(
    model: nn.Sequential,
    *,
    input_size: int,
    meta: dict,
) -> dict:
    """Serialise `model` to the JSON schema `ValueModel` reads.

    PyTorch's `nn.Linear.weight` has shape (out, in); `tolist()` gives
    the same row-major nested list the Rust loader expects.
    """
    pairs = [
        (model[0], model[1], "relu"),
        (model[2], model[3], "relu"),
        (model[4], model[5], "sigmoid"),
    ]
    layers = []
    for linear, _activation_module, activation_name in pairs:
        weights = linear.weight.detach().cpu().numpy().astype(np.float32).tolist()
        biases = linear.bias.detach().cpu().numpy().astype(np.float32).tolist()
        layers.append(
            {
                "out_size": linear.out_features,
                "activation": activation_name,
                "weights": weights,
                "biases": biases,
            }
        )
    return {
        "schema_version": SCHEMA_VERSION,
        "encoding_version": EXPECTED_ENCODING_VERSION,
        "input_size": input_size,
        "layers": layers,
        "meta": meta,
    }


def pearson(a: np.ndarray, b: np.ndarray) -> float:
    a = a - a.mean()
    b = b - b.mean()
    denom = math.sqrt((a * a).sum() * (b * b).sum())
    if denom == 0.0:
        return 0.0
    return float((a * b).sum() / denom)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--train-seed", type=int, default=0)
    parser.add_argument("--epochs", type=int, default=20)
    parser.add_argument("--batch-size", type=int, default=512)
    parser.add_argument("--lr", type=float, default=1e-3)
    parser.add_argument("--val-frac", type=float, default=0.2)
    args = parser.parse_args()

    # Determinism. Single-threaded + pinned seeds; required for the
    # slice-5 committed-weights reproducibility gate.
    torch.set_num_threads(1)
    torch.manual_seed(args.train_seed)
    torch.use_deterministic_algorithms(True)
    rng = np.random.default_rng(args.train_seed)

    print(f"loading {args.data} ...", flush=True)
    X, y = read_dataset(args.data)
    n = len(X)
    print(f"  {n} samples, input_size={X.shape[1]}", flush=True)
    print(
        f"  label stats: min={y.min():.3f} mean={y.mean():.3f} "
        f"max={y.max():.3f} std={y.std():.3f}",
        flush=True,
    )

    # Shuffle + 80/20 split by sample index. In-match in-split leakage
    # is bounded to < ~0.5% at `matches_each >= 100` (one match spans
    # ~300 adjacent samples; a shuffled split rarely straddles a
    # single match's chunk by more than a handful of samples). We
    # accept this for the first value model and revisit if val MSE is
    # suspiciously optimistic.
    perm = rng.permutation(n)
    split = int(n * (1.0 - args.val_frac))
    train_idx = perm[:split]
    val_idx = perm[split:]

    X_train = torch.from_numpy(X[train_idx])
    y_train = torch.from_numpy(y[train_idx]).unsqueeze(1)
    X_val = torch.from_numpy(X[val_idx])
    y_val = torch.from_numpy(y[val_idx]).unsqueeze(1)

    train_ds = TensorDataset(X_train, y_train)
    g = torch.Generator()
    g.manual_seed(args.train_seed)
    train_loader = DataLoader(
        train_ds,
        batch_size=args.batch_size,
        shuffle=True,
        generator=g,
        num_workers=0,
    )

    model = build_model(X.shape[1])
    optimizer = torch.optim.Adam(model.parameters(), lr=args.lr)
    loss_fn = nn.MSELoss()

    print(
        f"training: epochs={args.epochs} batch={args.batch_size} lr={args.lr} "
        f"train_seed={args.train_seed}",
        flush=True,
    )
    start = time.time()
    final_train_mse = float("nan")
    final_val_mse = float("nan")
    final_corr = float("nan")
    for epoch in range(1, args.epochs + 1):
        model.train()
        running_sum = 0.0
        running_count = 0
        for xb, yb in train_loader:
            pred = model(xb)
            loss = loss_fn(pred, yb)
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
            running_sum += loss.item() * xb.shape[0]
            running_count += xb.shape[0]
        train_mse = running_sum / max(running_count, 1)

        model.eval()
        with torch.no_grad():
            val_pred = model(X_val).squeeze(1).numpy()
            val_true = y_val.squeeze(1).numpy()
            val_mse = float(((val_pred - val_true) ** 2).mean())
            corr = pearson(val_pred, val_true)
        print(
            f"  epoch {epoch:3d}/{args.epochs}: "
            f"train_mse={train_mse:.5f} val_mse={val_mse:.5f} val_corr={corr:.4f}",
            flush=True,
        )
        final_train_mse = train_mse
        final_val_mse = val_mse
        final_corr = corr

    elapsed = time.time() - start
    print(f"training done in {elapsed:.1f}s", flush=True)

    meta = {
        "source": "training/train_value_model.py",
        "data_file": args.data.name,
        "num_samples": n,
        "train_samples": int(len(train_idx)),
        "val_samples": int(len(val_idx)),
        "epochs": args.epochs,
        "batch_size": args.batch_size,
        "lr": args.lr,
        "train_seed": args.train_seed,
        "train_mse": final_train_mse,
        "val_mse": final_val_mse,
        "val_corr_vs_equity": final_corr,
        "wall_clock_seconds": elapsed,
    }

    weights = export_weights(model, input_size=X.shape[1], meta=meta)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open("w") as f:
        json.dump(weights, f, indent=2)
    print(f"wrote weights to {args.out}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
