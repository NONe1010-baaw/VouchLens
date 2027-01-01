# VouchLens documentation

VouchLens 0.3.0 is a native Rust + Slint application for macOS, Windows, and Linux.

| Document | Language | What it covers |
| --- | --- | --- |
| [0.2.1 更新说明](0.2.1-更新说明.md) | ZH | Rust + Slint 0.2.1, clear-history, refreshed screenshots and docs |
| [0.2.2 更新说明](0.2.2-更新说明.md) | ZH | Bundled llama-server / ffmpeg / ffprobe runtime, three-platform packaging |
| [0.3.0 更新说明](0.3.0-任务交付说明.md) | ZH | Two-phase screen/window monitor flow, auto title, local-time history, permissions |
| [MCP protocol — English reference](mcp-protocol.en.md) | EN | Transports, 11 tools, verdict shape, errors, concurrency, security, client config |
| [MCP 操作协议](VouchLens-MCP操作协议.md) | ZH | Full design spec: schemas, examples, verification plan |
| [基准评测](../bench/README.md) | EN | 354-case labelled dataset, real qwen3-vl-4b predictions, calibration, 9-case real-UI sanity benchmark |
| [Agent usage examples](../examples/agent-usage.md) | EN | Minimal MCP judge loop and practical tips |
| [发布与曝光清单](launch-checklist.md) | ZH | Repository metadata, release steps, launch channels |

Screenshots (real 0.2.2 UI, clean demo data only; since 0.3.0 the Test page is the「监视判定」page):

- `截图-0.2-主窗口.png` — Test page
- `截图-0.2-记录页.png` — History & result detail, including the Clear history button
- `截图-0.2-设置-模型管理.png` — Settings · Models
- `截图-0.2-设置-AI接入.png` — Settings · MCP configuration
- `截图-0.2-设置-高级.png` — Settings · Advanced
