# VouchLens MCP Protocol (English reference)

VouchLens exposes a **Model Context Protocol (MCP)** server so AI agents can ask the local
judge for a verdict on evidence they collected. VouchLens never operates the software
under test itself — the agent drives the app and produces screenshots / audio / video,
and VouchLens returns `pass` / `fail` / `uncertain` per checkpoint plus a report.

> The complete Chinese design document with every JSON schema and example lives in
> [`VouchLens-MCP操作协议.md`](VouchLens-MCP操作协议.md). This page is a practical English
> summary of what version 0.3.0 implements (Rust + Slint, macOS / Windows / Linux).

## Transports

| Entry point | How |
| --- | --- |
| **stdio bridge** (recommended) | `vouchlens-mcp` — one JSON-RPC message per line. Reads the control token from `control.json` in the platform data directory; if the app is not running it spawns `vouchlens-app --headless` from the same directory (hidden console on Windows) and waits for the local port. |
| **Streamable HTTP** | `POST http://127.0.0.1:11436/mcp` with `Authorization: Bearer <token>` from `control.json`. Loopback only. |

Both entries forward to the single app process (`Coordinator`), so runs started over
MCP and runs started from the UI share the same queue, SQLite store and history view.

Protocol versions: **2026-07-28** (stateless: each request carries
`params._meta["io.modelcontextprotocol/protocolVersion"]` and
`clientCapabilities`; `server/discover`; responses carry `resultType`) and the
legacy **2025-11-25 / 2025-06-18** `initialize` handshake. Over HTTP the request must
also send `MCP-Protocol-Version`, `Mcp-Method` and (for `tools/call` / `resources/read`)
`Mcp-Name`; a missing or mismatched header returns `-32020 HeaderMismatch`.
Unsupported versions return `-32022`.

## Tools (fixed order, 11)

| Tool | Purpose |
| --- | --- |
| `vouchlens_status` | Engine state, active run, model availability, MCP status. Read-only. |
| `vouchlens_judge` | Submit `expectation` (required), `title`, `steps`, optional `checkpoints[]` (max 12), `evidence[{path, note}]`, `model`, optional `validation` cross-validation policy, `wait_seconds` (0–50, default 20). Returns `JudgementResult`; if not finished, returns `runId` + `next` hint. |
| `vouchlens_judge_batch` | Submit up to 128 cases with `parallel` 1–4 (default 1), shared `model`, optional `validation`; each case has `expectation`, `title`, `steps`, `checkpoints[]`, `evidence[]`. Returns `runIds[]` and per-case `results[]`. |
| `vouchlens_consistency` | Repeat the same case 2–5 times (`repeats`, default 3) or analyze existing `runIds[]`; returns agreement, verdict distribution, entropy and unstable checkpoints. |
| `vouchlens_run_wait` | Wait for a run (`runId`, `wait_seconds` 0–55, default 30). |
| `vouchlens_run_get` | Fetch a run immediately (`runId`, `include_raw`). Works for UI-started runs too. |
| `vouchlens_run_cancel` | Cancel a queued/running run. Same path as the UI's cancel button. |
| `vouchlens_history_list` | Paginated history (`limit`, `offset`, `verdict`, `model`, `source`, `since`). |
| `vouchlens_report_get` | Full report (`format=markdown` default, or `json`). |
| `vouchlens_models_list` | Model readiness, file sizes, capabilities, licences, download progress. |
| `vouchlens_models_download` | Download a model by `modelId` using `Resources/model_link.json` (resume, size + SHA-256 check, source fallback). |

Tool results contain `content: [{type: "text", text}]` for the model and a
`structuredContent` JSON object for programs. Tool-level failures use
`isError: true` with `structuredContent.error = {code, message, hint?, details?}`.

### Verdict shape

```json
{
  "runId": "A6E5B89B",
  "status": "completed",
  "verdict": "fail",
  "summary": { "passed": 1, "failed": 1, "uncertain": 0, "total": 2 },
  "checkpoints": [
    { "index": 1, "name": "…", "verdict": "pass", "confidence": 0.95,
      "rawConfidence": 0.95, "confidenceCalibrated": false,
      "reason": "…", "evidence": ["shot-01.png"] }
  ],
  "evidence": [ { "kind": "image", "label": "shot-01.png", "path": "…", "detail": "1200×800" } ],
  "model": { "id": "qwen3-vl-4b", "displayName": "Qwen3-VL-4B-Instruct" },
  "durationSec": 12.4,
  "reportPath": "…/runs/A6E5B89B/report.md"
}
```

Overall verdict: any checkpoint `fail` → `fail`; all `pass` → `pass`; otherwise
`uncertain`. While a run is still going, `verdict` is `null` and a `next` field points
to `vouchlens_run_wait`.

## Resources (read-only)

`vouchlens://status`, `vouchlens://models`, `vouchlens://runs`,
`vouchlens://runs/{runId}/report`, `vouchlens://runs/{runId}/result`.

## Tool error codes

`invalid_argument`, `empty_expectation`, `file_not_found`, `unsupported_media`,
`file_too_large`, `model_unavailable`, `model_not_downloadable`, `busy`, `queue_full`,
`run_not_found`, `download_in_progress`, `download_failed`, `engine_failed`,
`cancelled`, `internal_error`.

Protocol-level JSON-RPC errors: `-32601` unknown method, `-32602` invalid params / missing
`_meta` / missing resource, `-32603` internal, `-32020` header mismatch, `-32022`
unsupported protocol version.

## Concurrency and state

- One judge at a time (single `llama-server`); FIFO queue holds 4 more; the 6th returns
  `queue_full` with the current `activeRunId`. Runs get a `runId` immediately even while
  queued.
- No MCP sessions: state is passed explicitly with `runId` / `modelId`.
- One model download at a time; downloads do not block judging.
- Runs persist in `db.sqlite` under the platform data directory (`~/Library/Application Support/VouchLens` on macOS, `%APPDATA%\VouchLens` on Windows, `$XDG_DATA_HOME/VouchLens` or `~/.local/share/VouchLens` on Linux); a run interrupted by app termination is marked `failed` (`app_terminated`). The History page **Clear history** button wipes runs, reports, attachment copies, and the UI list together.

## Security boundaries

- Loopback only (`127.0.0.1`); every HTTP request requires the per-launch bearer token
  (32 random bytes, stored mode 0600, removed when the app quits).
- No shell, no arbitrary mouse/keyboard control. Ordinary judging (attachments) needs no
  OS permissions: evidence paths are only read and copied into the app's attachments
  directory. Only the UI monitor flow captures the screen (on macOS it requires the
  Screen Recording permission); MCP tools never capture the screen.
- Nothing is uploaded anywhere; the only outbound requests are model downloads from the
  URLs in `Resources/model_link.json`.

## Client configuration

```json
{
  "mcpServers": {
    "vouchlens": {
      "command": "/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp"
    }
  }
}
```

Platform paths: macOS `/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp`; Windows `<unzipped>\vouchlens-mcp.exe`; Linux `<unzipped>/vouchlens-mcp`. The same JSON is shown in **Settings › AI 接入**.

## Known gaps (0.3.0)

- `notifications/progress` and `prompts` are not implemented; poll with
  `vouchlens_run_wait` / `vouchlens_run_get`.
- `vouchlens_status` reports `permissions`: `microphone` and `accessibility` are always
  `not_required`; `screenRecording` is `required_for_monitor` on macOS,
  `not_required` on Windows and `tool_dependent` on Linux. Only the UI monitor flow
  uses the screen; `vouchlens_judge` with `title` omitted lets the model summarize a title.

## Specification links

- MCP 2026-07-28 changelog: <https://modelcontextprotocol.io/specification/2026-07-28/changelog>
- MCP 2026-07-28 basics: <https://modelcontextprotocol.io/specification/2026-07-28/basic>
- `server/discover`: <https://modelcontextprotocol.io/specification/2026-07-28/server/discover>
- Streamable HTTP transport: <https://modelcontextprotocol.io/specification/draft/basic/transports/streamable-http>