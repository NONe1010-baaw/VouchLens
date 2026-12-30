# Changelog

## Unreleased

- Repository preparation for public release: bilingual README (EN/ZH), CONTRIBUTING, SECURITY,
  issue/PR templates, GitHub Actions CI, `.gitattributes`.
- `ToolLocator`: `llama-server`, `ffmpeg` and `whisper-cli` are resolved from `PATH` and common
  install directories when only a command name is configured (explicit paths still work).
- `build.sh`: `SIGN_ID` environment override, ad-hoc fallback.
- `bench/`: 9-case labelled mini benchmark + runner; first `qwen3-vl-4b` run: 7/9
  (pass 4/4, fail 1/3, uncertain 2/2) recorded in `bench/results/`.
- English MCP protocol reference (`docs/mcp-protocol.en.md`) and docs index.

## 0.0.2 — 2026-12-29

- **Fix llama-server 500** (`failed to process mtmd chunk` / Metal out of memory) on long video evidence: `qwen3-vl-4b` and `qwen3.5-4b` now sample video into ≤6 frames with a 16k context instead of feeding video natively; `lfm3-omni-2b` keeps native video up to 20 s. A 5xx during a run restarts the engine and retries once.
- **Inject a merged `PATH`** into `llama-server` (including `/opt/homebrew/bin`) so `ffprobe` resolves when launched from Finder.
- **No system permissions required** — remove permission prompts/banners; TestLens only reads evidence files passed in.
- **Model guidance** in `testlens_judge`: prefer `qwen3-vl-4b` for images, `lfm3-omni-2b` for audio/recordings with sound, crop small text first.
- Version bump to 0.0.2 (app, CLI, MCP server version, tests).

## 0.0.1 — 2026-12-28

- First working release: SwiftUI app, CLI (`testlens`), MCP stdio bridge (`testlens-mcp`) and local HTTP control server; image/audio/video judging with on-device `llama-server` models; SQLite history; model integrity check + resumable multi-source download; Markdown/JSON reports.

See `docs/` for the full Chinese release notes and verification reports.