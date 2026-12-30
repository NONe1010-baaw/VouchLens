# Contributing to VouchLens

Thanks for helping improve VouchLens.

## Development setup

```bash
git clone https://github.com/NONe1010-baaw/VouchLens.git
cd VouchLens
cargo build --release --locked      # build app, CLI, and MCP bridge
cargo test --locked                 # unit tests (no model needed)
./build.sh                          # macOS: assemble build/VouchLens.app
```

Requirements: stable Rust toolchain, `llama-server`, `ffmpeg`, and optionally `whisper-cli`.
On Linux install the desktop build dependencies listed in `.github/workflows/ci.yml`
(`libfontconfig1-dev libwayland-dev libxkbcommon-dev libx11-dev libxcb1-dev`, …).

## Project layout

- `src/models.rs`, `src/store.rs` — data models, SQLite store
- `src/settings.rs`, `src/paths.rs` — cross-platform settings and paths
- `src/catalog.rs`, `src/downloader.rs` — model presets and resumable downloader
- `src/media.rs`, `src/whisper.rs` — image/audio/video preparation, transcription
- `src/engine.rs`, `src/llama.rs` — llama-server lifecycle and HTTP client
- `src/runner.rs`, `src/checkpoint.rs`, `src/prompts.rs`, `src/verdict.rs` — judgement pipeline
- `src/coordinator.rs` — run queue shared by UI, CLI, and MCP
- `src/mcp.rs`, `src/control.rs`, `src/tools.rs` — MCP protocol, local control server, tool lookup
- `src/main.rs`, `ui/app.slint` — Slint desktop UI
- `src/bin/vouchlens.rs`, `src/bin/vouchlens-mcp.rs` — CLI and MCP stdio bridge
- `docs/` — protocol, release notes, design history

## Guidelines

- Keep modules decoupled: UI, inference, media, storage, and MCP each live in their own file;
  no WebView or async runtime dependencies.
- Add or update Rust unit tests for behavior changes; `cargo test --locked` must pass without a
  model or llama-server installed.
- MCP tool names, argument names and error codes are a public contract — see
  `docs/VouchLens-MCP操作协议.md`. Don't change them without updating the doc and tests.
- Evidence and reports must stay local; do not add network calls other than model downloads.
- Keep all three platforms (macOS, Windows, Linux) compiling — CI checks Windows and Linux; verify macOS locally with `cargo test --locked && ./build.sh`.

## Reporting issues

When a verdict looks wrong, please include:

1. OS and version, CPU architecture, and VouchLens version
2. Selected model and `llama-server` / `ffmpeg` versions
3. The expectation text and the evidence file (or a minimal reproduction) if you can share it
4. Engine log tail (`~/Library/Logs/VouchLens/engine.log`, `%LOCALAPPDATA%\VouchLens\logs\engine.log`,
   or `<data dir>/logs/engine.log`) and the `runId`

## Pull requests

- One topic per PR, with a short "what / why" description.
- Update `README.md` / `README.zh-CN.md` / `CHANGELOG.md` when user-facing behavior changes.
