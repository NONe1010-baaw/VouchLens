# VouchLens benchmark

本目录包含两层基准：

1. **9 例真实 UI sanity benchmark**（`bench/cases.json`）— 用 VouchLens 自己的 0.2.x 截图，覆盖 pass/fail/uncertain 三种裁决，用于抓提示词与裁决解析回归。
2. **354 例可复现标注数据集**（`bench/dataset/manifest.jsonl`）— 按应用类型 / 证据类型 / 失败模式分类，带逐检查点人工标注，用于计算误报率、漏报率与后续置信度校准。

> 当前机器受 **1.8GB 内存预算** 限制，无法启动 4B 视觉模型，因此 354 例数据集 **尚未用真实模型跑过**；仓库只提供可复现工具、数据集与指标计算的合成自检（`synthetic_self_test=true`，不是模型准确率）。未校准前不宣称任何准确率数字。

## 1. 九例 sanity benchmark

```bash
python3 bench/run_bench.py --model qwen3-vl-4b
python3 bench/run_bench.py --model qwen3-vl-4b --only main-01,history-04
```

结果写入 `bench/results/<timestamp>-<model>.{json,md}`。

| Model | Date | Build | Overall | pass | fail | uncertain | File |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 2026-12-30 | 0.2.1 screenshots | **8/9** | 4/4 | 2/3 | 2/2 | `results/20261230-140216-qwen3-vl-4b.md` |

0.2.2 截图刷新后未重跑（见上）。历史 miss：main-02 期望 fail 但模型输出 uncertain。

## 2. 354 例标注数据集

### 构成

- **应用类型（11）**：`todo`、`login`、`dashboard`、`ecommerce`、`chat`、`settings`、`form`、`media`、`calendar`、`notes`、`audio`
- **证据类型（6）**：`screenshot_full`（260）、`screenshot_region`（40）、`screenshot_blurred`（20）、`audio_clip`（8）、`screen_recording`（10）、`multi_image`（16）
- **失败模式（14）**：`none`、`missing_element`、`wrong_state`、`wrong_text`、`wrong_count`、`wrong_color`、`wrong_visibility`、`action_outcome`、`temporal_behavior`、`hover_state`、`backend_outcome`、`insufficient_evidence`、`unreadable_evidence`、`conflicting_evidence`
- **标注分布**：pass 132 / fail 119 / uncertain 103；共 374 个检查点；54 个证据文件（约 1.2 MB）。
- 合成方式：Pillow 确定性绘制模拟 UI 截图，标准库 `wave` 合成提示音/静音 WAV，`ffmpeg` 由静态 UI 合成 1.2 秒 MP4；**不使用生成模型**。

清单盘点（机器可读）：`bench/results/dataset-inventory.json`。

### 标注格式（`bench/dataset/manifest.jsonl`，一行一个用例）

| 字段 | 说明 |
| --- | --- |
| `id` | 全局唯一用例 ID（如 `todo-01`、`audio-beep-01`） |
| `app_type` | 应用类型 |
| `evidence_type` | 证据类型 |
| `failure_mode` | 考察的失败模式（`none` 表示期望为真的正向用例） |
| `title` / `steps` / `expectation` | 原样传给 VouchLens 的标题、步骤、期望结果 |
| `checkpoints` | 传给 VouchLens 的检查点列表（最多 12 个） |
| `expected` | 人工标注的**整体**裁决：`pass` / `fail` / `uncertain` |
| `expected_checkpoints` | 与 `checkpoints` 等长的逐检查点人工裁决 |
| `evidence` | `[{path, note}]`，路径相对仓库根目录 |

标注规则：`pass` = 证据明确支持期望；`fail` = 证据明确否定期望；`uncertain` = 截图/裁剪/模糊/多证据冲突/静态图无法证明行为（点击、动画、后端结果）时诚实标为 uncertain，不得强行二值化。

### 复现命令

```bash
# 仅重建数据与资产（确定性）
python3 bench/build_dataset.py
python3 bench/evaluate_dataset.py --inventory-only

# 检查指标计算（合成预测，NOT 模型准确率）
python3 bench/evaluate_dataset.py --self-test
# 生成 bench/results/dataset-metrics-selftest.json

# 有模型与 release CLI 后实际跑数据集（可过滤/续跑）
cargo build --release --locked
python3 bench/run_dataset.py --model qwen3-vl-4b \
  --out bench/results/predictions-qwen3-vl-4b.jsonl
python3 bench/run_dataset.py --model qwen3-vl-4b --evidence-type screenshot_full --resume \
  --out bench/results/predictions-qwen3-vl-4b.jsonl

# 计算误报率/漏报率等机器可读指标，并导出校准样本
python3 bench/evaluate_dataset.py \
  --predictions bench/results/predictions-qwen3-vl-4b.jsonl \
  --out bench/results/dataset-metrics-qwen3-vl-4b.json \
  --calibration-out bench/results/calibration-samples-qwen3-vl-4b.jsonl

# 用标注样本拟合置信度校准表（PAVA 保序回归）
./target/release/vouchlens calibrate \
  --input bench/results/calibration-samples-qwen3-vl-4b.jsonl \
  --output bench/calibration-qwen3-vl-4b.json \
  --report bench/results/calibration-report-qwen3-vl-4b.json --bins 10
```

### 指标定义（`bench/evaluate_dataset.py` 输出）

- `confusion_matrix[expected][predicted]`：三类混淆矩阵（pass/fail/uncertain）。
- 每个类别作为正类分别计算 `tp/fp/fn/tn`、`precision`、`recall`、`f1`、`false_positive_rate = fp/(fp+tn)`、`false_negative_rate = fn/(fn+tp)`；顶层 `false_positive_rate_pass` 等为简要字段。
- `overall_accuracy`：三分类完全一致率；`abstention_rate`：预测为 uncertain 的比例；`coverage = 1 - abstention_rate`。
- `by_app_type` / `by_evidence_type` / `by_failure_mode`：各切片独立混淆矩阵与误报/漏报率。
- 缺失或非法预测不会补造，记录在 `missing_prediction_ids` / `invalid_prediction_ids`。
- `--self-test` 的 JSON 带 `synthetic_self_test: true` 与 `not_model_accuracy: true`。

### 置信度校准

- 输入格式（JSONL 或 JSON 数组）：逐用例 `{ "expected":"pass|fail|uncertain", "predicted":"...", "confidence":0.0-1.0 }`，或逐检查点 `{ "expectedCheckpoints":[...], "predictedCheckpoints":[{"verdict":"...","confidence":...}] }`。
- `vouchlens calibrate` 使用 PAVA 保序回归拟合并输出分段线性校准表；`--report` 输出分箱可靠性与 ECE（`ece_after_in_sample` 仅是拟合内结果，必须用未参与拟合的评估集复验）。
- 运行时在设置里填 `calibrationFile`（或 CLI `--calibration`、MCP/设置 `calibrationFile`）；启用后检查点带 `rawConfidence`、`confidence`（校准后）与 `confidenceCalibrated=true`，未启用保持原值且 `confidenceCalibrated=false`。
- 合成夹具 `bench/fixtures/calibration-selftest.jsonl` 仅用于验证工具链，不是模型数据。

### 裁决一致性

```bash
./target/release/vouchlens consistency --model qwen3-vl-4b --expect "..." \
  --image shot.png --repeat 3 --min-agreement 0.8 --json --out consistency.json
```

输出整体一致率、每个检查点的判定分布、一致率、熵（bit）、不稳定检查点索引与 runId 列表；重复次数 2–10。也可通过 MCP `vouchlens_consistency` 或传入已有 `runIds` 只做分析。一致性指标用于公开稳定性，不替代准确率。

### 批量裁决

- CLI：`vouchlens batch --file batch.json [--parallel 1-4] --json --out result.json`，退出码聚合：有错误 3，否则有 fail 1，否则有 uncertain 2，否则 0。
- MCP：`vouchlens_judge_batch`（每批最多 128 例，每例最多 12 检查点；`parallel` 默认 1，最大 4；`parallel>1` 时整批必须同模型；MCP 仍受一次批量独占限制）。
- 批量输入 JSON 格式：`{"parallel":1,"model":"qwen3-vl-4b","validation":{...},"cases":[{"title":"...","steps":"...","expectation":"...","checkpoints":["..."],"evidence":[{"path":"/abs/shot.png","note":"..."}]}]}`。
- 多模型交叉验证：`validation.mode` 取 `off` / `require_all` / `escalate_on_disagreement`；`models` 为投票模型数组，`escalationModel` 为分歧升级模型。`require_all` 规则：所有检查点全 pass 才 pass，任一 fail 则 fail，其余 uncertain；分歧不会被藏成二值。
- 实现细节：并行只在线程池里同步执行，不引入异步运行时；`EngineManager` 给 llama-server 传 `--parallel <slots>`；默认槽位 1 以守内存预算。

### 限制

- 本数据集是用确定性合成证据构建的第一个 300+ 例版本，合成 UI 与真实应用截图仍有分布差异；后续应加入真实应用截图与更多失败模式。
- 未跑真实模型前，仓库不包含任何模型在该数据集上的准确率、误报率或漏报率数字。
