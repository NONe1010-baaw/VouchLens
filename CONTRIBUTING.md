# Contributing to VouchLens

Thanks for helping improve VouchLens.

## Development setup

```bash
git clone https://github.com/NONe1010-baaw/VouchLens.git
cd VouchLens
swift build --disable-sandbox       # compile all targets
swift test --disable-sandbox        # run unit tests (no model needed)
./build.sh                          # assemble build/VouchLens.app
```

Requirements: macOS 14+, Apple Silicon, Swift 6 toolchain, `llama-server`, `ffmpeg`, and optionally `whisper-cli`.

## Project layout

- `Sources/VTCore` — models, SQLite store, settings, paths, tool lookup
- `Sources/VTMedia` — image/audio/video preparation, whisper transcription
- `Sources/VTInfer` — model catalog/download, llama-server lifecycle, prompt + verdict parsing
- `Sources/VTMCP` — MCP protocol, tool catalog, dispatcher
- `Sources/VTEngine` — run queue, test runner, checkpoints, report writer, local control server
- `Sources/VTUI` — SwiftUI views and app state
- `Sources/VouchLensApp`, `Sources/VouchLensCLI`, `Sources/VouchLensMCP` — executables
- `Tests/VTEngineTests` — XCTest suite
- `docs/` — protocol, module contracts, release notes (Chinese)

## Guidelines

- Keep targets decoupled: `VTCore` must not import UI or inference code; new logic goes in the smallest target that owns it.
- No third-party dependencies unless discussed in an issue first.
- Add or update tests in `Tests/VTEngineTests` for behavior changes; `swift test` must pass without a model or llama-server installed.
- MCP tool names, argument names and error codes are a public contract — see `docs/VouchLens-MCP操作协议.md`. Don't change them without updating the doc and tests.
- Evidence and reports must stay local; do not add network calls other than model downloads.

## Reporting issues

When a verdict looks wrong, please include:

1. macOS version and chip (e.g. macOS 14.x, M2 16 GB)
2. VouchLens version and selected model
3. The expectation text and the evidence file (or a minimal reproduction) if you can share it
4. `~/Library/Logs/VouchLens/engine.log` tail and the `runId`

## Pull requests

- One topic per PR, with a short "what / why" description.
- Update `README.md` / `README.zh-CN.md` / `CHANGELOG.md` when user-facing behavior changes.