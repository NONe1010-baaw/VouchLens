# VouchLens mini benchmark

A small, honest sanity benchmark for the judge itself: 9 labelled cases built from
VouchLens's own UI screenshots (`docs/截图-0.0.1-*.png`), covering all three verdicts:

- **pass** (3): things visibly present in the screenshot
- **fail** (3): expectations visibly contradicted by the screenshot
- **uncertain** (3): expectations a static screenshot cannot prove (click/authorization outcomes)

These are trivial cases by design — they catch prompt/verdict-parser regressions and
give a first signal, not a full accuracy claim. The evidence files are already in the
repo, so anyone can reproduce.

## Run

```bash
# build first (./build.sh) and make sure the chosen model is available
python3 bench/run_bench.py --model qwen3-vl-4b
# or a subset:
python3 bench/run_bench.py --model qwen3-vl-4b --only main-01,history-04
```

Results are written to `bench/results/<timestamp>-<model>.{json,md}` and contain the
runId, duration, verdict and reason for every case.

## Recorded results

| Model | Date | Overall | pass | fail | uncertain | File |
| --- | --- | --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 2026-12-30 | **7/9** | 4/4 | 1/3 | 2/2 | `results/20261230-120831-qwen3-vl-4b.md` |

### What the 2 misses were

- **main-02** (expected `fail`, got `uncertain`, confidence 0.30): asked whether a green
  "保存成功" banner is at the top of the main window. The model answered "未提供目标界面截图"
  — it behaved as if no image had been attached, even though the same screenshot worked
  in main-01. This looks like an occasional model-side inconsistency (or evidence
  handling glitch) rather than a prompt issue.
- **settings-08** (expected `fail`, got `pass`, confidence 0.98): asked whether the
  "AI 接入" tab is currently selected. It is **not** (the "模型与权限" tab is highlighted),
  so this is a **false pass** on a fine-grained UI state question — the exact kind of
  error a screenshot judge must not make.

Both misses are kept in the suite unchanged; they are useful regression targets.
Average run time on a warm `Qwen3-VL-4B` engine on a 16 GB M2: ~37 s per image case.

## Notes

- One judge run takes tens of seconds on a 16 GB M2 (engine warm, one model loaded), so
  the full 9-case run takes several minutes.
- `vouchlens run --image` resizes/copies evidence; nothing is uploaded.
- Before reporting numbers, check `bench/results/` for the exact run (model + timestamp).
