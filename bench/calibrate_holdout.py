#!/usr/bin/env python3
"""Fit a checkpoint confidence calibration map on a train split and evaluate it on a held-out split.

The built-in `vouchlens calibrate --report` reports only in-sample ECE. This script
splits the labelled calibration samples at the case level (stratified by expected
verdict), calls `vouchlens calibrate` on the train split only, and reports ECE /
Brier score before and after calibration on the untouched test split.

Example:
    python3 bench/calibrate_holdout.py \
        --samples bench/results/calibration-samples-qwen3-vl-4b.jsonl \
        --out bench/results/calibration-holdout-qwen3-vl-4b.json
"""
from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import pathlib
import shutil
import subprocess
import tempfile
from collections import defaultdict

ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_CLI = ROOT / "target" / "release" / "vouchlens"


def load_rows(path: pathlib.Path) -> list[dict]:
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line:
            rows.append(json.loads(line))
    return rows


def row_label(row: dict) -> str:
    return str(row.get("expected", "unknown"))


def case_samples(row: dict) -> list[tuple[float, bool, str, str]]:
    """Return [(confidence, correct, expected_verdict, predicted_verdict)] for a row."""
    out = []
    exps = row.get("expectedCheckpoints")
    preds = row.get("predictedCheckpoints")
    if isinstance(exps, list) and isinstance(preds, list) and preds:
        for e, p in zip(exps, preds):
            if not isinstance(p, dict) or p.get("confidence") is None:
                continue
            exp = str(e)
            pred = str(p.get("verdict", ""))
            try:
                conf = float(p["confidence"])
            except (TypeError, ValueError):
                continue
            out.append((conf, pred == exp, exp, pred))
        if out:
            return out
    if row.get("confidence") is not None and row.get("expected") and row.get("predicted"):
        conf = float(row["confidence"])
        return [(conf, str(row["predicted"]) == str(row["expected"]), str(row["expected"]), str(row["predicted"]))]
    return out


def split_rows(rows: list[dict], seed: int, train_ratio: float) -> tuple[list[dict], list[dict]]:
    groups: dict[str, list[dict]] = defaultdict(list)
    for r in rows:
        groups[row_label(r)].append(r)
    train: list[dict] = []
    test: list[dict] = []
    for label in sorted(groups):
        group = sorted(groups[label], key=lambda r: hashlib.sha256(f"{seed}:{r.get('id', '')}".encode()).hexdigest())
        if len(group) == 1:
            train.extend(group)
            continue
        n_train = int(round(len(group) * train_ratio))
        n_train = max(1, min(len(group) - 1, n_train))
        train.extend(group[:n_train])
        test.extend(group[n_train:])
    return train, test


def flatten(rows: list[dict]) -> list[tuple[float, bool]]:
    out = []
    for r in rows:
        for conf, ok, _, _ in case_samples(r):
            out.append((conf, ok))
    return out


def apply_map(points: list[dict], raw: float) -> float:
    c = min(1.0, max(0.0, raw if raw == raw else 0.5))
    pts = sorted(points, key=lambda p: float(p["raw"]))
    if not pts:
        return 0.5
    if c <= float(pts[0]["raw"]):
        return min(1.0, max(0.0, float(pts[0]["calibrated"])))
    if c >= float(pts[-1]["raw"]):
        return min(1.0, max(0.0, float(pts[-1]["calibrated"])))
    for a, b in zip(pts, pts[1:]):
        ra, ca = float(a["raw"]), float(a["calibrated"])
        rb, cb = float(b["raw"]), float(b["calibrated"])
        if ra <= c <= rb:
            if abs(rb - ra) < 1e-12:
                return min(1.0, max(0.0, cb))
            return min(1.0, max(0.0, ca + (c - ra) / (rb - ra) * (cb - ca)))
    return min(1.0, max(0.0, float(pts[-1]["calibrated"])))


def reliability(samples: list[tuple[float, bool]], bins: int) -> list[dict]:
    acc = [[0, 0.0, 0] for _ in range(bins)]
    for conf, ok in samples:
        c = min(1.0, max(0.0, conf))
        idx = min(bins - 1, int(c * bins))
        acc[idx][0] += 1
        acc[idx][1] += c
        acc[idx][2] += 1 if ok else 0
    out = []
    for i, (count, sum_conf, positives) in enumerate(acc):
        out.append({
            "range": [round(i / bins, 6), round((i + 1) / bins, 6)],
            "count": count,
            "mean_confidence": round(sum_conf / count, 6) if count else 0.0,
            "empirical_accuracy": round(positives / count, 6) if count else 0.0,
        })
    return out


def ece(samples: list[tuple[float, bool]], bins: int) -> float:
    if not samples:
        return 0.0
    bins_data = reliability(samples, bins)
    return round(sum((b["count"] / len(samples)) * abs(b["mean_confidence"] - b["empirical_accuracy"])
                     for b in bins_data), 6)


def brier(samples: list[tuple[float, bool]]) -> float:
    if not samples:
        return 0.0
    return round(sum((conf - (1.0 if ok else 0.0)) ** 2 for conf, ok in samples) / len(samples), 6)


def summarize(before: list[tuple[float, bool]], after: list[tuple[float, bool]], bins: int) -> dict:
    return {
        "samples": len(before),
        "ece": ece(before, bins),
        "brier": brier(before),
        "mean_confidence": round(sum(c for c, _ in before) / len(before), 6) if before else 0.0,
        "empirical_accuracy": round(sum(1 for _, ok in before if ok) / len(before), 6) if before else 0.0,
        "ece_after": ece(after, bins),
        "brier_after": brier(after),
        "mean_confidence_after": round(sum(c for c, _ in after) / len(after), 6) if after else 0.0,
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--samples", default=str(ROOT / "bench" / "results" / "calibration-samples-qwen3-vl-4b.jsonl"))
    ap.add_argument("--out", default=str(ROOT / "bench" / "results" / "calibration-holdout-qwen3-vl-4b.json"))
    ap.add_argument("--cli", default=str(DEFAULT_CLI))
    ap.add_argument("--bins", type=int, default=10)
    ap.add_argument("--seed", type=int, default=20261230)
    ap.add_argument("--train-ratio", type=float, default=0.7)
    ap.add_argument("--keep-work", action="store_true")
    args = ap.parse_args()

    samples_path = pathlib.Path(args.samples)
    rows = [r for r in load_rows(samples_path) if case_samples(r)]
    if len(rows) < 2:
        print("need at least 2 labelled rows for a holdout split", file=sys.stderr)
        return 2
    train_rows, test_rows = split_rows(rows, args.seed, args.train_ratio)
    train_flat = flatten(train_rows)
    test_before = flatten(test_rows)
    if not train_flat or not test_before:
        print("empty train or test split", file=sys.stderr)
        return 2

    work_dir = pathlib.Path(tempfile.mkdtemp(prefix="vouchlens-cal-holdout-"))
    train_jsonl = work_dir / "train-samples.jsonl"
    train_jsonl.write_text("\n".join(json.dumps(r, ensure_ascii=False) for r in train_rows) + "\n", encoding="utf-8")
    train_map = work_dir / "train-map.json"
    train_report = work_dir / "train-report.json"
    cmd = [args.cli, "calibrate", "--input", str(train_jsonl), "--output", str(train_map),
           "--report", str(train_report), "--bins", str(args.bins)]
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
    if proc.returncode != 0:
        print(f"calibrate failed: {proc.stderr[-500:]}", file=sys.stderr)
        return 1
    map_obj = json.loads(train_map.read_text(encoding="utf-8"))
    points = map_obj.get("points", [])
    test_after = [(apply_map(points, conf), ok) for conf, ok in test_before]
    train_after = [(apply_map(points, conf), ok) for conf, ok in train_flat]

    result = {
        "schema": 1,
        "generated_at": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"),
        "samples_source": str(samples_path),
        "method": map_obj.get("method"),
        "split": {
            "unit": "case",
            "stratified_by": "expected",
            "seed": args.seed,
            "train_ratio": args.train_ratio,
            "train_cases": len(train_rows),
            "test_cases": len(test_rows),
            "train_samples": len(train_flat),
            "test_samples": len(test_before),
        },
        "bins": args.bins,
        "train_fit": summarize(train_flat, train_after, args.bins),
        "test_holdout": summarize(test_before, test_after, args.bins),
        "reliability_test_before": reliability(test_before, args.bins),
        "reliability_test_after": reliability(test_after, args.bins),
        "note": "ECE/Brier after calibration are evaluated on a held-out case split that was not used to fit the map.",
    }
    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if args.keep_work:
        print(f"work dir: {work_dir}")
    else:
        shutil.rmtree(work_dir, ignore_errors=True)
    print(json.dumps({"split": result["split"], "train_fit": result["train_fit"],
                      "test_holdout": result["test_holdout"]}, ensure_ascii=False, indent=2))
    print(f"wrote {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())