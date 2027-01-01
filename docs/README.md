# VouchLens documentation

VouchLens 0.3.0 is a native Rust + Slint application for macOS, Windows, and Linux.

| Document | Language | What it covers |
| --- | --- | --- |
| [0.2.1 更新说明](0.2.1-更新说明.md) | ZH | Rust + Slint 0.2.1, clear-history, refreshed screenshots and docs |
| [0.2.2 更新说明](0.2.2-更新说明.md) | ZH | Bundled llama-server / ffmpeg / ffprobe runtime, three-platform packaging |
| [0.2.3 任务交付说明](0.2.3-任务交付说明.md) | ZH | 354-case benchmark, calibration, consistency, batch, exit codes, CI templates, plugins, cross-validation |
| [0.3.0 更新说明](0.3.0-任务交付说明.md) | ZH | Two-phase screen/window monitor flow, auto title, local-time history, permissions |
| [MCP protocol — English reference](mcp-protocol.en.md) | EN | Transports, 11 tools, verdict shape, errors, concurrency, security, client config |
| [MCP 操作协议](VouchLens-MCP操作协议.md) | ZH | Full design spec: schemas, examples, verification plan |
| [基准评测](../bench/README.md) | EN | 354-case labelled dataset, real qwen3-vl-4b predictions, calibration, 9-case real-UI sanity benchmark |
| [Agent usage examples](../examples/agent-usage.md) | EN | Minimal MCP judge loop and practical tips |
| [发布与曝光清单](launch-checklist.md) | ZH | Repository metadata, release steps, launch channels |

Screenshots (real 0.3.0 UI, clean demo data only; the Test page is now the「监视判定」monitor flow):

- `截图-0.3-主窗口.png` — Monitor judge page (「监视判定」, target list, expectation, main button)
- `截图-0.3-记录页.png` — History & result detail, including the Clear history button
- `截图-0.3-设置-模型管理.png` — Settings · Models (Qwen3-VL-4B, LFM3-Omni-2B, Qwen3.5-4B)
- `截图-0.3-设置-AI接入.png` — Settings · MCP configuration (11 tools)
- `截图-0.3-设置-高级.png` — Settings · Advanced, including monitor interval / max frames / max seconds

The 0.2.2 screenshots (`截图-0.2-*.png`) are kept as static evidence for the 9-case benchmark in `bench/cases.json`.
