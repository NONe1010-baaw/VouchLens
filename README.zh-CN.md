# VouchLens

<img src="assets/banner.svg" alt="VouchLens — 面向 AI 软件的本机离线验收判定器" width="100%">

[![CI](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml/badge.svg)](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml)
![macOS 13+](https://img.shields.io/badge/macOS-13%2B-111827?logo=apple&logoColor=white)
![Windows 10+](https://img.shields.io/badge/Windows-10%2B-0078d4?logo=windows&logoColor=white)
![Linux x64](https://img.shields.io/badge/Linux-x64-fcc624?logo=linux&logoColor=black)
![Rust + Slint](https://img.shields.io/badge/Rust-Slint-dea584?logo=rust&logoColor=white)
![MCP server](https://img.shields.io/badge/MCP-server-0f766e)
![License MIT](https://img.shields.io/badge/license-MIT-green)

**面向 AI 软件的本机离线视觉验收判定器。** 给 VouchLens 一个期望结果加上证据（截图 / 录音 / 录屏），本机 ≤4B 多模态模型逐检查点给出 **通过 / 不通过 / 存疑** 的判定、理由、置信度与书面报告；也可以让它**直接监视屏幕或指定程序窗口**：先用全模态小模型（LFM3-Omni-2B，2.2B）看画面产出观察记录，结束时切到主力模型（Qwen3-VL-4B）结合原始关键帧判定一次。内置 **MCP 服务器**，任何支持 MCP 的 AI 客户端都能把它当工具调用。

**v0.2 起全面迁移到 Rust + Slint 原生实现：同一套代码编译到 macOS、Windows、Linux，零 WebView、无 Electron/Tauri 运行时。** 桌面端体积约 11 MB，CLI 与 MCP 桥各约 2 MB。

[English](README.md) · [更新记录](CHANGELOG.md) · [0.3.0 更新说明](docs/0.3.0-任务交付说明.md) · [0.2.3 任务交付说明](docs/0.2.3-任务交付说明.md) · [MCP 操作协议](docs/VouchLens-MCP操作协议.md) · [MCP 英文参考](docs/mcp-protocol.en.md) · [基准评测](bench/README.md)

![VouchLens 主窗口（v0.3.0，Rust + Slint 原生界面）](docs/截图-0.3-主窗口.png)

<sub>v0.3.0 实际运行截图。测试页为「监视判定」流程；记录页支持一键清空本地数据库、报告与附件：</sub>

| 记录（含清空按钮） | 设置 · 模型管理 |
| --- | --- |
| ![记录页](docs/截图-0.3-记录页.png) | ![设置 · 模型管理](docs/截图-0.3-设置-模型管理.png) |
| ![设置 · AI 接入](docs/截图-0.3-设置-AI接入.png) | ![设置 · 高级](docs/截图-0.3-设置-高级.png) |

## 为什么做这个

代码智能体能飞快地写代码、重构代码，但它们仍然没法可靠地「看见」结果到底对不对。传统断言测的是 DOM 节点和日志，不是用户看到的界面。VouchLens 补的就是这一段：

- **完全在本机跑。** 不需要 API Key，不上传素材，无遥测——模型走本机 `llama-server`（默认 `Qwen3-VL-4B`）。
- **要证据，不只是结论。** 每次判定都有 `runId`、逐检查点理由、`report.md` 和归档的证据文件，事后可查。
- **原生、低占用、跨平台。** Rust + Slint 自绘界面，不套浏览器内核；一套代码同时构建 macOS / Windows / Linux。
- **为 Agent 而做。** 严格的 MCP 服务器（11 个工具 + 只读资源），stdio 桥自动拉起后台服务，每次启动随机生成令牌。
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
- **监视屏幕 / 指定程序判定（两阶段）**：界面点「开始监视」后按间隔（默认 5 秒一帧，上限默认 8 帧 / 60 秒）抓取屏幕或某个程序窗口的画面；结束时切到全模态小模型（LFM3-Omni-2B，2.2B）生成观察记录，再切到主力模型（Qwen3-VL-4B）把**原始关键帧图片**、观察记录（仅作时间线补充）和期望结果一起判定，报告内嵌原图并保留观察记录。单引擎同一时间只加载一个模型，不反复切换；标题留空时由主力模型顺手总结（已有标题不覆盖）。
- **图片 / 音频 / 视频**：图片按可配置长边缩放；视频走抽帧，或对支持的模型（LFM3-Omni-2B，≤20 秒）原生直喂（含声音）；模型不能直听音频时可用 `whisper-cli` 转写。
- **模型管理**：模型清单在 [`Resources/model_link.json`](Resources/model_link.json) 里写清字节数与 SHA-256；启动时自检，缺失可在设置页或 MCP 一键下载，支持断点续传与多源回退（豆包 CDN → ModelScope → HuggingFace）。
- **人和 Agent 同一个库**：界面手动跑的和 MCP / CLI 跑的判定进同一个 SQLite 库、同一个记录页（AI 触发的带 `AI` 徽标）；记录页「清空记录」可一次清空本地数据库、报告与附件副本。
- **系统权限**：普通判定（截图 / 录音 / 录屏附件）**不需要任何系统权限**，只读你传进来的证据文件，不占麦克风。只有「监视判定」流程需要抓屏：**macOS 需要在「系统设置 → 隐私与安全性 → 屏幕录制」里允许 VouchLens**（窗口列表与窗口抓取同样依赖该权限；用固定签名证书重装后权限保持，ad-hoc 重装会失效需重新授权）；Windows 全屏抓取走 PowerShell 无需额外权限；Linux 需要装 `grim`（Wayland）或 ImageMagick `import` / `scrot`（X11）之一。**指定程序窗口监视仅 macOS 支持**，Windows / Linux 只能监视全屏。
- **批量与交叉验证**：CLI `batch` / MCP `vouchlens_judge_batch` 支持多检查点、多证据批量裁决（`--parallel 1-4`，默认 1 守内存）；多模型 `require_all` 或分歧升级 `escalate_on_disagreement`，分歧不会被藏成二值。
- **置信度校准与稳定性**：`vouchlens calibrate` 用标注样本拟合校准表，运行时检查点带原始/校准后置信度；`vouchlens consistency` 重复裁决给出一致率、熵与不稳定检查点。
- **明确的退出码**：CLI `run` 退出码 `0=pass / 1=fail / 2=uncertain / 3=执行或配置错误 / 64=用法错误`。
- **CI 与测试框架接入**：提供 GitHub Actions / GitLab CI 可复用模板，以及 Pytest / Playwright 失败自动截图并裁决插件。
- **完全同步线程模型**：不引入 async 运行时；引擎按需启动、退出时清理，后台不常驻。

## 环境要求

| 平台 | 发布产物 | 说明 |
| --- | --- | --- |
| macOS 13+ | `VouchLens-…-macOS-arm64.zip` | 解压后把 `VouchLens.app` 拖进 `/Applications`；Apple Silicon；源码也可在 Intel Mac 上编译（`VOUCHLENS_NO_BUNDLE_RUNTIME=1` 跳过下载内置运行时） |
| Windows 10/11 x64 | `VouchLens-…-Windows-x64.zip` | 解压即用，含 `vouchlens-app.exe`、`vouchlens.exe`、`vouchlens-mcp.exe` 与 `runtime/bin` |
| Linux x64 | `VouchLens-…-Linux-x64.tar.gz` | 解压后运行 `./vouchlens-app`，含 `runtime/bin`；需要 X11 或 Wayland 桌面环境 |

**运行时依赖已内置在发布包里，不用自己另装：**

- `llama-server`（[llama.cpp](https://github.com/ggml-org/llama.cpp) `b13810`，含所需 dylib/DLL/so）
- `ffmpeg`、`ffprobe`（静态构建）
- 程序启动时优先使用包内 `runtime/bin`，找不到才回退 `PATH`；也可以在 **设置 › 高级** 填绝对路径覆盖。
- 可选：`whisper-cli` + ggml Whisper 模型（只在使用不支持音频的模型处理音频时需要；`lfm3-omni-2b` 可直接听音频，不是必装项）。

从源码构建还需要 Rust stable 工具链；`./build.sh`（macOS）会自动运行 `scripts/fetch_runtime.py` 把运行时放进 App 包，Windows/Linux 发布包由工作流调用同一脚本放入 `runtime/bin`。Windows 与 Linux 包由 GitHub Actions 构建；GitHub 托管的 macOS runner 对本仓库不可用，macOS arm64 包在 Apple Silicon 本机用 `./build.sh` 构建（发布工作流会自动挂上暂存的 `VouchLens-<tag>-macOS-arm64.zip`）。Linux 需安装 `libfontconfig1-dev libwayland-dev libxkbcommon-dev libx11-dev libxcb1-dev` 等桌面构建依赖（完整列表见 `.github/workflows/ci.yml`）。第三方许可证见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

## 快速开始

```bash
git clone https://github.com/NONe1010-baaw/VouchLens.git
cd VouchLens

# 编译 release（三平台通用）
cargo build --release --locked

# macOS：组装 VouchLens.app 并自动内置 llama-server / ffmpeg / ffprobe
./build.sh
open build/VouchLens.app          # 或：./build.sh --install（拷到 /Applications）

# Windows / Linux 想自行打包运行时：python scripts/fetch_runtime.py --dest <目录>/runtime/bin

# 单元测试
cargo test --locked
```

Windows 直接运行 `target\\release\\vouchlens-app.exe`；Linux 运行 `target/release/vouchlens-app`。

首次运行：打开 **设置 → 模型管理** → 下载 `Qwen3-VL-4B-Instruct`（约 3.1 GB）；或按 `Resources/model_link.json` 里的相对路径把自己的 GGUF 放进 `~/models`。

### 60 秒演示

`qwen3-vl-4b` 已就绪且装好 `llama-server` 后：

```bash
./demo.sh
```

脚本用仓库自带的截图跑一次真实判定，打印总判定、逐检查点理由和保存的 `runId`。完整的 9 条标注小型基准用 `python3 bench/run_bench.py --model qwen3-vl-4b`。

### 命令行

```bash
target/release/vouchlens models          # 列出模型及是否就绪
target/release/vouchlens status          # 引擎状态
target/release/vouchlens run --expect "界面出现保存成功提示" --image /tmp/a.png --model qwen3-vl-4b
target/release/vouchlens run --expect "..." --audio /tmp/a.wav --model lfm3-omni-2b --json
target/release/vouchlens watch --list-targets                  # 列出可监视的全屏与程序窗口
target/release/vouchlens watch --app "Safari浏览器" --expect "左侧边栏包含测试、记录、设置三个导航项" --frames 6 --seconds 30
target/release/vouchlens watch --expect "..." --frames 4 --interval-ms 3000 --json
target/release/vouchlens batch --file batch.json --parallel 1 --json --out batch-result.json
target/release/vouchlens consistency --expect "..." --image /tmp/a.png --repeat 3 --json
target/release/vouchlens calibrate --input samples.jsonl --output calibration.json --report calib-report.json
target/release/vouchlens stop            # 停止本机引擎
```

Windows 下把 `target/release/` 换成 `target\\release\\` 并加 `.exe`。

### MCP（给 AI Agent 用）

在支持 MCP 的客户端里配置 stdio 桥（路径按实际解压/安装位置修改）：

```json
{
  "mcpServers": {
    "vouchlens": {
      "command": "/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp"
    }
  }
}
```

- **macOS**：`/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp`
- **Windows**：`C:\\Tools\\VouchLens\\vouchlens-mcp.exe`
- **Linux**：`/opt/vouchlens/vouchlens-mcp`

桥会在需要时拉起同目录的 `vouchlens-app --headless`（Windows 隐藏控制台窗口，不抢焦点），再通过本机 `127.0.0.1:11436` 上的控制服务与随机令牌通信；令牌写在数据目录的 `control.json`（Unix 权限 0600）。

**工具（11 个）：** `vouchlens_status`、`vouchlens_judge`、`vouchlens_judge_batch`、`vouchlens_consistency`、`vouchlens_run_wait`、`vouchlens_run_get`、`vouchlens_run_cancel`、`vouchlens_history_list`、`vouchlens_report_get`、`vouchlens_models_list`、`vouchlens_models_download`。`vouchlens_judge` 可选 `validation` 多模型交叉验证；`vouchlens_judge_batch` 批量提交，`vouchlens_consistency` 做重复一致性分析。
**资源：** `vouchlens://status`、`vouchlens://models`、`vouchlens://runs`、`vouchlens://runs/{runId}/report`、`vouchlens://runs/{runId}/result`。

完整 schema、错误码与示例见 [docs/VouchLens-MCP操作协议.md](docs/VouchLens-MCP操作协议.md)。

## 模型

| id | 参数 | 能力 | 许可 | 文件 |
| --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 4B | 文本 / 图片 / 视频 | Apache-2.0 | Qwen3VL-4B-Instruct Q4_K_M（2.50 GB）+ mmproj F16（836 MB） |
| `lfm3-omni-2b` | 2.2B | 文本 / 图片 / 音频 / 视频 | LFM Open License | LFM3-Omni-2B Q4_K_M（1.10 GB）+ mmproj Q8_0（507 MB） |
| `qwen3.5-4b` | 4B | 文本 / 图片 / 视频 | Apache-2.0 | 官方 Qwen3.5-4B：Qwen3.5-4B Q4_K_M（3.03 GB）+ mmproj Q8_0（367 MB） |

## 结构

```
期望结果 + 证据（图片 / 音频 / 视频）或监视目标（屏幕 / 程序窗口）
   │
   ├─ monitor.rs             监视目标枚举（macOS 窗口列表）· 按节奏抓帧（macOS screencapture / Windows PowerShell / Linux grim·import·scrot）
   ├─ media.rs / whisper.rs  图片缩放 · ffmpeg 转 16kHz wav · 视频抽帧或直喂 · whisper 转写
   ├─ catalog.rs / downloader.rs / engine.rs / llama.rs
   │                         模型预设（监视 <4B 全模态 / 判定主力）· 下载 · llama-server 生命周期 · 判定解析
   ├─ coordinator.rs / runner.rs / checkpoint.rs / prompts.rs / verdict.rs
   │                         任务队列（单引擎单模型）· 监视两阶段流程 · 检查点拆分 · 自动标题 · 判定执行 · 报告生成
   ├─ mcp.rs / control.rs / tools.rs
   │                         MCP 工具目录 · JSON-RPC 调度 · 本机控制服务（127.0.0.1:11436）
   ├─ ui/app.slint + main.rs Slint 原生桌面界面（监视判定 / 记录 / 设置）
   ├─ bin/vouchlens.rs      `vouchlens` 命令行（run / watch / batch / consistency / calibrate）
   └─ bin/vouchlens-mcp.rs  `vouchlens-mcp` stdio ↔ HTTP 桥
```

| 模块 | 职责 |
| --- | --- |
| `models.rs` / `store.rs` | 数据模型、SQLite `Store`（兼容旧 Swift 版数据库结构）、界面本地时区显示 |
| `settings.rs` / `paths.rs` | 跨平台设置（含监视间隔 / 帧数 / 时长上限）与数据目录、`~` 展开、平台可执行文件查找 |
| `catalog.rs` / `downloader.rs` | 模型预设（`monitor_model()` 全模态 <4B、`main_model()` 主力）、内嵌 `model_link.json` 下载器 |
| `monitor.rs` | 监视目标列表（全屏 / 程序窗口）、抓帧、按间隔采集并保存原始帧证据 |
| `media.rs` / `whisper.rs` | 图片缩放、音频处理、视频抽帧 / 直喂、whisper 转写 |
| `engine.rs` / `llama.rs` | llama-server 进程管理（独立端口 11435，切模型时停旧启新）、HTTP 客户端 |
| `runner.rs` / `checkpoint.rs` / `prompts.rs` / `verdict.rs` | 检查点拆分、提示词（判定 / 观察 / 标题）、普通判定与两阶段监视判定、自动标题、报告生成 |
| `coordinator.rs` | 队列、运行阶段（capturing / observing / judging / titling）、「结束并判定」、取消、历史查询 |
| `mcp.rs` / `control.rs` / `tools.rs` | 11 个 MCP 工具、资源、HTTP 控制服务、跨平台工具定位 |
| `ui/app.slint` + `main.rs` | Slint 三页界面：监视判定 / 记录 / 设置 |
| `bin/vouchlens.rs` / `bin/vouchlens-mcp.rs` | 命令行（含 `watch`）与 MCP stdio 桥 |

### 数据位置

| 内容 | macOS | Windows | Linux |
| --- | --- | --- | --- |
| 设置 | `~/Library/Application Support/VouchLens/settings.json` | `%APPDATA%\\VouchLens\\settings.json` | `$XDG_DATA_HOME/VouchLens/settings.json` 或 `~/.local/share/VouchLens/settings.json` |
| 判定记录库 | `~/Library/Application Support/VouchLens/db.sqlite` | `%APPDATA%\\VouchLens\\db.sqlite` | 同上 `db.sqlite` |
| 报告与证据副本 | 数据目录 `runs/<runId>/` | 同左 | 同左 |
| 控制令牌 | 数据目录 `control.json`（0600，退出时删除） | 同左 | 同左（0600） |
| 引擎日志 | `~/Library/Logs/VouchLens/engine.log` | `%LOCALAPPDATA%\\VouchLens\\logs\\engine.log` | 数据目录 `logs/engine.log` |
| 模型 | `~/models/`（可配置） | `~/models/`（可配置） | `~/models/`（可配置） |

## 已知边界

- 普通判定每台机器同时只做一个（排队 4 个，第 6 个并发请求返回 `queue_full`）；批量判定独占执行（一次一批，最多 128 例），可用 `parallel 1-4` 并发槽位，内存小于 4GB 建议保持 1。
- **监视判定**：引擎同一时间只能加载一个模型（单端口 11435），所以流程是「采集画面（不加载模型）→ 加载 LFM3-Omni-2B 看画面出观察记录 → 停旧启新切到 Qwen3-VL-4B 判一次」，不会反复切换；想并行需要双引擎双端口（约多占 5.5 GB 内存），暂不采用。抓帧节奏默认 5 秒一帧（不要按秒轮询，小模型单次看图是秒级推理）；最多采 8 帧 / 60 秒（设置页可调 2–20 帧、10–600 秒）。送给主力模型的关键帧最多 6 张（均匀取含首尾），所有采集帧都保留为证据；观察记录只作时间线/内容索引补充，判定以原始画面为准。指定程序窗口监视仅 macOS 支持，Windows / Linux 只有全屏兜底。
- 本机 4B 模型适合抽检和基于证据的验收，**不是**大规模 CI 门禁；单次判定从几秒到几十秒不等，取决于证据规模与模型。
- 视频里的声音需要原生可听的模型（`lfm3-omni-2b`），其他模型要配好本机 `whisper-cli` 转写。
- MCP 的 `notifications/progress` 与 `prompts` 未实现，判定中用 `vouchlens_run_wait` / `vouchlens_run_get` 轮询。
- 长视频会抽帧采样（默认最多 6–8 帧）以控制上下文。
- **置信度默认未校准，可按需启用**：原始置信度是模型自报的；用标注样本拟合并在设置/CLI/MCP 启用校准表后，检查点才标记 `confidenceCalibrated=true`。仓库已记录 `qwen3-vl-4b` 在 354 例合成证据集上的真实运行与 70/30 留出集校准（三分类一致率 74.0%，弃权率 6.2%，留出集 ECE 0.214 → 0.063）；这些数字只描述这个数据集和这个模型，不代表普遍准确率保证。
- macOS 构建为 ad-hoc 签名、未公证；正式分发需要 Apple Developer ID 签名与公证。Windows 未做代码签名，首次运行可能触发 SmartScreen 提示。

## 基准评测

`bench/` 包含 9 例真实界面 sanity 基准，以及 354 例可复现标注数据集（按应用类型 / 证据类型 / 失败模式分类，带逐检查点标注）：

```bash
python3 bench/run_bench.py --model qwen3-vl-4b          # 9 例 sanity
python3 bench/build_dataset.py                         # 重建 354 例合成证据
python3 bench/evaluate_dataset.py --inventory-only     # 盘点完整性
python3 bench/evaluate_dataset.py --self-test          # 合成预测自检指标（非模型准确率）
python3 bench/run_dataset.py --model qwen3-vl-4b       # 有模型后跑真实预测
```

每条用例的 runId、判定、理由与耗时写到 `bench/results/`。354 例的 `qwen3-vl-4b` 真实预测保存在 `bench/results/predictions-qwen3-vl-4b.jsonl`：三分类一致率 **74.0%**（262/354），弃权率 6.2%，pass 召回 96.2%，fail 召回 93.4%，uncertain 召回 21.8%；留出集校准把 ECE 从 0.214 降到 0.063。证据为确定性合成 UI/音频/视频，因此这些是该数据集上的结果；完整分桶表、限制说明、标注格式与复现命令见 [bench/README.md](bench/README.md)。

## 路线图

- 将真实模型评测扩展到真实应用截图、更多模型与更难的失败模式（354 例合成数据集、留出集校准与一致性/交叉验证冒烟已完成）。
- 安装包与自动更新（Windows 安装器、Linux AppImage / deb）。
- 中文设计文档的英文翻译。

## 文档

- 索引：[docs/README.md](docs/README.md)
- [0.3.0 更新说明](docs/0.3.0-任务交付说明.md)（监视判定两阶段流程、自动标题、历史时间本地显示修复）
- [0.2.3 任务交付说明](docs/0.2.3-任务交付说明.md)（Rust + Slint 三平台原生版、记录清空、界面与素材更新）
- [MCP 操作协议](docs/VouchLens-MCP操作协议.md) · [MCP 英文参考](docs/mcp-protocol.en.md)
- [基准评测](bench/README.md) · [发布与曝光清单](docs/launch-checklist.md)
- 完整变更历史见 [CHANGELOG.md](CHANGELOG.md)

## 参与贡献

见 [CONTRIBUTING.md](CONTRIBUTING.md)。欢迎提 Issue 和 PR；报告误判时请附上操作系统版本、CPU 架构、所选模型和一份样例证据文件。

如果 VouchLens 对你的 Agent 流程有用，点个 ⭐ 能让更多开发者看到它。仓库简介、Topics 与发布节奏建议见 [docs/launch-checklist.md](docs/launch-checklist.md)。

## 许可证

[MIT](LICENSE) © 2026 NONe1010-baaw。

VouchLens 是本地测试辅助工具，判定结果是模型给出的判断，不构成保证；最终结论由你负责。
