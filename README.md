# VouchLens

<img src="assets/banner.svg" alt="VouchLens — offline multimodal acceptance judge for AI-built software" width="100%">

[![CI](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml/badge.svg)](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml)
![macOS 13+](https://img.shields.io/badge/macOS-13%2B-111827?logo=apple&logoColor=white)
![Windows 10+](https://img.shields.io/badge/Windows-10%2B-0078d4?logo=windows&logoColor=white)
![Linux x64](https://img.shields.io/badge/Linux-x64-fcc624?logo=linux&logoColor=black)
![Rust + Slint](https://img.shields.io/badge/Rust-Slint-dea584?logo=rust&logoColor=white)
![MCP server](https://img.shields.io/badge/MCP-server-0f766e)
![License MIT](https://img.shields.io/badge/license-MIT-green)

**An offline, on-device visual acceptance judge for AI-built software.** Give VouchLens an expectation plus evidence (screenshots, audio, or screen recordings) and a local ≤4B multimodal model returns a per-checkpoint **pass / fail / uncertain** verdict with reasons, confidence, and a written report. It can also **monitor the screen or a chosen app window**: a small omni model (LFM3-Omni-2B, 2.2B) watches the captured frames and writes an observation log, then the main model (Qwen3-VL-4B) judges once against the raw keyframes. It also ships an **MCP server**, so any MCP-capable AI client can call it as a tool.

**Since v0.2 the project is a native Rust + Slint application: one codebase builds for macOS, Windows, and Linux with zero WebView and no Electron/Tauri runtime.** The desktop binary is ~11 MB; CLI and MCP bridge are ~2 MB each.

[中文](README.zh-CN.md) · [Changelog](CHANGELOG.md) · [v0.3.0 notes (zh)](docs/0.3.0-任务交付说明.md) · [v0.2.3 notes (zh)](docs/0.2.3-任务交付说明.md) · [v0.2.2 notes](docs/0.2.2-更新说明.md) · [MCP protocol (EN)](docs/mcp-protocol.en.md) · [MCP protocol (ZH)](docs/VouchLens-MCP操作协议.md) · [Benchmark](bench/README.md)

![VouchLens main window (v0.3.0, native Rust + Slint UI)](docs/截图-0.3-主窗口.png)

<sub>Actual v0.3.0 build — the Test page is now the「监视判定」monitor flow. The History page can wipe the local database, reports, and attachment copies in one click:</sub>

| History (with Clear button) | Settings · Models |
| --- | --- |
| ![History](docs/截图-0.3-记录页.png) | ![Settings · Models](docs/截图-0.3-设置-模型管理.png) |
| ![Settings · MCP configuration](docs/截图-0.3-设置-AI接入.png) | ![Settings · Advanced](docs/截图-0.3-设置-高级.png) |

## Why

Coding agents can write and refactor code quickly, but they still cannot reliably *see* whether the result is right. Traditional assertions check DOM nodes and logs, not the UI a user actually sees. VouchLens fills that gap:

- **Fully local.** No API key, no uploads, no telemetry. Inference runs through a local `llama-server` (default `Qwen3-VL-4B`).
- **Evidence, not just a verdict.** Every run has a `runId`, per-checkpoint reasons, `report.md`, and archived evidence files.
- **Native, small, cross-platform.** Rust + Slint custom-drawn UI, no browser engine; one codebase targets macOS, Windows, and Linux.
- **Built for agents.** A strict MCP server (11 tools + read-only resources), a stdio bridge that starts the background service on demand, and a random per-launch control token.
- **Honest about uncertainty.** Three verdicts: `pass`, `fail`, and `uncertain` (insufficient evidence).

## How it fits other tools

VouchLens does not click, type, or drive your app. It is the independent judge at the end of the pipeline: an agent or a person captures evidence, and VouchLens turns that evidence into a reasoned, archived, reviewable verdict.

| | Main job | Needs app DOM/code? | Offline? | Output |
| --- | --- | --- | --- | --- |
| **VouchLens** | Judge already-captured evidence | No, reads files only | Yes, local ≤4B model | pass / fail / uncertain, reasons, confidence, report, MCP tools |
| [Midscene.js](https://github.com/web-infra-dev/midscene) | Drive and assert web/app UI with a VLM | Works at the UI layer with its bridge | Needs a VLM (local or cloud) | Automation steps and assertions |
| Playwright / Selenium | Scripted browser actions and DOM assertions | Yes | Yes | Test results and traces |
| Computer-use agents | End-to-end UI operation | No | Depends on the model | Actions and screenshots |

Typical loop: agent changes code → captures a screenshot or records the flow → calls `vouchlens_judge` over MCP → reads `pass` / `fail` / `uncertain` with per-checkpoint reasons → fixes failed checkpoints. It complements automation tools rather than replacing them.

## Features

- **Reasoned verdicts:** each checkpoint carries a verdict, reason, evidence references, and confidence. Any failed checkpoint → overall fail; all pass → pass; otherwise → uncertain.
- **Screen / window monitor flow (two phases):** click Start to capture the screen or a specific app window (default one frame every 5 s, capped at 8 frames / 60 s); on finish the engine loads LFM3-Omni-2B (2.2B) to write an observation log, then switches to Qwen3-VL-4B, which judges with the **raw keyframes**, the observation log (timeline only) and the expectation. The report embeds the original frames and keeps the observation log. One engine runs one model at a time (no back-and-forth switching); an empty title is summarized by the main model (existing titles are never overwritten).
- **Images / audio / video:** images are resized to a configurable edge; video uses frame sampling or native input for capable models (LFM3-Omni-2B, up to 20 s, with audio); models without audio support can use local `whisper-cli` transcription.
- **Model management:** [`Resources/model_link.json`](Resources/model_link.json) lists sizes and SHA-256 hashes; missing models can be downloaded from the UI or MCP with resume and multi-mirror fallback (Doubao CDN → ModelScope → HuggingFace).
- **One shared database:** UI, CLI, and MCP runs all go into the same SQLite database and the same history view (AI-triggered runs carry an `AI` badge).
- **OS permissions:** ordinary judgement (image / audio / video attachments) **needs no OS permissions** and never touches the microphone. Only the monitor flow captures the screen: on **macOS allow VouchLens in System Settings → Privacy & Security → Screen Recording** (window listing/capture uses the same permission; a stable signing certificate keeps the grant across reinstalls, ad-hoc signing resets it); Windows captures the full screen via PowerShell with no extra permission; Linux needs `grim` (Wayland) or ImageMagick `import` / `scrot` (X11). **Per-window monitoring is macOS only**; Windows/Linux monitor the full screen.
- **Batch + cross-validation:** CLI `batch` / MCP `vouchlens_judge_batch` run multiple checkpoints and evidence files (`--parallel 1-4`, default 1 to stay memory-safe); multi-model `require_all` or `escalate_on_disagreement` keeps disagreements honest.
- **Calibration + consistency:** `vouchlens calibrate` fits a calibration map from labelled samples and records raw/calibrated confidence; `vouchlens consistency` repeats a judgement and reports agreement, entropy and unstable checkpoints.
- **Explicit exit codes:** CLI `run`: `0=pass / 1=fail / 2=uncertain / 3=execution or config error / 64=usage error`.
- **CI + test-framework hooks:** reusable GitHub Actions / GitLab CI templates plus Pytest and Playwright failure-screenshot-and-judge plugins.
- **Fully synchronous threads:** no async runtime; the model engine starts on demand and is cleaned up on exit.

## Platforms & requirements

| Platform | Release artifact | Notes |
| --- | --- | --- |
| macOS 13+ | `VouchLens-…-macOS-arm64.zip` | Unzip and move `VouchLens.app` to `/Applications`; Apple Silicon; source also builds on Intel Macs with `VOUCHLENS_NO_BUNDLE_RUNTIME=1` |
| Windows 10/11 x64 | `VouchLens-…-Windows-x64.zip` | Unzip and run; includes `vouchlens-app.exe`, `vouchlens.exe`, `vouchlens-mcp.exe`, and `runtime/bin` |
| Linux x64 | `VouchLens-…-Linux-x64.tar.gz` | Unzip and run `./vouchlens-app`; includes `runtime/bin`; requires an X11 or Wayland desktop |

**Runtime dependencies are bundled in the release packages — no separate installation needed:**

- `llama-server` ([llama.cpp](https://github.com/ggml-org/llama.cpp) `b13810`, with required dylibs/DLLs/so files)
- `ffmpeg` and `ffprobe` (static builds)
- The app looks in its bundled `runtime/bin` first and falls back to `PATH`; absolute overrides are available in **Settings › Advanced**.
- Optional: `whisper-cli` + ggml Whisper model (only needed for audio with a model that cannot hear audio; `lfm3-omni-2b` listens natively).

Building from source needs a stable Rust toolchain. `./build.sh` (macOS) runs `scripts/fetch_runtime.py` automatically to place the runtime inside the app bundle; the Windows/Linux release workflows run the same script into `runtime/bin`. Windows and Linux packages are built by GitHub Actions; macOS arm64 packages are built on Apple Silicon with `./build.sh` because GitHub-hosted macOS runners are not available to this repository (the release workflow attaches the staged `VouchLens-<tag>-macOS-arm64.zip`). On Linux install desktop build dependencies (`libfontconfig1-dev libwayland-dev libxkbcommon-dev libx11-dev libxcb1-dev`, full list in `.github/workflows/ci.yml`). Third-party licenses: [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## Quick start

```bash
git clone https://github.com/NONe1010-baaw/VouchLens.git
cd VouchLens

# Release build (all platforms)
cargo build --release --locked

# macOS: assemble VouchLens.app and bundle llama-server / ffmpeg / ffprobe automatically
./build.sh
open build/VouchLens.app          # or: ./build.sh --install (copies to /Applications)

# Windows / Linux manual packaging: python scripts/fetch_runtime.py --dest <dir>/runtime/bin

# Unit tests
cargo test --locked
```

On Windows run `target\\release\\vouchlens-app.exe`; on Linux run `target/release/vouchlens-app`.

First run: open **Settings → Models** and download `Qwen3-VL-4B-Instruct` (~3.1 GB), or place your own GGUF files under `~/models` following the relative paths in `Resources/model_link.json`.

### 60-second demo

With `qwen3-vl-4b` ready and `llama-server` installed:

```bash
./demo.sh
```

It runs one real judgement on a screenshot bundled with the repo and prints the overall verdict, per-checkpoint reasons, and saved `runId`. For the 9-case labelled mini benchmark, run `python3 bench/run_bench.py --model qwen3-vl-4b`.

### CLI

```bash
target/release/vouchlens models          # list models and availability
target/release/vouchlens status          # engine status
target/release/vouchlens run --expect "A success toast appears" --image /tmp/a.png --model qwen3-vl-4b
target/release/vouchlens run --expect "..." --audio /tmp/a.wav --model lfm3-omni-2b --json
target/release/vouchlens watch --list-targets     # list the full screen and app windows
target/release/vouchlens watch --app "Safari" --expect "Sidebar shows Test, History, Settings" --frames 6 --seconds 30
target/release/vouchlens watch --expect "..." --frames 4 --interval-ms 3000 --json
target/release/vouchlens batch --file batch.json --parallel 1 --json --out batch-result.json
target/release/vouchlens consistency --expect "..." --image /tmp/a.png --repeat 3 --json
target/release/vouchlens calibrate --input samples.jsonl --output calibration.json --report calib-report.json
target/release/vouchlens stop            # stop the local engine
```

On Windows use `target\\release\\` and append `.exe`.

### MCP (for AI agents)

Configure the stdio bridge in any MCP-capable client (adjust the path to your install):

```json
{
  "mcpServers": {
    "vouchlens": {
      "command": "/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp"
    }
  }
}
```

- **macOS:** `/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp`
- **Windows:** `C:\\Tools\\VouchLens\\vouchlens-mcp.exe`
- **Linux:** `/opt/vouchlens/vouchlens-mcp`

The bridge starts `vouchlens-app --headless` from the same directory when needed (hidden console window on Windows, no focus stealing), then talks to the local control service on `127.0.0.1:11436` with a random token stored in `control.json` in the data directory (mode 0600 on Unix).

**Tools (11):** `vouchlens_status`, `vouchlens_judge`, `vouchlens_judge_batch`, `vouchlens_consistency`, `vouchlens_run_wait`, `vouchlens_run_get`, `vouchlens_run_cancel`, `vouchlens_history_list`, `vouchlens_report_get`, `vouchlens_models_list`, `vouchlens_models_download`. `vouchlens_judge` accepts optional `validation`; `vouchlens_judge_batch` runs batches; `vouchlens_consistency` quantifies repeat stability.
**Resources:** `vouchlens://status`, `vouchlens://models`, `vouchlens://runs`, `vouchlens://runs/{runId}/report`, `vouchlens://runs/{runId}/result`.

Full schemas, error codes, and examples: [docs/mcp-protocol.en.md](docs/mcp-protocol.en.md).

## Models

| id | Params | Capabilities | License | Files |
| --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 4B | text / image / video | Apache-2.0 | Qwen3VL-4B-Instruct Q4_K_M (2.50 GB) + mmproj F16 (836 MB) |
| `lfm3-omni-2b` | 2.2B | text / image / audio / video | LFM Open License | LFM3-Omni-2B Q4_K_M (1.10 GB) + mmproj Q8_0 (507 MB) |
| `qwen3.5-4b` | 4B | text / image / video | Apache-2.0 | Official Qwen3.5-4B: Qwen3.5-4B Q4_K_M (3.03 GB) + mmproj Q8_0 (367 MB) |

## Architecture

```
Expectation + evidence (image / audio / video) or a monitor target (screen / app window)
   │
   ├─ monitor.rs             target list (macOS window list) · paced capture (macOS screencapture / Windows PowerShell / Linux grim·import·scrot)
   ├─ media.rs / whisper.rs  image resize · ffmpeg 16 kHz wav · video frames or native · whisper transcription
   ├─ catalog.rs / downloader.rs / engine.rs / llama.rs
   │                         model presets · model_link.json + SHA-256 downloader · llama-server lifecycle · client
   ├─ coordinator.rs / runner.rs / checkpoint.rs / prompts.rs / verdict.rs
   │                         queue (one engine, one model) · two-phase monitor flow · checkpoint split · auto title · execution · report writer
   ├─ mcp.rs / control.rs / tools.rs
   │                         MCP tool catalog · JSON-RPC dispatcher · local control server (127.0.0.1:11436)
   ├─ ui/app.slint + main.rs Slint native desktop UI (Monitor / History / Settings)
   ├─ bin/vouchlens.rs       `vouchlens` CLI (run / watch / batch / consistency / calibrate)
   └─ bin/vouchlens-mcp.rs   `vouchlens-mcp` stdio ↔ HTTP bridge
```

| Module | Responsibility |
| --- | --- |
| `models.rs` / `store.rs` | Data models and SQLite `Store` (reads databases created by the old Swift version) |
| `settings.rs` / `paths.rs` | Cross-platform settings/data paths, `~` expansion, executable lookup |
| `catalog.rs` / `downloader.rs` | Model presets (`monitor_model()` omni <4B, `main_model()` primary) and the embedded `model_link.json` downloader (resume, mirrors, SHA-256) |
| `monitor.rs` | Monitor targets (screen / app window), frame capture and paced collection into evidence |
| `media.rs` / `whisper.rs` | Image resize, audio prep, video sampling/native input, whisper transcription |
| `engine.rs` / `llama.rs` | llama-server process management (port 11435) and HTTP client |
| `runner.rs` / `checkpoint.rs` / `prompts.rs` / `verdict.rs` | Checkpoint split, prompts (judge / observe / title), normal and two-phase monitor execution, auto title, verdict parsing, report |
| `coordinator.rs` | Queue, run state and monitor phase (capturing / observing / judging / titling), stop-and-judge, cancellation, history |
| `mcp.rs` / `control.rs` / `tools.rs` | 11 MCP tools, resources, HTTP control service, platform tool lookup |
| `ui/app.slint` + `main.rs` | Slint three-page UI: Test / History / Settings |
| `bin/vouchlens.rs` / `bin/vouchlens-mcp.rs` | CLI (including `watch`) and MCP stdio bridge |

### Data locations

| Item | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Settings | `~/Library/Application Support/VouchLens/settings.json` | `%APPDATA%\\VouchLens\\settings.json` | `$XDG_DATA_HOME/VouchLens/settings.json` or `~/.local/share/VouchLens/settings.json` |
| Run database | `~/Library/Application Support/VouchLens/db.sqlite` | `%APPDATA%\\VouchLens\\db.sqlite` | same `db.sqlite` under the data dir |
| Reports & evidence copies | `<data dir>/runs/<runId>/` | same | same |
| Control token | `<data dir>/control.json` (0600, removed on exit) | same | same (0600) |
| Engine log | `~/Library/Logs/VouchLens/engine.log` | `%LOCALAPPDATA%\\VouchLens\\logs\\engine.log` | `<data dir>/logs/engine.log` |
| Models | `~/models/` (configurable) | `~/models/` (configurable) | `~/models/` (configurable) |

## Known limits

- One normal judgement runs at a time per machine (4 queued; the 6th concurrent request returns `queue_full`); batches run exclusively (one batch up to 128 cases) with `parallel 1-4` slots (keep 1 on machines under 4 GB RAM).
- Local 4B models fit spot checks and evidence-based acceptance, **not** high-volume CI gating; a run takes seconds to tens of seconds depending on evidence size and model.
- Audio inside videos needs an audio-capable model (`lfm3-omni-2b`); other models rely on local `whisper-cli`.
- MCP `notifications/progress` and `prompts` are not implemented; poll with `vouchlens_run_wait` / `vouchlens_run_get`.
- Long videos are sampled (6–8 frames by default) to bound context.
- **Uncalibrated by default, calibrated opt-in:** raw confidence is model self-reported; only after fitting a calibration map on labelled samples and enabling it (Settings / CLI / MCP) are checkpoints marked `confidenceCalibrated=true`. A real `qwen3-vl-4b` run on the 354-case synthetic-evidence dataset and a 70/30 hold-out calibration are recorded in `bench/results/` (3-class accuracy 74.0%, abstention 6.2%, hold-out ECE 0.214 → 0.063); these numbers describe this dataset and model, not a general accuracy guarantee.
- macOS builds are ad-hoc signed and not notarized; distribution requires a Developer ID identity and notarization. Windows binaries are unsigned and may trigger SmartScreen.

## Benchmark

`bench/` contains a 9-case real-UI sanity benchmark and a reproducible 354-case labelled dataset (classified by app type / evidence type / failure mode):

```bash
python3 bench/run_bench.py --model qwen3-vl-4b          # 9-case sanity
python3 bench/build_dataset.py                         # rebuild 354 synthetic-evidence cases
python3 bench/evaluate_dataset.py --inventory-only     # integrity inventory
python3 bench/evaluate_dataset.py --self-test          # metric math self-test (synthetic, NOT model accuracy)
python3 bench/run_dataset.py --model qwen3-vl-4b       # real predictions once a model is available
```

Each case's runId, verdict, reasons, and duration are written to `bench/results/`. Real `qwen3-vl-4b` predictions for all 354 cases are in `bench/results/predictions-qwen3-vl-4b.jsonl`: 3-class accuracy **74.0%** (262/354), abstention 6.2%, pass recall 96.2%, fail recall 93.4%, uncertain recall 21.8%; hold-out calibration lowers ECE from 0.214 to 0.063. The evidence is deterministic synthetic UI/audio/video, so these are dataset-specific results; see [bench/README.md](bench/README.md) for the full tables, limitations, annotation format and commands.

## Roadmap

- Extend real-model evaluation to real-application screenshots, more models, and harder failure modes (the 354-case synthetic dataset, hold-out calibration and consistency/CV smoke checks are done).
- Installers and auto-update (Windows installer, Linux AppImage / deb).
- English translation of the remaining Chinese design docs.

## Documentation

- Index: [docs/README.md](docs/README.md)
- [v0.3.0 notes (zh)](docs/0.3.0-任务交付说明.md) (monitor-flow refactor, auto title, local-time history fix)
- [v0.2.3 task delivery notes](docs/0.2.3-任务交付说明.md) (354-case dataset, calibration, consistency, batch, exit codes, CI templates, Pytest/Playwright plugins, cross-validation)
- [v0.2.2 release notes](docs/0.2.2-更新说明.md) (bundled runtime)
- [MCP protocol (EN)](docs/mcp-protocol.en.md) · [MCP protocol (ZH)](docs/VouchLens-MCP操作协议.md)
- [Benchmark](bench/README.md) · [Launch checklist](docs/launch-checklist.md)
- Full history: [CHANGELOG.md](CHANGELOG.md)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Issues and PRs are welcome; when reporting a misjudgement, include your OS version, CPU architecture, selected model, and a sample evidence file.

If VouchLens helps your agent workflow, a ⭐ helps other developers find it. Repository description, topics, and release cadence suggestions live in [docs/launch-checklist.md](docs/launch-checklist.md).

## License

[MIT](LICENSE) © 2026 NONe1010-baaw.

VouchLens is a local testing aid: verdicts are model judgements, not guarantees; you remain responsible for the final conclusion.
