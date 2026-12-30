#!/usr/bin/env python3
"""Inventory the labelled dataset, or score predictions and emit machine-readable metrics.

Inputs:
  - bench/dataset/manifest.jsonl (built by bench/build_dataset.py)
  - predictions: JSONL of {"id","verdict"|"overall","confidence","checkpoints"} or a JSON file
    from bench/run_dataset.py / bench/run_bench.py / an MCP batch export.

Examples:
    python3 bench/evaluate_dataset.py --inventory-only
    python3 bench/evaluate_dataset.py --predictions bench/results/predictions-qwen3-vl-4b.jsonl \
        --out bench/results/dataset-metrics-qwen3-vl-4b.json \
        --calibration-out bench/results/calibration-samples-qwen3-vl-4b.jsonl
    python3 bench/evaluate_dataset.py --self-test

Honesty rules:
  - `--self-test` metrics come from synthetic predictions and are marked as such; they are
    NOT model accuracy.
  - The script never invents predictions for missing case ids; missing ids are reported.
"""
from __future__ import annotations

import argparse
import datetime as dt
import json
import pathlib
from collections import Counter, defaultdict

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "bench" / "dataset" / "manifest.jsonl"
VERDICTS = ("pass", "fail", "uncertain")


def load_manifest(path: pathlib.Path = MANIFEST) -> list[dict]:
    cases = []
    with path.open(encoding="utf-8") as f:
        for i, line in enumerate(f, 1):
            line = line.strip()
            if not line:
                continue
            c = json.loads(line)
            c.setdefault("checkpoints", [c["expectation"]])
            c.setdefault("expected_checkpoints", [c["expected"]] * len(c["checkpoints"]))
            cases.append(c)
    return cases


def inventory(cases: list[dict]) -> dict:
    by_app = Counter(c["app_type"] for c in cases)
    by_evidence = Counter(c["evidence_type"] for c in cases)
    by_failure = Counter(c["failure_mode"] for c in cases)
    by_expected = Counter(c["expected"] for c in cases)
    by_cross = Counter((c["app_type"], c["evidence_type"]) for c in cases)
    evidence_paths = {e["path"] for c in cases for e in c["evidence"]}
    missing_assets = sorted(p for p in evidence_paths if not (ROOT / p).exists())
    dup_ids = sorted(k for k, v in Counter(c["id"] for c in cases).items() if v > 1)
    bad_verdicts = [c["id"] for c in cases if c["expected"] not in VERDICTS]
    empty_fields = [c["id"] for c in cases if not c.get("expectation") or not c.get("checkpoints")]
    total_bytes = sum((ROOT / p).stat().st_size for p in evidence_paths if (ROOT / p).exists())
    return {
        "schema": 1,
        "dataset": "bench/dataset/manifest.jsonl",
        "generated_by": "bench/build_dataset.py",
        "cases": len(cases),
        "checkpoints": sum(len(c["checkpoints"]) for c in cases),
        "unique_evidence_files": len(evidence_paths),
        "evidence_total_bytes": total_bytes,
        "by_expected": dict(sorted(by_expected.items())),
        "by_app_type": dict(sorted(by_app.items())),
        "by_evidence_type": dict(sorted(by_evidence.items())),
        "by_failure_mode": dict(sorted(by_failure.items())),
        "app_x_evidence_counts": {f"{a}|{e}": n for (a, e), n in sorted(by_cross.items())},
        "annotation_fields": {
            "id": "全局唯一用例 ID",
            "app_type": "应用类型（todo/login/dashboard/ecommerce/chat/settings/form/media/calendar/notes/audio）",
            "evidence_type": "证据类型（screenshot_full/screenshot_region/screenshot_blurred/audio_clip/screen_recording/multi_image）",
            "failure_mode": "考察的失败模式（none/missing_element/wrong_state/wrong_text/wrong_count/wrong_color/wrong_visibility/action_outcome/temporal_behavior/hover_state/backend_outcome/insufficient_evidence/unreadable_evidence/conflicting_evidence）",
            "expected": "人工标注的整体裁决：pass/fail/uncertain",
            "expected_checkpoints": "每个检查点的人工标注裁决（与 checkpoints 等长）",
            "evidence": "证据文件数组 [{path,note}]，路径相对于仓库根目录",
            "expectation/checkpoints/steps": "原样传给 VouchLens 的输入",
        },
        "integrity": {
            "duplicate_ids": dup_ids,
            "invalid_expected_verdicts": bad_verdicts,
            "empty_expectation_or_checkpoints": empty_fields,
            "missing_assets": missing_assets,
            "ok": not (dup_ids or bad_verdicts or empty_fields or missing_assets),
        },
    }


def load_predictions(path: pathlib.Path) -> dict[str, dict]:
    raw = path.read_text(encoding="utf-8").strip()
    if not raw:
        return {}
    if raw.startswith("["):
        items = json.loads(raw)
    elif raw.startswith("{"):
        try:
            obj = json.loads(raw)
            if isinstance(obj, dict) and "results" in obj:
                items = obj["results"]
            elif isinstance(obj, dict) and "predictions" in obj:
                items = obj["predictions"]
            else:
                items = [obj]
        except json.JSONDecodeError:
            # JSONL of objects
            items = [json.loads(line) for line in raw.splitlines() if line.strip()]
    else:
        items = [json.loads(line) for line in raw.splitlines() if line.strip()]
    out: dict[str, dict] = {}
    for item in items:
        cid = item.get("id") or item.get("case_id")
        if not cid:
            continue
        verdict = item.get("verdict") or item.get("overall") or item.get("predicted")
        cps = item.get("checkpoints") or []
        norm_cps = []
        for cp in cps:
            if isinstance(cp, dict):
                norm_cps.append({
                    "verdict": cp.get("verdict"),
                    "confidence": cp.get("confidence"),
                    "rawConfidence": cp.get("rawConfidence", cp.get("confidence")),
                })
        out[str(cid)] = {
            "verdict": verdict,
            "confidence": item.get("confidence"),
            "checkpoints": norm_cps,
            "raw": item,
        }
    return out


def ratio(num: float, den: float) -> float | None:
    return None if den == 0 else round(num / den, 6)


def binary_stats(confusion: dict, positive: str) -> dict:
    pos = positive
    tp = confusion[pos][pos]
    fp = sum(confusion[exp][pos] for exp in VERDICTS)
    fp -= tp
    fn = sum(confusion[pos][p] for p in VERDICTS) - tp
    tn = sum(sum(confusion[e][p] for p in VERDICTS) for e in VERDICTS if e != pos) - fp
    precision = ratio(tp, tp + fp)
    recall = ratio(tp, tp + fn)
    f1 = None if precision is None or recall is None or (precision + recall) == 0 else round(2 * precision * recall / (precision + recall), 6)
    return {
        "positive_class": positive,
        "tp": tp, "fp": fp, "fn": fn, "tn": tn,
        "precision": precision,
        "recall": recall,
        "f1": f1,
        "false_positive_rate": ratio(fp, fp + tn),
        "false_negative_rate": ratio(fn, fn + tp),
    }


def score_slice(rows: list[tuple[str, str]]) -> dict:
    """rows = [(expected, predicted)]"""
    confusion = {e: {p: 0 for p in VERDICTS} for e in VERDICTS}
    for e, p in rows:
        confusion[e][p] += 1
    total = len(rows)
    correct = sum(1 for e, p in rows if e == p)
    per_class = {}
    for v in VERDICTS:
        tp = confusion[v][v]
        support = sum(confusion[v][p] for p in VERDICTS)
        predicted = sum(confusion[e][v] for e in VERDICTS)
        fp = predicted - tp
        fn = support - tp
        per_class[v] = {
            "support": support,
            "predicted": predicted,
            "tp": tp, "fp": fp, "fn": fn,
            "precision": ratio(tp, tp + fp),
            "recall": ratio(tp, tp + fn),
            "f1": None if ratio(tp, tp + fp) is None or ratio(tp, tp + fn) is None or (ratio(tp, tp + fp) + ratio(tp, tp + fn)) == 0
                  else round(2 * ratio(tp, tp + fp) * ratio(tp, tp + fn) / (ratio(tp, tp + fp) + ratio(tp, tp + fn)), 6),
        }
    f1s = [per_class[v]["f1"] for v in VERDICTS if per_class[v]["f1"] is not None]
    return {
        "total": total,
        "correct": correct,
        "accuracy": ratio(correct, total),
        "abstention_rate": ratio(sum(1 for _, p in rows if p == "uncertain"), total),
        "coverage": ratio(sum(1 for _, p in rows if p != "uncertain"), total),
        "expected_counts": {v: sum(confusion[v].values()) for v in VERDICTS},
        "predicted_counts": {v: sum(confusion[e][v] for e in VERDICTS) for v in VERDICTS},
        "confusion_matrix": confusion,
        "per_class": per_class,
        "macro_f1_classes_with_support": ratio(sum(f1s), len(f1s)) if f1s else None,
        "binary": {v: binary_stats(confusion, v) for v in VERDICTS},
    }


def print_summary(metrics: dict) -> None:
    print(f"evaluated {metrics['matched']}/{metrics['dataset_cases']} predictions")
    print(f"overall_accuracy={metrics['overall_accuracy']}  uncertain_rate={metrics['abstention_rate']}")
    for v in VERDICTS:
        b = metrics["binary"][v]
        print(f"  {v:9s} support={b['tp'] + b['fn']:3d} precision={b['precision']} recall={b['recall']} "
              f"FPR={b['false_positive_rate']} FNR={b['false_negative_rate']}")
    if metrics.get("missing_prediction_ids"):
        print(f"missing predictions: {len(metrics['missing_prediction_ids'])}")
    if metrics.get("invalid_prediction_ids"):
        print(f"invalid verdicts: {len(metrics['invalid_prediction_ids'])}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", default=str(MANIFEST))
    ap.add_argument("--inventory-only", action="store_true")
    ap.add_argument("--inventory-out", default=str(ROOT / "bench" / "results" / "dataset-inventory.json"))
    ap.add_argument("--predictions", default="", help="predictions JSONL/JSON")
    ap.add_argument("--out", default="", help="metrics JSON output path")
    ap.add_argument("--calibration-out", default="", help="optional checkpoint/case calibration samples JSONL")
    ap.add_argument("--self-test", action="store_true", help="score synthetic predictions to self-check metric math (NOT model accuracy)")
    ap.add_argument("--source-label", default="", help="label stored in metrics['predictions_source']")
    args = ap.parse_args()

    cases = load_manifest(pathlib.Path(args.manifest))
    inv = inventory(cases)
    inv_path = pathlib.Path(args.inventory_out)
    inv_path.parent.mkdir(parents=True, exist_ok=True)
    inv_path.write_text(json.dumps(inv, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if args.inventory_only:
        print(f"inventory: {inv['cases']} cases, {inv['checkpoints']} checkpoints, "
              f"{inv['unique_evidence_files']} evidence files, integrity_ok={inv['integrity']['ok']}")
        print(f"wrote {inv_path}")
        return 0 if inv["integrity"]["ok"] else 1

    pred_source = args.predictions
    source_label = args.source_label
    synthetic = False
    predictions: dict[str, dict] = {}
    if args.self_test:
        synthetic = True
        source_label = "synthetic_self_test (NOT model accuracy)"
        checkpoints_out = []
        first_pass = next((c["id"] for c in cases if c["expected"] == "pass"), None)
        first_fail = next((c["id"] for c in cases if c["expected"] == "fail"), None)
        first_uncertain = next((c["id"] for c in cases if c["expected"] == "uncertain"), None)
        for c in cases:
            verdict = c["expected"]
            # Deterministically corrupt one prediction per expected class so every row/column is exercised.
            if c["id"] == first_pass:
                verdict = "fail"
            elif c["id"] == first_fail:
                verdict = "uncertain"
            elif c["id"] == first_uncertain:
                verdict = "pass"
            cps = []
            for j, cp in enumerate(c["checkpoints"]):
                cps.append({"verdict": verdict, "confidence": 0.8 if j == 0 else 0.65})
            predictions[c["id"]] = {"verdict": verdict, "confidence": 0.75, "checkpoints": cps, "raw": {}}
        default_out = ROOT / "bench" / "results" / "dataset-metrics-selftest.json"
        if not args.out:
            args.out = str(default_out)
        # never write calibration samples from synthetic predictions
        args.calibration_out = ""
    else:
        if not pred_source:
            ap.error("需要 --predictions 或 --self-test（或使用 --inventory-only）")
        predictions = load_predictions(pathlib.Path(pred_source))
        if not source_label:
            source_label = str(pred_source)

    missing = []
    invalid = []
    matched_rows: list[tuple[str, str]] = []
    slices = {"app_type": defaultdict(list), "evidence_type": defaultdict(list), "failure_mode": defaultdict(list)}
    calib_lines = []
    for c in cases:
        p = predictions.get(c["id"])
        if not p or p.get("verdict") not in VERDICTS:
            if p:
                invalid.append(c["id"])
            else:
                missing.append(c["id"])
            continue
        exp, pred = c["expected"], p["verdict"]
        matched_rows.append((exp, pred))
        for key in slices:
            slices[key][c[key]].append((exp, pred))
        if args.calibration_out and not synthetic:
            # Prefer checkpoint-level samples when the runner captured them.
            cps = p.get("checkpoints") or []
            exp_cps = c.get("expected_checkpoints") or [exp] * len(c["checkpoints"])
            if cps and len(cps) >= len(exp_cps):
                pred_cps = []
                for cp in cps[:len(exp_cps)]:
                    conf = cp.get("confidence")
                    if cp.get("rawConfidence") is not None:
                        conf = cp.get("rawConfidence")
                    pred_cps.append({"verdict": cp.get("verdict"), "confidence": conf})
                calib_lines.append(json.dumps({
                    "id": c["id"], "expected": exp, "predicted": pred,
                    "expectedCheckpoints": exp_cps[:len(pred_cps)],
                    "predictedCheckpoints": pred_cps,
                }, ensure_ascii=False))
            elif p.get("confidence") is not None:
                calib_lines.append(json.dumps({
                    "id": c["id"], "expected": exp, "predicted": pred,
                    "confidence": p["confidence"],
                }, ensure_ascii=False))

    core = score_slice(matched_rows)
    metrics = {
        "schema": 1,
        "generated_at": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"),
        "dataset": "bench/dataset/manifest.jsonl",
        "dataset_cases": len(cases),
        "matched": len(matched_rows),
        "missing_prediction_ids": missing,
        "invalid_prediction_ids": invalid,
        "predictions_source": source_label,
        "synthetic_self_test": synthetic,
        "not_model_accuracy": synthetic,
        **{k: v for k, v in core.items() if k not in ("per_class", "binary")},
        "overall_accuracy": core["accuracy"],
        "per_class": core["per_class"],
        "binary": core["binary"],
        "false_positive_rate_pass": core["binary"]["pass"]["false_positive_rate"],
        "false_negative_rate_pass": core["binary"]["pass"]["false_negative_rate"],
        "false_positive_rate_fail": core["binary"]["fail"]["false_positive_rate"],
        "false_negative_rate_fail": core["binary"]["fail"]["false_negative_rate"],
        "by_app_type": {k: score_slice(v) for k, v in sorted(slices["app_type"].items())},
        "by_evidence_type": {k: score_slice(v) for k, v in sorted(slices["evidence_type"].items())},
        "by_failure_mode": {k: score_slice(v) for k, v in sorted(slices["failure_mode"].items())},
        "calibration_samples_written": 0,
    }
    if args.calibration_out:
        cal_path = pathlib.Path(args.calibration_out)
        cal_path.parent.mkdir(parents=True, exist_ok=True)
        cal_path.write_text("\n".join(calib_lines) + ("\n" if calib_lines else ""), encoding="utf-8")
        metrics["calibration_samples_written"] = len(calib_lines)
        metrics["calibration_samples_path"] = str(cal_path)

    out_path = pathlib.Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(metrics, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print_summary(metrics)
    print(f"wrote {out_path}")
    return 0 if matched_rows else 2


if __name__ == "__main__":
    raise SystemExit(main())