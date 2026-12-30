# TestLens documentation

Most original design docs are written in Chinese; a short English reference is available
for the protocol.

| Document | Language | What it covers |
| --- | --- | --- |
| [MCP protocol — English reference](mcp-protocol.en.md) | EN | Transports, 9 tools, verdict shape, errors, concurrency, security, client config |
| [MCP 操作协议](TestLens-MCP操作协议.md) | ZH | Full design spec: schemas, examples, verification plan |
| [模块接口契约](模块接口契约.md) | ZH | Module boundaries, types and contracts between targets |
| [0.0.1 验证报告](0.0.1-验证报告.md) | ZH | Initial verification report (CLI, MCP, UI, models) |
| [0.0.2 更新说明](0.0.2-更新说明.md) | ZH | Video sampling / OOM fix, permissions removal |
| [TestLens 界面重构方案](TestLens界面重构方案.md) | ZH | UI redesign notes |
| [界面预览.html](界面预览.html) | ZH | Static HTML preview of the UI (open in a browser) |
| [基准评测](../bench/README.md) | EN | 9-case labelled mini benchmark and harness |

Screenshots (real 0.0.1 UI):

- `截图-0.0.1-主窗口.png` — bench / main window
- `截图-0.0.1-记录页.png` — history & result detail
- `截图-0.0.1-设置-模型与权限.png` — settings (0.0.1 still showed permission rows; removed in 0.0.2)
- `预览-*.png` — HTML mockups used during the UI redesign