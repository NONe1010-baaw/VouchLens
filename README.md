# VouchLens

<img src="assets/banner.svg" alt="VouchLens — local, offline acceptance judging for AI-built software" width="100%">

[![CI](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml/badge.svg)](https://github.com/NONe1010-baaw/VouchLens/actions/workflows/ci.yml)
![macOS 14+](https://img.shields.io/badge/macOS-14%2B-111827?logo=apple&logoColor=white)
![Swift 6](https://img.shields.io/badge/Swift-6-F05138?logo=swift&logoColor=white)
![MCP server](https://img.shields.io/badge/MCP-server-0f766e)
![Benchmark 7/9](https://img.shields.io/badge/mini--benchmark-7%2F9-0ea5e9)
![License MITNC-1.0](https://img.shields.io/badge/license-MITNC--1.0-6b7280)

**Local, offline, vision-based acceptance judging for AI-built software.** Give VouchLens an expected outcome plus evidence (screenshots, audio, screen recordings) and a ≤4B on-device multimodal model returns per-checkpoint **Pass / Fail / Uncertain** verdicts, reasons, confidence and a written report — with a built-in **MCP server** so any MCP-capable AI agent can call it as a tool.

[简体中文](README.zh-CN.md) · [Changelog](CHANGELOG.md) · [MCP Protocol (EN)](docs/mcp-protocol.en.md) · [Benchmark](bench/README.md)

![VouchLens main window (v0.0.1 UI)](docs/截图-0.0.1-主窗口.png)

<sub>UI screenshot from v0.0.1; the permission banners shown there were removed in v0.0.2.</sub>

## Why

Coding agents can write and refactor software faster than ever, but they still cannot reliably *see* whether the result is actually right. Classic assertions test DOM nodes and logs — not what a user sees. VouchLens fills that gap:

- **Runs entirely on your Mac.** No API keys, no uploads, no telemetry — models run through a local `llama-server` (default `Qwen3-VL-4B`).
- **Built for evidence, not just answers.** Every run gets a `runId`, per-checkpoint reasoning, a `report.md` and copied evidence files you can inspect later.
- **Built for agents.** A strict MCP server (9 tools + read-only resources) over stdio or local HTTP, using a random per-launch token.
- **Honest about uncertainty.** Three verdicts: `pass`, `fail`, and `uncertain` (including "not enough evidence").

## How it fits next to other tools

VouchLens does not click, type or drive your app. It is the **independent juror at the end of the loop**: an agent or a person collects evidence, VouchLens turns that evidence into a verdict with reasons that you can archive and audit.

| | Main job | Needs the app's DOM or code? | Runs offline? | What you get |
| --- | --- | --- | --- | --- |
| **VouchLens** | Judges evidence you already captured | No — just files | Yes, ≤4B on-device models | `pass` / `fail` / `uncertain`, reasons, confidence, report, MCP tools |
| [Midscene.js](https://github.com/web-infra-dev/midscene) | Drives and asserts web/app UI with a VLM | Works on the UI layer with its bridges | Needs a VLM (local or cloud) | Automation steps and assertions |
| Playwright / Selenium | Scripted browser automation and DOM assertions | Yes | Yes | Test results, traces |
| Computer-use agents | Operate the UI end to end | No | Depends on the model | Actions and screenshots |

A typical loop: an agent builds your app → takes a screenshot (or records the flow) → calls `vouchlens_judge` over MCP → reads `pass` / `fail` / `uncertain` with per-checkpoint reasons → fixes what failed. Use it together with automation tools, not instead of them.

## Features

- **Verdicts with reasons** — each checkpoint carries a verdict, a natural-language reason, supporting evidence references and a confidence value; overall verdict is `fail` if any checkpoint fails, `pass` if all pass, otherwise `uncertain`.
- **Images, audio and video** — images are resized to a configurable long edge; video is either sampled into frames or, for models that support it (LFM3-Omni-2B, ≤20 s), fed natively including audio; audio can be transcribed with `whisper-cli` when the selected model cannot listen directly.
- **Model manager** — models are described in [`Resources/model_link.json`](Resources/model_link.json) with exact byte sizes and SHA-256; the app checks them on launch and can download missing files with resume support and multi-source fallback (`Doubao CDN → ModelScope → HuggingFace`).
- **Same database for humans and agents** — runs started from the UI and runs started over MCP land in the same SQLite store and history view (AI-triggered runs carry an `AI` badge).
- **No system permissions required** — VouchLens does not record your screen or use the microphone itself; it only reads the evidence files you pass in.
- **Zero third-party dependencies** — pure Swift/Foundation/SwiftUI/AppKit/SQLite; macOS 14+, Apple Silicon.

| Result & history | Settings |
| --- | --- |
| ![History](docs/截图-0.0.1-记录页.png) | ![Settings](docs/截图-0.0.1-设置-模型与权限.png) |

## Requirements

- macOS 14+ on Apple Silicon (built with Swift 6 toolchain, `swift-tools-version:6.0`)
- [`llama-server`](https://github.com/ggml-org/llama.cpp) — e.g. `brew install llama.cpp`
- `ffmpeg` (and `ffprobe`) — `brew install ffmpeg`
- Optional: `whisper-cli` + a `ggml` Whisper model for audio transcription — `brew install whisper-cpp`

VouchLens looks up `llama-server`, `ffmpeg` and `whisper-cli` by name in your `PATH`, `~/LocalEngines`, `/opt/homebrew/bin`, `/usr/local/bin` and `/opt/local/bin`, or you can set explicit absolute paths in **Settings › Advanced**.

## Quick start

```bash
git clone https://github.com/NONe1010-baaw/VouchLens.git
cd VouchLens

# Build VouchLens.app into ./build (ad-hoc signed by default; pass SIGN_ID="..." to use your own identity)
./build.sh

# Launch
open build/VouchLens.app        # or: ./build.sh --install  (copies to /Applications)

# Run unit tests
swift test --disable-sandbox
```

First run: open **VouchLens ▸ Settings… (⌘,)** → **Models** → download `Qwen3-VL-4B-Instruct` (~3.1 GB), or copy your own GGUF files into `~/models` following the paths in `Resources/model_link.json`.

### 60-second demo

Once `qwen3-vl-4b` is ready and `llama-server` is installed:

```bash
./demo.sh
```

It runs one real judgement on a screenshot that ships with the repo and prints the verdict, per-checkpoint reasons and the saved `runId`. Run the whole 9-case labelled mini benchmark with `python3 bench/run_bench.py --model qwen3-vl-4b`.

### CLI

```bash
.build/release/vouchlens models          # list models and whether they are ready
.build/release/vouchlens status          # engine status
.build/release/vouchlens run --expect "界面出现保存成功提示" --image /tmp/a.png --model qwen3-vl-4b
.build/release/vouchlens run --expect "..." --audio /tmp/a.wav --model lfm3-omni-2b --json
.build/release/vouchlens stop            # stop the local engine
```

### MCP (for AI agents)

Point any MCP client at the bundled stdio bridge:

```json
{
  "mcpServers": {
    "vouchlens": {
      "command": "/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp"
    }
  }
}
```

The bridge starts the app in the background (`open -g`, no focus stealing) if needed, then talks to its local control server on `127.0.0.1:11436` using the bearer token in `~/Library/Application Support/VouchLens/control.json`.

**Tools:** `vouchlens_status`, `vouchlens_judge`, `vouchlens_run_wait`, `vouchlens_run_get`, `vouchlens_run_cancel`, `vouchlens_history_list`, `vouchlens_report_get`, `vouchlens_models_list`, `vouchlens_models_download`.
**Resources:** `vouchlens://status`, `vouchlens://models`, `vouchlens://runs`, `vouchlens://runs/{runId}/report`, `vouchlens://runs/{runId}/result`.

English reference: [docs/mcp-protocol.en.md](docs/mcp-protocol.en.md). Full Chinese design spec with every schema and example: [docs/VouchLens-MCP操作协议.md](docs/VouchLens-MCP操作协议.md).

## Models

| id | Params | Capabilities | License | Files |
| --- | --- | --- | --- | --- |
| `qwen3-vl-4b` | 4B | text / image / video | Apache-2.0 | Qwen3VL-4B-Instruct Q4_K_M (2.50 GB) + mmproj F16 (836 MB) |
| `lfm3-omni-2b` | 2.2B | text / image / audio / video | LFM Open License | LFM3-Omni-2B Q4_K_M (1.10 GB) + mmproj Q8_0 (507 MB) |
| `qwen3.5-4b` | 4B | text / image / video | local only, not downloadable | bring your own GGUF |

## How it works

```
evidence (image / audio / video)
   │
   ├─ VTMedia   resize images · ffmpeg → 16 kHz wav · video frames or native video · whisper transcript
   ├─ VTInfer   model presets · model_link.json + SHA-256 downloader · llama-server lifecycle · prompt + verdict parser
   ├─ VTEngine  run queue (1 active, 4 queued) · test runner · checkpoint builder · report writer · local control server (MCP)
   ├─ VTMCP     tool catalog · MCP JSON-RPC dispatcher · HTTP header rules
   ├─ VTUI      SwiftUI app (bench / result / history / settings)
   ├─ VouchLensCLI   `vouchlens` CLI
   └─ VouchLensMCP   `vouchlens-mcp` stdio ↔ HTTP bridge
```

| Target | Role |
| --- | --- |
| `VTCore` | Models, SQLite `Store`, `AppSettings`, paths, `ToolLocator`, version |
| `VTMedia` | `ImagePrep`, `AudioPrep`, `VideoPrep`, `WhisperCLI` |
| `VTInfer` | `ModelCatalog`, `ModelLink`, `ModelDownloader`, `EngineManager`, `LlamaClient`, `Prompts`, `VerdictParser` |
| `VTMCP` | `ToolCatalog`, `MCPDispatcher`, `MCPHttpRules`, protocol types |
| `VTEngine` | `TestRunner`, `CheckpointBuilder`, `ReportWriter`, `RunCoordinator`, `EnvironmentInspector`, `ControlServer`, `AppControlService`, `ControlHub` |
| `VTUI` | `AppState`, `ContentView`, `BenchView`, `ResultView`, `HistoryView`, `SettingsWindow`, `Style` |
| `VouchLensApp` / `VouchLensCLI` / `VouchLensMCP` | App entry point, CLI, MCP stdio bridge |

### Where data lives

| Item | Location |
| --- | --- |
| Settings | `UserDefaults` key `VouchLens.settings.v1` |
| Run database | `~/Library/Application Support/VouchLens/db.sqlite` |
| Reports & evidence copies | `~/Library/Application Support/VouchLens/runs/<runId>/` |
| Control token | `~/Library/Application Support/VouchLens/control.json` (0600, removed on exit) |
| Engine log | `~/Library/Logs/VouchLens/engine.log` |
| Models | `~/models/` (configurable) |

## Limitations

- One judge at a time per machine (queue depth 4; a 6th concurrent request returns `queue_full`).
- Local 4B models are fast enough for spot checks and evidence-based acceptance, **not** designed as a CI gate at scale; expect seconds to tens of seconds per run depending on evidence size and model.
- Audio-on-video requires a model that natively listens (`lfm3-omni-2b`) or a local `whisper-cli` setup for other models.
- MCP `notifications/progress` and `prompts` are not implemented; poll with `vouchlens_run_wait` / `vouchlens_run_get`.
- Very large evidence (long videos) is sampled (≤6–8 frames by default) to stay within context limits.
- **Not calibrated**: confidence values are self-reported by the model. A 9-case sanity benchmark exists (see [Benchmark](#benchmark)), but there is no calibrated accuracy claim yet — see [Roadmap](#roadmap).

## Benchmark

`bench/` contains a 9-case labelled mini benchmark (pass / fail / uncertain, built from the
screenshots in `docs/`) and a runner:

```bash
python3 bench/run_bench.py --model qwen3-vl-4b
```

Results (runId, verdict, reason, duration per case) are written to `bench/results/`.
The first run on `qwen3-vl-4b` is recorded there — treat it as a sanity baseline, not a
calibrated accuracy claim (the cases are deliberately easy).

## Roadmap

- A larger labelled benchmark with harder screenshots, false-pass rate and breakdowns per model.
- Optional export/CI integration and batch runs.
- English translations of the Chinese design docs.

## Documentation

- Index: [docs/README.md](docs/README.md)
- [MCP protocol (English reference)](docs/mcp-protocol.en.md) · [MCP design spec (ZH)](docs/VouchLens-MCP操作协议.md)
- [Module contracts (ZH)](docs/模块接口契约.md)
- [Verification report 0.0.1 (ZH)](docs/0.0.1-验证报告.md) · [0.0.2 release notes (ZH)](docs/0.0.2-更新说明.md)
- [UI redesign notes (ZH)](docs/VouchLens界面重构方案.md) · [HTML preview](docs/界面预览.html)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Issues and PRs are welcome; please include your macOS version, chip, selected model and a sample evidence file when reporting misjudgements.

If VouchLens is useful for your agent workflow, a ⭐ helps other builders find it. Launch notes and repository metadata suggestions live in [docs/launch-checklist.md](docs/launch-checklist.md).

## License

[MITNC-1.0](LICENSE) (`LicenseRef-MITNC-1.0`) — MIT plus a **No Claude License** clause (the software may not be used by Anthropic or its products). © 2026 NONe1010-baaw.

VouchLens is a local testing aid; its verdicts are model judgements, not guarantees. You remain responsible for the final call.