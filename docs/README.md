# VouchLens documentation

The project moved to Rust + Slint in v0.2.0; older design documents below were written for the SwiftUI 0.0.x line and remain for historical/reference purposes.

| Document | Language | What it covers |
| --- | --- | --- |
| [0.2.0 更新说明](0.2.0-更新说明.md) | ZH | Rust + Slint native rewrite, three-platform CI/release, verification record |
| [MCP protocol — English reference](mcp-protocol.en.md) | EN | Transports, 9 tools, verdict shape, errors, concurrency, security, client config |
| [MCP 操作协议](VouchLens-MCP操作协议.md) | ZH | Full design spec: schemas, examples, verification plan |
| [模块接口契约](模块接口契约.md) | ZH | Module boundaries, types and contracts between targets |
| [0.0.1 验证报告](0.0.1-验证报告.md) | ZH | Initial verification report (CLI, MCP, UI, models) |
| [0.0.2 更新说明](0.0.2-更新说明.md) | ZH | Video sampling / OOM fix, permissions removal |
| [0.0.3 更新说明](0.0.3-更新说明.md) | ZH | Rename to VouchLens, data migration, release workflow |
| [VouchLens 界面重构方案](VouchLens界面重构方案.md) | ZH | UI redesign notes |
| [界面预览.html](界面预览.html) | ZH | Static HTML preview of the UI (open in a browser) |
| [基准评测](../bench/README.md) | EN | 9-case labelled mini benchmark and harness |
| [Agent usage examples](../examples/agent-usage.md) | EN | Minimal MCP judge loop and practical tips |
| [发布与曝光清单](launch-checklist.md) | ZH | Repository metadata, release steps, launch channels |

Screenshots (real 0.0.1 UI):

- `截图-0.0.1-主窗口.png` — bench / main window
- `截图-0.0.1-记录页.png` — history & result detail
- `截图-0.0.1-设置-模型与权限.png` — settings (0.0.1 still showed permission rows; removed in 0.0.2)
- `预览-*.png` — HTML mockups used during the UI redesign