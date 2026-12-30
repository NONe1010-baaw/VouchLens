# Using VouchLens from an MCP agent

VouchLens is a **judge**, not an operator. An agent collects evidence first (screenshot, audio clip, screen recording), then asks VouchLens for a verdict.

## Minimal loop

1. `vouchlens_status` — check engine, model readiness and queue state.
2. `vouchlens_judge` — pass `expectation` (what should be true, in plain language), optional `title` / `steps` / `checkpoints`, `evidence: [{ path, note }]` with local file paths, and optionally `model` / `wait_seconds`.
3. If the returned result is still running, call `vouchlens_run_wait` with the returned `runId` (or poll `vouchlens_run_get`).
4. Read `verdict` (`pass` / `fail` / `uncertain`), `summary` and each checkpoint's `verdict` + `reason`. Fetch the full Markdown report with `vouchlens_report_get`.

## Practical tips

- Be concrete in `expectation`: name the labels, numbers and states you expect to see ("a green 'Saved' toast at the top"), not vague goals ("the save works").
- Screenshots prove static states; click outcomes and flows need a recording or several screenshots as separate evidence items.
- `qwen3-vl-4b` is the default for images. Use `lfm3-omni-2b` when audio matters (short clips up to ~20 s).
- Crop small text regions before judging if the UI is dense.
- Treat `uncertain` as "not enough evidence": capture better evidence or verify manually; do not silently turn it into a pass.

## Example result shape

```json
{
  "runId": "A6E5B89B",
  "status": "completed",
  "verdict": "pass",
  "summary": { "passed": 1, "failed": 0, "uncertain": 0, "total": 1 },
  "checkpoints": [
    { "index": 1, "name": "…", "verdict": "pass", "confidence": 0.92,
      "reason": "…", "evidence": ["shot-01.png"] }
  ]
}
```

Full field definitions, error codes and resource URIs: [docs/mcp-protocol.en.md](../docs/mcp-protocol.en.md) · [docs/VouchLens-MCP操作协议.md](../docs/VouchLens-MCP操作协议.md).
