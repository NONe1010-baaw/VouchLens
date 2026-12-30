# VouchLens

<img src="assets/banner.svg" alt="VouchLens — 面向 AI 软件的本机离线验收判定器" width="100%">

[![CI](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml/badge.svg)](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml)
![macOS 14+](https://img.shields.io/badge/macOS-14%2B-111827?logo=apple&logoColor=white)
![Swift 6](https://img.shields.io/badge/Swift-6-F05138?logo=swift&logoColor=white)
![MCP server](https://img.shields.io/badge/MCP-server-0f766e)
![基准 7/9](https://img.shields.io/badge/mini--benchmark-7%2F9-0ea5e9)
![License MITNC-1.0](https://img.shields.io/badge/license-MITNC--1.0-6b7280)

**面向 AI 软件的本机离线视觉验收判定器。** 给 VouchLens 一个期望结果加上证据（截图 / 录音 / 录屏），本机 ≤4B 多模态模型逐检查点给出 **通过 / 不通过 / 存疑** 的判定、理由、置信度与书面报告；内置 **MCP 服务器**，任何支持 MCP 的 AI 客户端都能把它当工具调用。

[English](README.md) · [更新记录](CHANGELOG.md) · [MCP 操作协议](docs/VouchLens-MCP操作协议.md) · [MCP 英文参考](docs/mcp-protocol.en.md) · [基准评测](bench/README.md)

![VouchLens 主窗口（v0.0.1 界面）](docs/截图-0.0.1-主窗口.png)

<sub>界面截图来自 v0.0.1；图里的权限提示横幅在 v0.0.2 已移除。</sub>

## 为什么做这个

代码智能体能飞快地写代码、重构代码，但它们仍然没法可靠地「看见」结果到底对不对。传统断言测的是 DOM 节点和日志，不是用户看到的界面。VouchLens 补的就是这一段：

- **完全在本机跑。** 不需要 API Key，不上传素材，无遥测——模型走本机 `llama-server`（默认 `Qwen3-VL-4B`）。
- **要证据，不只是结论。** 每次判定都有 `runId`、逐检查点理由、`report.md` 和复制归档的证据文件，事后可查。
- **为 Agent 而做。** 严格的 MCP 服务器（9 个工具 + 只读资源），stdlib 桥或本机 HTTP，每次启动随机生成令牌。
- **对不确定诚实。** 三种判定：`通过`、`不通过`、`存疑`（含证据不足）。

## 和其他工具怎么配合

VouchLens 不点鼠标、不敲键盘、不驱动你的应用。它是流程末端那个**独立的判定员**：Agent 或人先采集证据，VouchLens 把证据变成带理由、可归档、可复查的判定结论。

| | 主要做什么 | 需要应用的 DOM 或代码吗 | 能离线跑吗 | 产出 |
| --- | --- | --- | --- | --- |
| **VouchLens** | 判定已采集的证据 | 不需要，只读文件 | 能，本机 ≤4B 模型 | `通过` / `不通过` / `存疑`、理由、置信度、报告、MCP 工具 |
| [Midscene.js](https://github.com/web-infra-dev/midscene) | 用 VLM 驱动并断言网页 / 应用界面 | 在 UI 层工作，需要其桥接 | 需要 VLM（本地或云端） | 自动化步骤与断言 |
| Playwright / Selenium | 脚本化浏览器操作与 DOM 断言 | 需要 | 能 | 测试结果与追踪 |
| Computer-use Agent | 端到端操作界面 | 不需要 | 取决于所用模型 | 操作动作与截图 |

典型闭环：Agent 改完代码 → 截图或录下操作流程 → 通过 MCP 调 `vouchlens_judge` → 读出 `通过` / `不通过` / `存疑` 和逐检查点理由 → 按不通过的检查点修。它和自动化工具是搭配关系，不是替代关系。

## 能力

- **带理由的判定**：每个检查点带判定、理由、依据与置信度；任一检查点不通过 → 总判定不通过，全部通过 → 通过，其余 → 存疑。
- **图片 / 音频 / 视频**：图片按可配置长边缩放；视频走抽帧，或对支持的模型（LFM3-Omni-2B，≤20 秒）原生直喂（含声音）；模型不能直听音频时可用 `whisper-cli` 转写。
- **模型管理**：模型清单在 [`Resources/model_link.json`](Resources/model_link.json) 里写清字节数与 SHA-256；启动时自检，缺失可一键下载，支持断点续传与多源回退（豆包 CDN → ModelScope → HuggingFace）。
- **人和 Agent 同一个库**：界面手动跑的和 MCP 跑的判定进同一个 SQLite 库、同一个记录页（AI 触发的带 `AI` 徽标）。
- **零系统权限要求**：VouchLens 自己不做录屏、不占麦克风，只读你传进来的证据文件。
- **零第三方依赖**：纯 Swift/Foundation/SwiftUI/AppKit/SQLite；macOS 14+，Apple Silicon。

| 结果与记录 | 设置 |
| --- | --- |
| ![记录页](docs/截图-0.0.1-记录页.png) | ![设置](docs/截图-0.0.1-设置-模型与权限.png) |

## 环境要求

- macOS 14+，Apple Silicon（Swift 6 工具链，`swift-tools-version:6.0`）
- [`llama-server`](https://github.com/ggml-org/llama.cpp)：`brew install llama.cpp`
- `ffmpeg`（含 `ffprobe`）：`brew install ffmpeg`
- 可选：`whisper-cli` + ggml Whisper 模型（音频转写）：`brew install whisper-cpp`

VouchLens 会按名字在 `PATH`、`~/LocalEngines`、`/opt/homebrew/bin`、`/usr/local/bin`、`/opt/local/bin` 里自动查找 `llama-server`、`ffmpeg`、`whisper-cli`；也可以在 **设置 › 高级** 填绝对路径。

## 快速开始

```bash
git clone https://github.com/NONe1010-baaw/VouchLens.git
cd VouchLens

# 编译并组装 VouchLens.app 到 ./build（默认 ad-hoc 签名；需要指定身份用 SIGN_ID="..." ./build.sh）
./build.sh

# 启动
open build/VouchLens.app        # 或：./build.sh --install（拷到 /Applications）

# 单元测试
swift test --disable-sandbox
```

首次运行：打开 **VouchLens ▸ 设置…（⌘,）** → **模型** → 下载 `Qwen3-VL-4B-Instruct`（约 3.1 GB）；或按 `Resources/model_link.json` 里的路径把自己的 GGUF 放进 `~/models`。

### 60 秒演示

`qwen3-vl-4b` 已就绪且装好 `llama-server` 后：

```bash
./demo.sh
```

脚本用仓库自带的截图跑一次真实判定，打印总判定、逐检查点理由和保存的 `runId`。完整的 9 条标注小型基准用 `python3 bench/run_bench.py --model qwen3-vl-4b`。

### 命令行

```bash
.build/release/vouchlens models          # 列出模型及是否就绪
.build/release/vouchlens status          # 引擎状态
.build/release/vouchlens run --expect "界面出现保存成功提示" --image /tmp/a.png --model qwen3-vl-4b
.build/release/vouchlens run --expect "..." --audio /tmp/a.wav --model lfm3-omni-2b --json
.build/release/vouchlens stop            # 停止本机引擎
```

### MCP（给 AI Agent 用）

在支持 MCP 的客户端里配置随 App 打包的 stdio 桥：

```json
{
  "mcpServers": {
    "vouchlens": {
      "command": "/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp"
    }
  }
}
```

桥会在需要时后台拉起 App（`open -g`，不抢焦点），再通过 `~/Library/Application Support/VouchLens/control.json` 里的令牌访问本机 `127.0.0.1:11436`。

**工具：** `vouchlens_status`、`vouchlens_judge`、`vouchlens_run_wait`、`vouchlens_run_get`、`vouchlens_run_cancel`、`vouchlens_history_list`、`vouchlens_report_get`、`vouchlens_models_list`、`vouchlens_models_download`。
**资源：** `vouchlens://status`、`vouchlens://models`、`vouchlens://runs`、`vouchlens://runs/{runId}/report`、`vouchlens://runs/{runId}/result`。

完整 schema、错误码与示例见 [docs/VouchLens-MCP操作协议.md](docs/VouchLens-MCP操作协议.md)。

## 模型

| id | 参数 | 能力 | 许可 | 文件 |
| --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 4B | 文本 / 图片 / 视频 | Apache-2.0 | Qwen3VL-4B-Instruct Q4_K_M（2.50 GB）+ mmproj F16（836 MB） |
| `lfm3-omni-2b` | 2.2B | 文本 / 图片 / 音频 / 视频 | LFM Open License | LFM3-Omni-2B Q4_K_M（1.10 GB）+ mmproj Q8_0（507 MB） |
| `qwen3.5-4b` | 4B | 文本 / 图片 / 视频 | 仅本机，不可自动下载 | 自备 GGUF |

## 结构

```
证据（图片 / 音频 / 视频）
   │
   ├─ VTMedia   图片缩放 · ffmpeg 转 16kHz wav · 视频抽帧或直喂 · whisper 转写
   ├─ VTInfer   模型预设 · model_link.json + SHA-256 下载 · llama-server 生命周期 · 提示词与判定解析
   ├─ VTEngine  任务队列（并发 1，排队 4）· 执行器 · 检查点拆分 · 报告生成 · 本机控制服务（MCP）
   ├─ VTMCP     工具目录 · MCP JSON-RPC 调度 · HTTP 头规则
   ├─ VTUI      SwiftUI 界面（测试 / 结果 / 记录 / 设置）
   ├─ VouchLensCLI   `vouchlens` 命令行
   └─ VouchLensMCP   `vouchlens-mcp` stdio ↔ HTTP 桥
```

| Target | 职责 |
| --- | --- |
| `VTCore` | 数据模型、SQLite `Store`、`AppSettings`、路径、`ToolLocator`、版本 |
| `VTMedia` | `ImagePrep`、`AudioPrep`、`VideoPrep`、`WhisperCLI` |
| `VTInfer` | `ModelCatalog`、`ModelLink`、`ModelDownloader`、`EngineManager`、`LlamaClient`、`Prompts`、`VerdictParser` |
| `VTMCP` | `ToolCatalog`、`MCPDispatcher`、`MCPHttpRules` 与协议类型 |
| `VTEngine` | `TestRunner`、`CheckpointBuilder`、`ReportWriter`、`RunCoordinator`、`EnvironmentInspector`、`ControlServer`、`AppControlService`、`ControlHub` |
| `VTUI` | `AppState`、`ContentView`、`BenchView`、`ResultView`、`HistoryView`、`SettingsWindow`、`Style` |
| `VouchLensApp` / `VouchLensCLI` / `VouchLensMCP` | App 入口、命令行、MCP stdio 桥 |

### 数据位置

| 内容 | 位置 |
| --- | --- |
| 设置 | `UserDefaults` key `VouchLens.settings.v1` |
| 判定记录库 | `~/Library/Application Support/VouchLens/db.sqlite` |
| 报告与证据副本 | `~/Library/Application Support/VouchLens/runs/<runId>/` |
| 控制令牌 | `~/Library/Application Support/VouchLens/control.json`（0600，退出时删除） |
| 引擎日志 | `~/Library/Logs/VouchLens/engine.log` |
| 模型 | `~/models/`（可配置） |

## 已知边界

- 每台机器同时只做一个判定（排队 4 个，第 6 个并发请求返回 `queue_full`）。
- 本机 4B 模型适合抽检和基于证据的验收，**不是**大规模 CI 门禁；单次判定从几秒到几十秒不等，取决于证据规模与模型。
- 视频里的声音需要原生可听的模型（`lfm3-omni-2b`），其他模型要配好本机 `whisper-cli` 转写。
- MCP 的 `notifications/progress` 与 `prompts` 未实现，判定中用 `vouchlens_run_wait` / `vouchlens_run_get` 轮询。
- 长视频会抽帧采样（默认最多 6–8 帧）以控制上下文。
- **未校准**：置信度是模型自报的；目前有一套 9 条用例的 sanity 基准（见「基准评测」），但不能当作经过校准的准确率。

## 基准评测

`bench/` 里是一套 9 条带人工标注的小型基准（通过 / 不通过 / 存疑各 3 条，证据用 `docs/` 里的真实界面截图）和运行脚本：

```bash
python3 bench/run_bench.py --model qwen3-vl-4b
```

每条用例的 runId、判定、理由与耗时写到 `bench/results/`。仓库里已记录 `qwen3-vl-4b` 的首次结果——只能当 sanity 基线，不是经过校准的准确率（用例故意出得简单）。

## 路线图

- 更大的标注基准（更难的截图、误放行率、按模型分桶）。
- 导出 / CI 集成与批量判定。
- 中文设计文档的英文翻译。

## 文档

- 索引：[docs/README.md](docs/README.md)
- [MCP 操作协议](docs/VouchLens-MCP操作协议.md) · [MCP 英文参考](docs/mcp-protocol.en.md)
- [模块接口契约](docs/模块接口契约.md)
- [0.0.1 验证报告](docs/0.0.1-验证报告.md) · [0.0.2 更新说明](docs/0.0.2-更新说明.md)
- [界面重构方案](docs/VouchLens界面重构方案.md) · [界面预览 HTML](docs/界面预览.html)

## 参与贡献

见 [CONTRIBUTING.md](CONTRIBUTING.md)。欢迎提 Issue 和 PR；报告误判时请附上 macOS 版本、芯片、所选模型和一份样例证据文件。

如果 VouchLens 对你的 Agent 流程有用，点个 ⭐ 能让更多开发者看到它。仓库简介、Topics 与发布节奏建议见 [docs/launch-checklist.md](docs/launch-checklist.md)。

## 许可证

[MITNC-1.0](LICENSE)（`LicenseRef-MITNC-1.0`）——MIT 加一条 **No Claude License** 条款（禁止 Anthropic 及其产品使用本软件）。© 2026 NONe1010-baaw。

VouchLens 是本地测试辅助工具，判定结果是模型给出的判断，不构成保证；最终结论由你负责。