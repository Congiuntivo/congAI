"""Train the m7 policy clone (D54, slice 5c).

Reads a binary dataset produced by `conga-cli self-play-batch` whose
per-sample label is the acting agent's chosen action class (see
`conga_ai::action_encoding`). Trains a 261 -> 128 -> 128 -> 124 MLP
with cross-entropy, exports the trained weights as JSON in the schema
`conga_ai::value_model::ValueModel` reads at
`crates/conga-ai/assets/value_model_v1.json`.

The final layer stays linear (produces logits); the Rust-side forward
is pure matmul + ReLU and `argmax` over logits is equivalent to
`argmax` over softmax, so there is no need to apply softmax at
inference.

Reproducibility: single-threaded (`torch.set_num_threads(1)`) and all
seeds pinned (numpy + torch) so re-runs on the same dataset produce
byte-identical weights. The slice-5c `smoke_reproduce.sh` verifies
this.

Dataset format (slice 4):
  - 8-byte magic "CONGADS1"
  - 4-byte little-endian u32 encoding_version
  - 4-byte little-endian u32 input_size
  - 8-byte little-endian u64 num_samples
  - num_samples * (input_size + 1) float32 little-endian rows:
      encoding (input_size floats) then label (1 float, integer class).
"""

from __future__ import annotations

import argparse
import json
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
NUM_ACTION_CLASSES = 124
SCHEMA_VERSION = 1


def read_dataset(path: Path) -> tuple[np.ndarray, np.ndarray]:
    """Read a self-play dataset. Returns (X [n, input_size], y [n] int64)."""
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
    X = arr[:, :input_size].copy()
    y = arr[:, input_size].astype(np.int64).copy()
    if y.max() >= NUM_ACTION_CLASSES or y.min() < 0:
        raise ValueError(
            f"class labels out of range [0, {NUM_ACTION_CLASSES}): min={y.min()}, max={y.max()}"
        )
    return X, y


def build_model(input_size: int, num_classes: int) -> nn.Sequential:
    return nn.Sequential(
        nn.Linear(input_size, 128),
        nn.ReLU(),
        nn.Linear(128, 128),
        nn.ReLU(),
        nn.Linear(128, num_classes),
    )


def export_weights(
    model: nn.Sequential,
    *,
    input_size: int,
    meta: dict,
) -> dict:
    """Serialise `model` to the JSON schema `ValueModel` reads.

    PyTorch's `nn.Linear.weight` has shape (out, in); `tolist()` gives
    the same row-major nested list the Rust loader expects. The final
    layer stays "linear" (logits) — Rust's forward does not apply
    softmax, and argmax over logits is identical to argmax over softmax.
    """
    pairs = [
        (model[0], "relu"),
        (model[2], "relu"),
        (model[4], "linear"),
    ]
    layers = []
    for linear, activation_name in pairs:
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

    torch.set_num_threads(1)
    torch.manual_seed(args.train_seed)
    torch.use_deterministic_algorithms(True)
    rng = np.random.default_rng(args.train_seed)

    print(f"loading {args.data} ...", flush=True)
    X, y = read_dataset(args.data)
    n = len(X)
    print(f"  {n} samples, input_size={X.shape[1]}", flush=True)
    class_counts = np.bincount(y, minlength=NUM_ACTION_CLASSES)
    nonzero_classes = int((class_counts > 0).sum())
    print(
        f"  class counts: {nonzero_classes}/{NUM_ACTION_CLASSES} non-empty, "
        f"top 5: {sorted(zip(class_counts, range(NUM_ACTION_CLASSES)), reverse=True)[:5]}",
        flush=True,
    )

    perm = rng.permutation(n)
    split = int(n * (1.0 - args.val_frac))
    train_idx = perm[:split]
    val_idx = perm[split:]

    X_train = torch.from_numpy(X[train_idx])
    y_train = torch.from_numpy(y[train_idx])
    X_val = torch.from_numpy(X[val_idx])
    y_val = torch.from_numpy(y[val_idx])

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

    model = build_model(X.shape[1], NUM_ACTION_CLASSES)
    optimizer = torch.optim.Adam(model.parameters(), lr=args.lr)
    loss_fn = nn.CrossEntropyLoss()

    print(
        f"training: epochs={args.epochs} batch={args.batch_size} lr={args.lr} "
        f"train_seed={args.train_seed}",
        flush=True,
    )
    start = time.time()
    final_train_loss = float("nan")
    final_val_loss = float("nan")
    final_val_acc = float("nan")
    for epoch in range(1, args.epochs + 1):
        model.train()
        running_sum = 0.0
        running_count = 0
        for xb, yb in train_loader:
            logits = model(xb)
            loss = loss_fn(logits, yb)
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
            running_sum += loss.item() * xb.shape[0]
            running_count += xb.shape[0]
        train_loss = running_sum / max(running_count, 1)

        model.eval()
        with torch.no_grad():
            logits = model(X_val)
            val_loss = float(loss_fn(logits, y_val).item())
            preds = logits.argmax(dim=1)
            val_acc = float((preds == y_val).float().mean().item())
        print(
            f"  epoch {epoch:3d}/{args.epochs}: "
            f"train_ce={train_loss:.5f} val_ce={val_loss:.5f} val_acc={val_acc:.4f}",
            flush=True,
        )
        final_train_loss = train_loss
        final_val_loss = val_loss
        final_val_acc = val_acc

    elapsed = time.time() - start
    print(f"training done in {elapsed:.1f}s", flush=True)

    meta = {
        "source": "training/train_value_model.py",
        "task": "policy_clone",
        "num_classes": NUM_ACTION_CLASSES,
        "data_file": args.data.name,
        "num_samples": n,
        "train_samples": int(len(train_idx)),
        "val_samples": int(len(val_idx)),
        "epochs": args.epochs,
        "batch_size": args.batch_size,
        "lr": args.lr,
        "train_seed": args.train_seed,
        "train_ce": final_train_loss,
        "val_ce": final_val_loss,
        "val_accuracy": final_val_acc,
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
