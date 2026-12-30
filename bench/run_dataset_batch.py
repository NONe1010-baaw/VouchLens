#!/usr/bin/env python3
"""Run the labelled dataset through VouchLens `batch` mode and write predictions JSONL.

Why this exists: `bench/run_dataset.py` invokes `vouchlens run` once per case, and
the CLI stops the local engine after each single run (so every case pays model
load time and the server is restarted). `batch` reuses one engine for up to 128
cases and supports the synchronous worker pool, so the full 354-case dataset is
practical on a laptop.

The output rows match what `bench/evaluate_dataset.py` expects and include
checkpoint-level verdicts/confidence for calibration. All state (engine pid,
SQLite history, logs) is kept in an isolated temporary support directory by
default so running a benchmark does not pollute the user's VouchLens history.

Example:
    python3 bench/run_dataset_batch.py --model qwen3-vl-4b --parallel 2 \
        --out bench/results/predictions-qwen3-vl-4b.jsonl
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "bench" / "dataset" / "manifest.jsonl"
DEFAULT_CLI = ROOT / "target" / "release" / "vouchlens"
VERDICTS = ("pass", "fail", "uncertain")
VERDICT_EXIT = {"pass": 0, "fail": 1, "uncertain": 2}


def load_cases(path: pathlib.Path) -> list[dict]:
    cases = []
    with path.open(encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line:
                cases.append(json.loads(line))
    return cases


def select_cases(cases: list[dict], args: argparse.Namespace) -> list[dict]:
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
    return cases


def build_batch(cases: list[dict], model: str, parallel: int) -> dict:
    out = []
    for c in cases:
        out.append({
            "title": c["id"],
            "steps": c.get("steps", ""),
            "expectation": c["expectation"],
            "checkpoints": c.get("checkpoints") or [],
            "evidence": [
                {"path": str((ROOT / ev["path"]).resolve()), "note": ev.get("note", "")}
                for ev in c.get("evidence", [])
            ],
        })
    return {"parallel": parallel, "model": model, "source": "bench", "client": "bench", "cases": out}


def prediction_record(case: dict, item: dict, wall_sec: float) -> dict:
    run = item.get("run")
    base = {
        "id": case["id"],
        "expected": case["expected"],
        "app_type": case["app_type"],
        "evidence_type": case["evidence_type"],
        "failure_mode": case["failure_mode"],
        "elapsed_sec": round(wall_sec, 3),
    }
    if not run:
        return {**base, "returncode": None, "error": item.get("error") or "batch item failed"}
    verdict = run.get("overall")
    cps = []
    for cp in run.get("checkpoints") or []:
        raw = cp.get("rawConfidence", cp.get("raw_confidence"))
        if raw is None:
            raw = cp.get("confidence")
        cps.append({
            "verdict": cp.get("verdict"),
            "confidence": cp.get("confidence"),
            "rawConfidence": raw,
            "confidenceCalibrated": cp.get("confidenceCalibrated", cp.get("confidence_calibrated", False)),
            "reason": cp.get("reason"),
        })
    return {
        **base,
        "returncode": VERDICT_EXIT.get(verdict, 3),
        "verdict": verdict,
        "overall": verdict,
        "runId": run.get("id"),
        "durationSec": run.get("durationSec"),
        "confidence": cps[0]["confidence"] if cps else None,
        "rawConfidence": cps[0]["rawConfidence"] if cps else None,
        "checkpoints": cps,
        "crossValidation": run.get("crossValidation", run.get("cross_validation")),
    }


def write_records(out_path: pathlib.Path, cases: list[dict], records: dict[str, dict]) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    tmp = out_path.with_suffix(out_path.suffix + ".tmp")
    with tmp.open("w", encoding="utf-8") as f:
        for c in cases:
            rec = records.get(c["id"])
            if rec is not None:
                f.write(json.dumps(rec, ensure_ascii=False) + "\n")
    tmp.replace(out_path)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", default=str(MANIFEST))
    ap.add_argument("--model", default="qwen3-vl-4b")
    ap.add_argument("--cli", default=str(DEFAULT_CLI))
    ap.add_argument("--out", default=str(ROOT / "bench" / "results" / "predictions-qwen3-vl-4b.jsonl"))
    ap.add_argument("--parallel", type=int, default=2)
    ap.add_argument("--chunk-size", type=int, default=64)
    ap.add_argument("--only", default="")
    ap.add_argument("--app-type", default="")
    ap.add_argument("--evidence-type", default="")
    ap.add_argument("--failure-mode", default="")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--resume", action="store_true", help="keep valid existing predictions and only run missing cases")
    ap.add_argument("--timeout", type=int, default=3600, help="timeout per batch chunk in seconds")
    ap.add_argument("--work-dir", default="", help="isolated VouchLens support/log dir (default: temp dir)")
    ap.add_argument("--port", type=int, default=0, help="llama-server port for this isolated run (default: app default 11435)")
    ap.add_argument("--keep-work", action="store_true")
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()

    all_cases = load_cases(pathlib.Path(args.manifest))
    cases = select_cases(all_cases, args)
    if not cases:
        print("no cases selected", file=sys.stderr)
        return 2
    if not (1 <= args.parallel <= 4):
        print("--parallel must be 1..4", file=sys.stderr)
        return 2
    if not (1 <= args.chunk_size <= 128):
        print("--chunk-size must be 1..128", file=sys.stderr)
        return 2
    cli = pathlib.Path(args.cli)
    if args.dry_run:
        print(f"selected {len(cases)} cases in {-(-len(cases) // args.chunk_size)} chunk(s) "
              f"with parallel={args.parallel}; example case: {cases[0]['id']}")
        return 0
    if not cli.exists():
        print(f"vouchlens CLI not found: {cli}. Build with `cargo build --release --locked` first.", file=sys.stderr)
        return 2

    out_path = pathlib.Path(args.out)
    records: dict[str, dict] = {}
    if args.resume and out_path.exists():
        for line in out_path.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            try:
                rec = json.loads(line)
            except Exception:
                continue
            if rec.get("id") and rec.get("verdict") in VERDICTS:
                records[rec["id"]] = rec
    pending = [c for c in cases if c["id"] not in records]

    work_dir = pathlib.Path(args.work_dir) if args.work_dir else pathlib.Path(tempfile.mkdtemp(prefix="vouchlens-bench-"))
    support_dir = work_dir / "support"
    log_dir = work_dir / "logs"
    raw_dir = work_dir / "batches"
    for d in (support_dir, log_dir, raw_dir):
        d.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env["VOUCHLENS_SUPPORT_DIR"] = str(support_dir)
    env["VOUCHLENS_LOG_DIR"] = str(log_dir)
    env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:" + env.get("PATH", "")
    if args.port:
        (support_dir / "settings.json").write_text(json.dumps({"port": args.port}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    print(f"running {len(pending)}/{len(cases)} cases (model={args.model}, parallel={args.parallel}, "
          f"chunk={args.chunk_size}, work={work_dir}, port={args.port or 'default'})", flush=True)
    failures = 0
    for chunk_idx, start in enumerate(range(0, len(pending), args.chunk_size), 1):
        chunk = pending[start:start + args.chunk_size]
        batch_path = raw_dir / f"chunk-{chunk_idx:03d}-input.json"
        chunk_out = raw_dir / f"chunk-{chunk_idx:03d}-output.json"
        batch_path.write_text(json.dumps(build_batch(chunk, args.model, args.parallel), ensure_ascii=False), encoding="utf-8")
        cmd = [str(cli), "batch", "--file", str(batch_path), "--parallel", str(args.parallel),
               "--json", "--quiet", "--out", str(chunk_out)]
        print(f"[chunk {chunk_idx}] {len(chunk)} cases ({chunk[0]['id']} … {chunk[-1]['id']})", flush=True)
        started = time.time()
        try:
            proc = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=args.timeout)
        except subprocess.TimeoutExpired:
            print(f"[chunk {chunk_idx}] TIMEOUT after {args.timeout}s", file=sys.stderr, flush=True)
            failures += len(chunk)
            continue
        wall = time.time() - started
        (raw_dir / f"chunk-{chunk_idx:03d}-stderr.log").write_text(proc.stderr or "", encoding="utf-8")
        items_by_title: dict[str, dict] = {}
        if chunk_out.exists():
            try:
                result = json.loads(chunk_out.read_text(encoding="utf-8"))
                for item in result.get("items", []):
                    items_by_title[str(item.get("title"))] = item
            except Exception as e:
                print(f"[chunk {chunk_idx}] bad batch output: {e}", file=sys.stderr, flush=True)
        else:
            print(f"[chunk {chunk_idx}] no output file; exit={proc.returncode}; "
                  f"stderr tail={proc.stderr[-300:]}", file=sys.stderr, flush=True)
        ok = 0
        for c in chunk:
            item = items_by_title.get(c["id"])
            if item is None:
                rec = prediction_record(c, {"error": f"missing batch item; exit={proc.returncode}"}, wall / len(chunk))
            else:
                rec = prediction_record(c, item, wall / len(chunk))
            if rec.get("verdict") in VERDICTS:
                ok += 1
            else:
                failures += 1
                print(f"  ERROR {c['id']}: {rec.get('error')}", file=sys.stderr, flush=True)
            records[c["id"]] = rec
        write_records(out_path, cases, records)
        print(f"[chunk {chunk_idx}] {ok}/{len(chunk)} verdicts in {wall:.1f}s; total saved {len(records)}", flush=True)

    missing = [c["id"] for c in cases if records.get(c["id"], {}).get("verdict") not in VERDICTS]
    print(f"wrote {len(records)} predictions to {out_path}; invalid/missing {len(missing)}")
    if not args.keep_work and not args.work_dir:
        import shutil
        shutil.rmtree(work_dir, ignore_errors=True)
    return 0 if not missing else 1


if __name__ == "__main__":
    raise SystemExit(main())