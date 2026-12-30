#!/usr/bin/env python3
"""Run the VouchLens labelled mini benchmark.

Usage:
    python3 bench/run_bench.py [--model qwen3-vl-4b] [--only main-01,history-04]
                               [--out bench/results]

Requires the repo to be built (`target/release/vouchlens`) and the engine/model to be
available locally. Each case is one `vouchlens run --json` invocation; results are
written to `<out>/<timestamp>-<model>.json` and a Markdown summary next to it.
"""
import argparse
import datetime as dt
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_CLI = ROOT / "target" / "release" / "vouchlens"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default="qwen3-vl-4b")
    ap.add_argument("--only", default="", help="comma separated case ids")
    ap.add_argument("--out", default=str(ROOT / "bench" / "results"))
    ap.add_argument("--cli", default=str(DEFAULT_CLI))
    args = ap.parse_args()

    spec = json.loads((ROOT / "bench" / "cases.json").read_text(encoding="utf-8"))
    cases = spec["cases"]
    if args.only:
        wanted = {s.strip() for s in args.only.split(",") if s.strip()}
        cases = [c for c in cases if c["id"] in wanted]

    cli = pathlib.Path(args.cli)
    if not cli.exists():
        print(f"vouchlens CLI not found: {cli}. Run `cargo build --release --locked` (or ./build.sh) first.", file=sys.stderr)
        return 2

    work_dir = pathlib.Path(tempfile.mkdtemp(prefix="vouchlens-bench9-"))
    support_dir = work_dir / "support"
    log_dir = work_dir / "logs"
    support_dir.mkdir(parents=True, exist_ok=True)
    log_dir.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env["VOUCHLENS_SUPPORT_DIR"] = str(support_dir)
    env["VOUCHLENS_LOG_DIR"] = str(log_dir)
    env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:" + env.get("PATH", "")

    results = []
    for c in cases:
        image = ROOT / c["image"]
        if not image.exists():
            print(f"skip {c['id']}: missing image {image}", file=sys.stderr)
            continue
        cmd = [str(cli), "run", "--model", args.model, "--title", f"bench:{c['id']}",
               "--expect", c["expectation"], "--image", str(image), "--json"]
        print(f"▸ {c['id']} ({c['expected']}) …", flush=True)
        proc = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=900)
        entry = {
            "id": c["id"],
            "expected": c["expected"],
            "image": c["image"],
            "expectation": c["expectation"],
            "note": c.get("note", ""),
            "returncode": proc.returncode,
        }
        # Verdict exit codes are 0=pass / 1=fail / 2=uncertain; all three are valid runs.
        if proc.returncode in (0, 1, 2) and proc.stdout.strip():
            try:
                data = json.loads(proc.stdout)
                entry.update({
                    "overall": data.get("overall"),
                    "runId": data.get("id"),
                    "durationSec": round(float(data.get("durationSec") or 0), 1),
                    "checkpoints": [
                        {"verdict": cp.get("verdict"), "confidence": cp.get("confidence"),
                         "reason": cp.get("reason")}
                        for cp in data.get("checkpoints", [])
                    ],
                })
                entry["correct"] = entry["overall"] == c["expected"]
            except json.JSONDecodeError as e:
                entry["error"] = f"bad JSON: {e}"
                entry["correct"] = False
        else:
            entry["error"] = (proc.stderr or proc.stdout or "no output").strip()[-400:]
            entry["correct"] = False
        print(f"  → got {entry.get('overall', 'ERROR')} in {entry.get('durationSec', '?')}s "
              f"{'✓' if entry.get('correct') else '✗'}", flush=True)
        results.append(entry)

    out_dir = pathlib.Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S")
    json_path = out_dir / f"{stamp}-{args.model}.json"
    json_path.write_text(json.dumps({"model": args.model, "results": results}, ensure_ascii=False, indent=2),
                         encoding="utf-8")

    total = len(results)
    correct = sum(1 for r in results if r.get("correct"))
    by_label: dict[str, list[bool]] = {}
    for r in results:
        by_label.setdefault(r["expected"], []).append(bool(r.get("correct")))

    lines = [
        f"# VouchLens benchmark — `{args.model}` — {stamp}",
        "",
        f"Overall: **{correct}/{total}** exact-verdict matches"
        + ("".join(f" · {k}: {sum(v)}/{len(v)}" for k, v in sorted(by_label.items()))),
        "",
        "| Case | Expected | Got | Correct | Time (s) | Reason |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for r in results:
        reason = ""
        if r.get("checkpoints"):
            reason = (r["checkpoints"][0].get("reason") or "").replace("|", "/").replace("\n", " ")
        lines.append(f"| {r['id']} | {r['expected']} | {r.get('overall', 'ERROR')} | "
                     f"{'✓' if r.get('correct') else '✗'} | {r.get('durationSec', '')} | {reason[:80]} |")
    md_path = out_dir / f"{stamp}-{args.model}.md"
    md_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    shutil.rmtree(work_dir, ignore_errors=True)

    print(f"\n{correct}/{total} exact matches. Wrote {json_path} and {md_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())