# Changelog

## 0.3.0 — 2027-01-01

- **Two-phase screen / window monitor flow** — the main window now monitors the full screen or a chosen app window instead of judging uploaded attachments. Capture runs on a paced interval (default 5 s, capped at 8 frames / 60 s, configurable 2–20 frames / 10–600 s) with **no model loaded**; pressing「结束并判定」(or hitting a cap) loads the omni model under 4B (`lfm3-omni-2b`, 2.2B) to write an observation log over all captured frames, then stops it and loads the main model (`qwen3-vl-4b`) which judges each checkpoint once with the **raw keyframes** (up to 6, first/last included), the observation log (timeline reference only) and the expectation. Single engine, single model: no back-and-forth switching. Evidence frames (`帧N@mm:ss.s`) and the observation log (`runs/<runId>/observation.md`) are kept and embedded in `report.md`.
- **New `monitor.rs`** — monitor targets (`全屏` + on-screen app windows via `CGWindowListCopyWindowInfo` on macOS, excluding the app itself and tiny panels), frame capture (`screencapture` full screen / `-l <windowId>` on macOS, PowerShell `CopyFromScreen` on Windows, `grim`/`import`/`scrot` fallback on Linux) and paced capture with stop/cancel support. Per-window monitoring is macOS only; Windows/Linux use the full screen.
- **New CLI `vouchlens watch`** — `--expect` required; `--target screen|window`, `--window-id`, `--app`, `--list-targets`, `--frames`, `--seconds`, `--interval-ms`, `--json`, `--quiet`; exit codes match `run`.
- **Auto title** — when the title is empty (UI monitor flow, `vouchlens run`/`watch` without `--title`, MCP `vouchlens_judge` without `title`), the main model summarizes a 6–16 character title after judging; the model output is cleaned/validated and falls back to the first expectation line; existing titles are never overwritten.
- **History time display fixed** — the UI's `short_time()` sliced the stored UTC timestamp and showed it as local time (8 hours behind in Beijing); it now converts to the local timezone via `models::display_local_short()`. Storage, MCP and CLI time formats stay UTC. `report.md` was already local and is unchanged.
- **Prompts & verdict parsing** — judge prompt no longer contains the `pass|fail|uncertain` pipe template (small models echoed it verbatim) and adds observation-log caveats; new observe/title prompts; `verdict::parse` tolerates pipe-joined verdicts by taking the first valid token; `models`/`catalog` gain `monitor_model()` / `main_model()` and `MonitorInfo` on runs.
- **UI** — Test page rebuilt as「监视判定」: target list with refresh, expectation/steps, model status line, progress, Cancel + main button (开始监视 → 结束并判定 → 判定中…); Settings › Advanced adds monitor interval / max frames / max seconds; the stale "9 tools" line now lists all 11 MCP tools.
- **Permissions & signing** — README no longer claims "zero OS permissions": ordinary judging still needs none, macOS needs Screen Recording only for the monitor flow; `build.sh` prefers `VouchLens Dev` → `StockMac Local Code Signing` → ad-hoc so the TCC grant survives reinstalls; `vouchlens_status.permissions.screenRecording` reflects the platform.
- **MCP status/permissions** — `vouchlens_status.permissions` now reports `screenRecording`: `required_for_monitor` (macOS) / `not_required` (Windows) / `tool_dependent` (Linux); `vouchlens_judge` title default is now empty (auto title).

## 0.2.3 — 2026-12-30

- **Release workflow reworked for unavailable hosted macOS runners** — GitHub-hosted macOS runners are rejected/never scheduled for this account (`macos-14` → "configuration not supported", `macos-15` stays queued), which silently blocked the whole release because `publish` waited on the macOS matrix job. `release.yml` now builds Windows and Linux on hosted runners, picks up the locally built macOS arm64 package (`VouchLens-<tag>-macOS-arm64.zip` + `.sha256`) from a `release-macos-<tag>` staging branch in a separate `macos-asset` job, and publishes the release as soon as the Windows/Linux builds finish even if no macOS package is staged.
- **License switched to standard MIT** — `LICENSE` is now the unmodified MIT text (© 2026 NONe1010-baaw); `Cargo.toml` (`license = "MIT"`), Playwright/Pytest plugin manifests, `Resources/Info.plist`, `THIRD-PARTY-NOTICES.md` and both READMEs updated. The previous custom MITNC-1.0 (No Claude clause) is retired so GitHub detects the license and downstream users/registries have no ambiguity.
- **Windows CI fix** — `scripts/fetch_runtime.py` now reconfigures stdout/stderr to UTF-8 (the English `windows-latest` runner uses cp1252 and raised `UnicodeEncodeError` on the Chinese/`▸` status lines), and both workflows set `PYTHONUTF8=1` / `PYTHONIOENCODING=utf-8`; this addresses the `Stage bundled runtime` failure that hit three consecutive Windows CI runs.
- **Docs consistency** — README (EN/ZH) and `docs/README.md` now say 11 MCP tools (matching `src/mcp.rs`), `Resources/Info.plist` reports version 0.2.3 (build 23) and the MIT copyright line.
- **Benchmark dataset expanded from 9 to 354 labelled cases** — deterministic Pillow/ffmpeg evidence (no generative model), classified by 11 app types / 6 evidence types / 14 failure modes, with per-checkpoint labels; `bench/build_dataset.py`, `bench/run_dataset_batch.py`, `bench/evaluate_dataset.py`, `bench/calibrate_holdout.py` produce machine-readable confusion matrices, per-class precision/recall/F1, false-positive/negative rates, abstention/coverage, per-slice metrics and 70/30 hold-out calibration. A synthetic `--self-test` validates metric math and is explicitly marked `not_model_accuracy: true`.
- **Real 354-case `qwen3-vl-4b` results** — all 354 cases ran locally with no cloud API: 3-class accuracy 74.0% (262/354), abstention 6.2%, pass recall 96.2% / precision 82.5%, fail recall 93.4% / precision 63.5%, uncertain recall 21.8% / precision 100%. Hold-out (106 cases / 113 checkpoint samples): ECE 0.214 → 0.063, Brier 0.222 → 0.155. Known misses are mostly temporal/action/backend/hover/insufficient-evidence cases over-called as fail, and audio relies on local `whisper-cli` transcription. Consistency (3 cases × 3 repeats) is deterministic in all three; the uncertain case is deterministically wrong (3/3 fail). Cross-validation smoke: `require_all` and `escalate_on_disagreement` tested on 3 cases. Files: `bench/results/{predictions-qwen3-vl-4b.jsonl,dataset-metrics-qwen3-vl-4b.json,calibration-holdout-qwen3-vl-4b.json,calibration-report-qwen3-vl-4b.json,consistency-*.json,crossvalidation-*.json}` and `bench/calibration-qwen3-vl-4b.json`.
- **Confidence calibration** — `vouchlens calibrate` fits a PAVA isotonic map with reliability bins and ECE; `calibrationFile` setting / CLI `--calibration` / MCP apply it per checkpoint, exposing `rawConfidence`, calibrated `confidence` and `confidenceCalibrated`. In-sample ECE is labelled as such; hold-out validation is recorded in `bench/results/calibration-holdout-qwen3-vl-4b.json` (ECE 0.214 → 0.063, Brier 0.222 → 0.155 on 113 held-out checkpoint samples), and a single CLI run verified the calibrated confidence path (`0.91（已校准）` with raw confidence retained in JSON/report).
- **Verdict consistency** — `vouchlens consistency` CLI and MCP `vouchlens_consistency` repeat a case 2–10 (CLI) / 2–5 (MCP) times and report overall/per-checkpoint agreement, entropy and unstable checkpoints.
- **Batch judging** — CLI `batch --file` and MCP `vouchlens_judge_batch` support multi-checkpoint + multi-evidence batches (max 128 cases, 12 checkpoints/case), synchronous worker pool with `parallel 1–4` (default 1) and llama-server `--parallel` slots; batch is exclusive and cancellable; aggregation exit codes 0/1/2/3.
- **CLI exit-code semantics** — `run`: 0 pass, 1 fail, 2 uncertain, 3 execution/config error, 64 usage error; CLI runs now save to the shared SQLite store so UI/CLI/MCP history stays consistent.
- **CI + test-framework integrations** — reusable GitHub Actions workflows (`.github/workflows/vouchlens-selftest.yml`, `vouchlens-judge.yml`), GitLab CI templates (`ci/`), Pytest plugin (`plugins/pytest`) and Playwright fixture + reporter (`plugins/playwright`) that screenshot failures and run the local judge.
- **Multi-model cross-validation** — `require_all` and `escalate_on_disagreement` policies supported by settings/UI, CLI (`--verify-models`, `--verify-policy`, `--escalate-model`) and MCP (`validation`); disagreements remain uncertain, never silently binarized.
- **UI parity** — Settings › Advanced adds calibration file, batch slots, cross-validation models/policy/escalation model; max checkpoints raised from 6 to 12.
- **Tests** — 21 library tests + CLI contract (`tests/cli_contract.rs`) + store/runtime integration tests; Python core unittest (4) and Node `node --test` (3) for plugins; dataset integrity check passes.

## 0.2.2 — 2026-12-30

- **Bundled runtime** — release packages now ship `llama-server` (llama.cpp `b13810`), `ffmpeg`, and `ffprobe` with their shared libraries; users no longer install them separately.
- **Runtime lookup** — the app prefers its bundled `runtime/bin` (`VouchLens.app/Contents/Resources/runtime/bin` on macOS, next to the executable on Windows/Linux) before `PATH`; explicit paths in Settings still override.
- **Packaging** — new `scripts/fetch_runtime.py` downloads, caches, verifies SHA-256, and stages runtime binaries for macOS arm64, Windows x64, and Linux x64; `build.sh` and the Windows/Linux CI + Release workflows call it.
- **Licenses** — added `THIRD-PARTY-NOTICES.md` and `Resources/licenses/` (GPL-3.0, llama.cpp MIT).
- **Tests** — added `tests/runtime_lookup.rs`.
- **Docs/screenshots** — README (EN/ZH), MCP docs, screenshots, launch checklist, demo script, and benchmark refreshed for 0.2.2. Models are still downloaded in-app (about 3.1 GB); `whisper-cli` stays optional.

## 0.2.1 — 2026-12-30

- **History page: Clear history button** — one click wipes the local SQLite `runs`/`cases` tables,
  report and attachment copies under the data directory, the in-memory run cache, and the UI list /
  selected result. Disabled while a run is active or queued; reports the cleared count.
- **UI fixes** — dynamic footer version (`v0.2.1 · Rust + Slint · 三平台`, replacing hardcoded
  `v0.1.0`); model switch button label `模型名 · 切换`; higher-contrast status pills in Settings.
- **Repository cleanup** — removed legacy SwiftUI-era screenshots, HTML preview, old design and
  verification docs, and the `.build/` Swift build directory; refreshed EN/ZH README, banner and
  social preview copy, MCP docs, launch checklist, SECURITY, issue/PR templates, example MCP config,
  `.gitignore`, `demo.sh`, and the 9-case benchmark for the Rust + Slint three-platform 0.2.1 UI.
- **Fresh screenshots** — Test, History (with Clear history button), Settings Models/MCP/Advanced,
  captured from the real 0.2.1 build with clean demo data only.
- Tests: 8 library tests + 1 integration test `tests/clear_history.rs` (DB rows and local
  `runs/` + `attachments/` files removed together).

## 0.2.0 — 2026-12-30

- **Native cross-platform rewrite in Rust + Slint** (zero WebView, no Electron/Tauri, no async runtime):
  one codebase now builds `vouchlens-app`, `vouchlens` (CLI), and `vouchlens-mcp` (stdio bridge) for
  **macOS, Windows, and Linux** from `src/` + `ui/app.slint`.
- **macOS** app bundle (`build.sh`) updated to the Rust binaries; bundle minimum bumped to macOS 13.
  **Windows** builds are GUI-subsystem (no console window) and use `CREATE_NO_WINDOW` / `taskkill` for
  child processes; **Linux** follows XDG paths (`~/.local/share/VouchLens`) and resolves tools from `PATH`.
- Ported all core behavior from Swift: local llama-server lifecycle, image/audio/video evidence prep
  (`ffmpeg`/`ffprobe`, optional `whisper-cli`), checkpoint splitting, verdict parsing with truncation
  repair, SQLite history (reads existing Swift-created `db.sqlite`), model catalog + `Resources/model_link.json`
  resumable multi-mirror downloader, coordinator queue (1 running / 4 queued), 9 MCP tools + resources,
  local control server on `127.0.0.1:11436`, and the three-page Slint UI (Test / History / Settings).
- **Three-platform CI and Release workflows** (`macos-15`, `windows-latest`, `ubuntu-22.04`) with native
  packaging: macOS app zip, Windows x64 zip, Linux x64 tar.gz, plus SHA-256 files.
- Added Rust unit tests for verdict parsing (fenced JSON, Chinese verdicts, truncated output) and
  checkpoint splitting (Chinese step markers, caps, fallback); fixed two edge-case bugs surfaced by them.
- Removed the legacy Swift sources from `main` (preserved in tags `v0.0.2` / `v0.0.3`).
- Verified locally on macOS arm64: `cargo test` (7 tests), `cargo build --release` (app ~11 MB,
  CLI/MCP ~2 MB), CLI and MCP end-to-end judgements with `qwen3-vl-4b` against bundled evidence,
  legacy history listing, and brief GUI launch.

## 0.0.3 — 2026-12-30

- **Renamed from TestLens to VouchLens** across the app, Swift targets, CLI (`vouchlens`),
  MCP bridge (`vouchlens-mcp`), MCP tools/resources, bundle id (`com.vouchlens.desktop`),
  environment variables (`VOUCHLENS_*`), docs and screenshots references.
- **One-time data migration** when upgrading from the old name: `~/Library/Application Support/TestLens`,
  `~/Library/Logs/TestLens` and the old `UserDefaults` settings key are moved/read automatically
  on first launch.
- Public-release preparation: bilingual README (EN/ZH), CONTRIBUTING, SECURITY, issue/PR templates,
  GitHub Actions CI (macos-15), `.gitattributes`.
- `ToolLocator`: `llama-server`, `ffmpeg` and `whisper-cli` are resolved from `PATH` and common
  install directories when only a command name is configured (explicit paths still work).
- `build.sh`: `SIGN_ID` environment override, ad-hoc fallback.
- `bench/`: 9-case labelled mini benchmark + runner; first `qwen3-vl-4b` run: 7/9
  (pass 4/4, fail 1/3, uncertain 2/2) recorded in `bench/results/`.
- English MCP protocol reference (`docs/mcp-protocol.en.md`), docs index and 0.0.3 notes.
- Presentation & distribution: README banner/badges/comparison table, 60-second `demo.sh`,
  `assets/social-preview.png`, `examples/` (MCP config + agent usage), `docs/launch-checklist.md`,
  and a tag-triggered Release workflow that attaches the zipped app + SHA-256.

## 0.0.2 — 2026-12-29

- **Fix llama-server 500** (`failed to process mtmd chunk` / Metal out of memory) on long video evidence: `qwen3-vl-4b` and `qwen3.5-4b` now sample video into ≤6 frames with a 16k context instead of feeding video natively; `lfm3-omni-2b` keeps native video up to 20 s. A 5xx during a run restarts the engine and retries once.
- **Inject a merged `PATH`** into `llama-server` (including `/opt/homebrew/bin`) so `ffprobe` resolves when launched from Finder.
- **No system permissions required** — remove permission prompts/banners; VouchLens only reads evidence files passed in.
- **Model guidance** in `vouchlens_judge`: prefer `qwen3-vl-4b` for images, `lfm3-omni-2b` for audio/recordings with sound, crop small text first.
- Version bump to 0.0.2 (app, CLI, MCP server version, tests).

## 0.0.1 — 2026-12-28

- First working release: SwiftUI app, CLI (`vouchlens`), MCP stdio bridge (`vouchlens-mcp`) and local HTTP control server; image/audio/video judging with on-device `llama-server` models; SQLite history; model integrity check + resumable multi-source download; Markdown/JSON reports.

See `docs/` for the full Chinese release notes and verification reports.