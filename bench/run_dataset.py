#!/usr/bin/env python3
"""Run the labelled dataset (`bench/dataset/manifest.jsonl`) through the VouchLens CLI.

Writes JSONL predictions (one line per case) suitable for `bench/evaluate_dataset.py`.
Requires a built `target/release/vouchlens` (or --cli) and locally available models.
This script does NOT download models or upload anything.

Example:
    python3 bench/run_dataset.py --model qwen3-vl-4b --out bench/results/predictions-qwen3-vl-4b.jsonl
    python3 bench/run_dataset.py --evidence-type audio_clip --limit 4 --dry-run
    python3 bench/evaluate_dataset.py --predictions bench/results/predictions-qwen3-vl-4b.jsonl \
        --out bench/results/dataset-metrics-qwen3-vl-4b.json \
        --calibration-out bench/results/calibration-samples-qwen3-vl-4b.jsonl
"""
from __future__ import annotations

import argparse
import json
import pathlib
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "bench" / "dataset" / "manifest.jsonl"
DEFAULT_CLI = ROOT / "target" / "release" / "vouchlens"


def evidence_flag(path: str) -> str:
    ext = pathlib.Path(path).suffix.lower()
    if ext in {".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".gif"}:
        return "--image"
    if ext in {".wav", ".mp3", ".m4a", ".aac", ".flac", ".ogg", ".opus"}:
        return "--audio"
    if ext in {".mp4", ".mov", ".mkv", ".webm", ".avi", ".m4v"}:
        return "--video"
    raise ValueError(f"unsupported evidence extension: {path}")


def build_cmd(cli: pathlib.Path, case: dict, model: str, calibration: str | None) -> list[str]:
    cmd = [str(cli), "run", "--model", model, "--title", case.get("title", f"dataset:{case['id']}"),
           "--expect", case["expectation"]]
    if case.get("steps"):
        cmd += ["--instruction", case["steps"]]
    for cp in case.get("checkpoints") or []:
        cmd += ["--checkpoint", cp]
    for ev in case.get("evidence") or []:
        cmd += [evidence_flag(ev["path"]), str(ROOT / ev["path"])]
    if calibration:
        cmd += ["--calibration", calibration]
    cmd.append("--json")
    return cmd


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", default=str(MANIFEST))
    ap.add_argument("--model", default="qwen3-vl-4b")
    ap.add_argument("--cli", default=str(DEFAULT_CLI))
    ap.add_argument("--out", default=str(ROOT / "bench" / "results" / "predictions.jsonl"))
    ap.add_argument("--calibration", default="", help="optional calibration map passed to the CLI")
    ap.add_argument("--only", default="", help="comma separated case ids")
    ap.add_argument("--app-type", default="")
    ap.add_argument("--evidence-type", default="")
    ap.add_argument("--failure-mode", default="")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--resume", action="store_true", help="skip ids already present in --out")
    ap.add_argument("--timeout", type=int, default=900)
    ap.add_argument("--dry-run", action="store_true", help="print first command and selected count, do not run model")
    args = ap.parse_args()

    cases = []
    with pathlib.Path(args.manifest).open(encoding="utf-8") as f:
        for line in f:
            if line.strip():
                cases.append(json.loads(line))
    if args.only:
        wanted = {s.strip() for s in args.only.split(",") if s.strip()}
        cases = [c for c in cases if c["id"] in wanted]
    if args.app_type:
        cases = [c for c in cases if c["app_type"] == args.app_type]
    if args.evidence_type:
        cases = [c for c in cases if c["evidence_type"] == args.evidence_type]
    if args.failure_mode:
        cases = [c for c in cases if c["failure_mode"] == args.failure_mode]
    if args.limit > 0:
        cases = cases[:args.limit]

    cli = pathlib.Path(args.cli)
    if args.dry_run:
        if not cases:
            print("no cases selected", file=sys.stderr)
            return 2
        print(f"selected {len(cases)} cases; example command:")
        print(" ".join(build_cmd(cli, cases[0], args.model, args.calibration or None)))
        return 0
    if not cli.exists():
        print(f"vouchlens CLI not found: {cli}. Build with `cargo build --release --locked` or `./build.sh` first.",
              file=sys.stderr)
        return 2

    out_path = pathlib.Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    done: set[str] = set()
    if args.resume and out_path.exists():
        for line in out_path.read_text(encoding="utf-8").splitlines():
            if line.strip():
                try:
                    done.add(json.loads(line)["id"])
                except Exception:
                    pass
        cases = [c for c in cases if c["id"] not in done]

    with out_path.open("a" if args.resume else "w", encoding="utf-8") as sink:
        for idx, case in enumerate(cases, 1):
            cmd = build_cmd(cli, case, args.model, args.calibration or None)
            print(f"▸ [{idx}/{len(cases)}] {case['id']} ({case['expected']}) …", flush=True)
            started = time.time()
            try:
                proc = subprocess.run(cmd, capture_output=True, text=True, timeout=args.timeout)
            except subprocess.TimeoutExpired:
                rec = {"id": case["id"], "expected": case["expected"], "error": "timeout", "returncode": None}
                sink.write(json.dumps(rec, ensure_ascii=False) + "\n")
                sink.flush()
                continue
            elapsed = round(time.time() - started, 1)
            rec = {
                "id": case["id"],
                "expected": case["expected"],
                "app_type": case["app_type"],
                "evidence_type": case["evidence_type"],
                "failure_mode": case["failure_mode"],
                "returncode": proc.returncode,
                "elapsed_sec": elapsed,
            }
            if proc.returncode in (0, 1, 2) and proc.stdout.strip():
                try:
                    data = json.loads(proc.stdout)
                    rec.update({
                        "verdict": data.get("overall"),
                        "overall": data.get("overall"),
                        "runId": data.get("id"),
                        "durationSec": data.get("durationSec"),
                        "confidence": (data.get("checkpoints") or [{}])[0].get("confidence") if data.get("checkpoints") else None,
                        "checkpoints": [
                            {
                                "verdict": cp.get("verdict"),
                                "confidence": cp.get("confidence"),
                                "rawConfidence": cp.get("rawConfidence", cp.get("confidence")),
                                "confidenceCalibrated": cp.get("confidenceCalibrated", False),
                                "reason": cp.get("reason"),
                            }
                            for cp in data.get("checkpoints", [])
                        ],
                        "crossValidation": data.get("crossValidation"),
                    })
                except json.JSONDecodeError as e:
                    rec["error"] = f"bad JSON: {e}; stdout={proc.stdout[-200:]}"
            else:
                rec["error"] = (proc.stderr or proc.stdout or "no output").strip()[-400:]
            sink.write(json.dumps(rec, ensure_ascii=False) + "\n")
            sink.flush()
            print(f"  → {rec.get('verdict', 'ERROR')} ({rec.get('error', 'ok')}) in {elapsed}s", flush=True)
    print(f"wrote predictions to {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
