# VouchLens mini benchmark

A small, honest sanity benchmark for the judge itself: 9 labelled cases built from
VouchLens 0.2.2's own UI screenshots (`docs/截图-0.2-*.png`), covering all three verdicts:

- **pass** (4): things visibly present in the screenshot
- **fail** (3): expectations visibly contradicted by the screenshot
- **uncertain** (2): expectations a static screenshot cannot prove (click/clear/authorization outcomes)

These are trivial cases by design — they catch prompt/verdict-parser regressions and
give a first signal, not a full accuracy claim. The evidence files are already in the
repo, so anyone can reproduce.

## Run

```bash
# build first (cargo build --release --locked or ./build.sh) and make sure the chosen model is available
python3 bench/run_bench.py --model qwen3-vl-4b
# or a subset:
python3 bench/run_bench.py --model qwen3-vl-4b --only main-01,history-04
```

Results are written to `bench/results/<timestamp>-<model>.{json,md}` and contain the
runId, duration, verdict and reason for every case.

## Recorded results

| Model | Date | Build | Overall | pass | fail | uncertain | File |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 2026-12-30 | 0.2.1 screenshots | **8/9** | 4/4 | 2/3 | 2/2 | `results/20261230-140216-qwen3-vl-4b.md` |

> The 0.2.2 screenshot refresh only changes the footer version and demo history record; the
> recorded 8/9 run above was on the pre-refresh images and has not been re-run yet
> (running the 4B vision model needs more memory than the 1.8 GB budget currently allowed).

### What the miss was

- **main-02** (expected `fail`, got `uncertain`, confidence 0.30): asked whether a green
  "保存成功" banner is at the top of the main window. The model answered "未提供目标界面截图"
  — it behaved as if no image had been attached, even though the same screenshot worked
  in main-01. This is the same occasional model-side inconsistency seen in the previous
  0.0.x screenshot run rather than a prompt issue; the case is kept unchanged as a
  regression target.

Average run time on a warm `Qwen3-VL-4B` engine on a 16 GB M2: ~13–17 s per image case.

## Notes

- `vouchlens run --image` resizes/copies evidence; nothing is uploaded.
- Before reporting numbers, check `bench/results/` for the exact run (model + timestamp).
