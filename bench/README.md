# VouchLens benchmark

本目录包含两层基准：

1. **9 例真实 UI sanity benchmark**（`bench/cases.json`）— 用 VouchLens 自己的 0.3.0 截图（`docs/截图-0.3-*.png`），覆盖 pass/fail/uncertain 三种裁决，用于抓提示词与裁决解析回归。
2. **354 例可复现标注数据集**（`bench/dataset/manifest.jsonl`）— 按应用类型 / 证据类型 / 失败模式分类，带逐检查点人工标注，用于计算误报率、漏报率与后续置信度校准。

> 已在本机用真实 `qwen3-vl-4b` 跑完全部 354 例（完全本地离线，预测来源 `bench/results/predictions-qwen3-vl-4b.jsonl`），并生成真实指标、70/30 留出集校准、一致性与多模型交叉验证结果。**注意：数据集是确定性合成证据，以下数字只描述该数据集与 `qwen3-vl-4b`，不是真实应用上的普遍准确率保证。**

## 1. 九例 sanity benchmark

```bash
python3 bench/run_bench.py --model qwen3-vl-4b
python3 bench/run_bench.py --model qwen3-vl-4b --only main-01,history-04
```

结果写入 `bench/results/<timestamp>-<model>.{json,md}`。

| Model | Date | Build | Overall | pass | fail | uncertain | File |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 2026-12-30 | 0.2.2 screenshots | **8/9** | 4/4 | 2/3 | 2/2 | `results/20261230-165322-qwen3-vl-4b.md` |
| `qwen3-vl-4b` | 2026-12-30 | 0.2.1 screenshots（历史） | **8/9** | 4/4 | 2/3 | 2/2 | `results/20261230-140216-qwen3-vl-4b.md` |

0.2.2 截图刷新后已用真实模型重跑（20261230-165322，单例耗时 48.0–81.8 秒，当时机器还在并发跑 354 例数据集）。两次运行唯一未命中都是 main-02：期望 fail，模型输出 uncertain。

**0.3.0 截图替换说明**：`bench/cases.json` 的图片与对应预期/说明已改为 0.3.0 界面截图（`docs/截图-0.3-*.png`，旧的 0.2.2 截图已删除）。上表结果均在 0.2.2 截图上测得，仅作历史记录保留；0.3.0 截图上的重跑尚未执行。

## 2. 354 例标注数据集

### 构成

- **应用类型（11）**：`todo`、`login`、`dashboard`、`ecommerce`、`chat`、`settings`、`form`、`media`、`calendar`、`notes`、`audio`
- **证据类型（6）**：`screenshot_full`（260）、`screenshot_region`（40）、`screenshot_blurred`（20）、`audio_clip`（8）、`screen_recording`（10）、`multi_image`（16）
- **失败模式（14）**：`none`、`missing_element`、`wrong_state`、`wrong_text`、`wrong_count`、`wrong_color`、`wrong_visibility`、`action_outcome`、`temporal_behavior`、`hover_state`、`backend_outcome`、`insufficient_evidence`、`unreadable_evidence`、`conflicting_evidence`
- **标注分布**：pass 132 / fail 121 / uncertain 101；共 374 个检查点；54 个证据文件（约 1.2 MB）。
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

# 70/30 分层留出集校准（默认 seed 20261230）：ECE/Brier 的前后对比看这里，不看拟合内 ECE
python3 bench/calibrate_holdout.py \
  --samples bench/results/calibration-samples-qwen3-vl-4b.jsonl \
  --out bench/results/calibration-holdout-qwen3-vl-4b.json

# 断点续跑、分片并行（chunk=5 落盘；单机需先起一个 qwen3-vl-4b llama-server，如端口 11435）
python3 bench/run_dataset_batch.py --model qwen3-vl-4b --parallel 1 --chunk-size 5 \
  --port 11435 --out bench/results/predictions-qwen3-vl-4b.jsonl --resume
```

### 真实 354 例结果（`qwen3-vl-4b`，2026-12-30，完全本地离线）

- **完整性**：354/354 例有合法预测，`missing_prediction_ids=[]`、`invalid_prediction_ids=[]`；无云端 API 调用，无生成模型参与证据构造。
- **总体**：三分类一致率 **0.7401**（262/354）；弃权率 0.0621（22 条 uncertain）；覆盖率 0.9379；macro-F1 0.6672（按有支持类）。
- **逐类**：

| 类别 | support | precision | recall | F1 |
| --- | ---: | ---: | ---: | ---: |
| pass | 132 | 0.8247 | 0.9621 | 0.8881 |
| fail | 121 | 0.6348 | 0.9339 | 0.7559 |
| uncertain | 101 | 1.0000 | 0.2178 | 0.3577 |

- **混淆矩阵（expected → predicted）**：

| expected \ predicted | pass | fail | uncertain |
| --- | ---: | ---: | ---: |
| pass | 127 | 5 | 0 |
| fail | 8 | 113 | 0 |
| uncertain | 19 | 60 | 22 |

- **按证据类型（accuracy / abstention）**：`screenshot_full` 260 例 0.812 / 0.038；`screenshot_region` 40 例 0.500 / 0.000；`screenshot_blurred` 20 例 0.550 / 0.550；`audio_clip` 8 例 0.500 / 0.000；`screen_recording` 10 例 0.800 / 0.100；`multi_image` 16 例 0.500 / 0.000。
- **按失败模式**：`none` 0.962（127/132）；`missing_element` 0.969；`wrong_text` / `wrong_color` / `wrong_state` / `wrong_visibility` 均 1.000；`wrong_count` 0.767；`unreadable_evidence` 0.550；`conflicting_evidence` 0.500；`action_outcome` 0.385；`hover_state` 0.100；`temporal_behavior` 0.091；`backend_outcome` 0.000；`insufficient_evidence` 0.000。主要错误是把「静态证据无法证明行为/后端结果」的 uncertain 期望判成 fail（60 例）或 pass（19 例）。
- **机器可读文件**：`bench/results/dataset-metrics-qwen3-vl-4b.json`、`bench/results/predictions-qwen3-vl-4b.jsonl`、`bench/results/calibration-samples-qwen3-vl-4b.jsonl`。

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
- **真实留出集校准结果**（`bench/results/calibration-holdout-qwen3-vl-4b.json`）：按 `expected` 分层、以 `sha256(seed:id)` 70/30 切分（seed 20261230），训练 248 例 / 261 个检查点样本，留出 106 例 / 113 个检查点样本。留出集 ECE 0.2141 → **0.0634**，Brier 0.2221 → **0.1551**，平均置信度 0.9132 → 0.7584（留出集经验准确率 0.7611）。拟合内报告（`calibration-report-qwen3-vl-4b.json`）的 `ece_after_in_sample=0.0343` 只是拟合内数字，不当作泛化指标。
- 校准表：`bench/calibration-qwen3-vl-4b.json`。已用单例 CLI `vouchlens run --calibration bench/calibration-qwen3-vl-4b.json` 实测：判定通过、检查点置信度显示 `0.91（已校准）`，原始置信度保留在 JSON 的 `raw_confidence`，证明校准路径在真实运行中生效。

### 裁决一致性

```bash
./target/release/vouchlens consistency --model qwen3-vl-4b --expect "..." \
  --image shot.png --repeat 3 --min-agreement 0.8 --json --out consistency.json
```

输出整体一致率、每个检查点的判定分布、一致率、熵（bit）、不稳定检查点索引与 runId 列表；重复次数 2–10。也可通过 MCP `vouchlens_consistency` 或传入已有 `runIds` 只做分析。一致性指标用于公开稳定性，不替代准确率。

**真实一致性结果**（`bench/results/consistency-*.json`，每个用例 repeat=3，隔离 support/log 目录）：

| 用例 | expected | 实际分布 | 一致率 | 检查点最小一致率 | 熵（bit） | 说明 |
| --- | --- | --- | ---: | ---: | ---: | --- |
| `todo-02` | pass | pass×3 | 1.0 | 1.0 | 0 | 正确且稳定 |
| `todo-07` | fail | fail×3 | 1.0 | 1.0 | 0 | 正确且稳定 |
| `todo-12` | uncertain | fail×3 | 1.0 | 1.0 | 0 | **稳定但错误**：三次都二值化为 fail，说明低方差≠正确 |

**真实多模型交叉验证冒烟**（`bench/results/crossvalidation-*.json`，模型串行加载以控制内存）：

| 用例 | 策略 | 各模型判定 | 最终 overall | 是否升级 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `todo-02` | `require_all` (`qwen3-vl-4b`,`lfm3-omni-2b`) | pass / uncertain | uncertain | 否 | 投票不一致，输出 uncertain，退出码 2 |
| `todo-07` | `require_all` (`qwen3-vl-4b`,`lfm3-omni-2b`) | fail / uncertain | fail | 否 | 任一 fail 即 fail，退出码 1 |
| `todo-12` | `escalate_on_disagreement`（升级 `qwen3.5-4b`） | fail / uncertain / pass | pass | 是 | 分歧升级后取 `qwen3.5-4b` 的 pass，退出码 0；expected uncertain，属于真实误判 |

> 多模型结果只说明交叉验证调用链真实可用；`lfm3-omni-2b` 在三条里都给了 uncertain，样本仅 3 条，不足以评价各模型准确率。

### 批量裁决

- CLI：`vouchlens batch --file batch.json [--parallel 1-4] --json --out result.json`，退出码聚合：有错误 3，否则有 fail 1，否则有 uncertain 2，否则 0。
- MCP：`vouchlens_judge_batch`（每批最多 128 例，每例最多 12 检查点；`parallel` 默认 1，最大 4；`parallel>1` 时整批必须同模型；MCP 仍受一次批量独占限制）。
- 批量输入 JSON 格式：`{"parallel":1,"model":"qwen3-vl-4b","validation":{...},"cases":[{"title":"...","steps":"...","expectation":"...","checkpoints":["..."],"evidence":[{"path":"/abs/shot.png","note":"..."}]}]}`。
- 多模型交叉验证：`validation.mode` 取 `off` / `require_all` / `escalate_on_disagreement`；`models` 为投票模型数组，`escalationModel` 为分歧升级模型。`require_all` 规则：所有检查点全 pass 才 pass，任一 fail 则 fail，其余 uncertain；分歧不会被藏成二值。
- 实现细节：并行只在线程池里同步执行，不引入异步运行时；`EngineManager` 给 llama-server 传 `--parallel <slots>`；默认槽位 1 以守内存预算。

### 限制

- 本数据集是用确定性合成证据构建的第一个 300+ 例版本，合成 UI 与真实应用截图仍有分布差异；以下真实结果**不能外推为真实应用上的准确率保证**。
- **uncertain 召回低**：101 条 expected uncertain 只识别对 22 条（21.8%），60 条被判 fail、19 条被判 pass；`backend_outcome`、`insufficient_evidence`、`temporal_behavior`、`hover_state` 等需要时序/交互/后端信息的断言经常被过度二值化为 fail/pass。
- **音频依赖转写**：`audio_clip` 8 条一致率 0.500；本机 `whisper-cli` 把提示音/静音转为文本（如 `audio-beep-01` 被转写为 “Bye.” 后判 fail），不能真正「听」音调内容；需要原生音频模型时请使用 `lfm3-omni-2b`。
- **留出集样本小**：106 例 / 113 个检查点，单一 seed；ECE/Brier 只是这一划分上的结果，不是跨数据集的校准保证。
- **一致性样本少**：3 类各 1 例、每例 3 次；`todo-12` 表现为零方差但稳定错判，说明一致性不能替代正确率。
- 交叉验证冒烟仅 3 例，`lfm3-omni-2b` 三次均为 uncertain；不能据此宣称模型间一致性或融合收益。
- 真实预测使用本机 `qwen3-vl-4b`（Qwen3-VL-4B-Instruct Q4_K_M + F16 mmproj）与 release CLI；未引入云 API，未把临时 work 目录和用户个人记录提交入库。
