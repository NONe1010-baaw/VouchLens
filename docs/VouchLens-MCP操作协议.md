# VouchLens MCP 操作协议（0.3.0）

VouchLens 是 **AI 软件验收的判定器**：AI 测试代理负责操作被测软件、产出证据；VouchLens 用本机 ≤4B 多模态模型对证据逐检查点给出 **通过 / 不通过 / 存疑** 与报告。界面手动判定与 MCP / CLI 判定共用同一个 SQLite 库与记录页。

实现位于 Rust + Slint 三平台代码库（`src/mcp.rs`、`src/control.rs`、`src/bin/vouchlens-mcp.rs`），同一套代码编译到 macOS、Windows、Linux。

## 1. 架构

```
MCP Client（AI Agent）
   │  A. stdio（推荐）
   ▼
vouchlens-mcp（stdio 桥）
   │  POST http://127.0.0.1:11436/control/<tool>  Authorization: Bearer <token>
   ▼
vouchlens-app（桌面界面；未运行时由桥自动以 --headless 启动）
   ├─ Coordinator：排队 / 等待 / 取消（界面「监视判定」共用）
   ├─ Store：db.sqlite + runs/<runId>/report.md ←→ 界面「记录」
   ├─ EngineManager → llama-server 127.0.0.1:11435
   └─ Resources/model_link.json → 模型检查与下载
   │
   └─ B. Streamable HTTP：POST http://127.0.0.1:11436/mcp
```

- **唯一执行者**：引擎、数据库、模型下载、排队都在 `vouchlens-app` 进程里；stdio 桥只做转发。
- **自动拉起**：桌面端未运行时，`vouchlens-mcp` 启动同目录的 `vouchlens-app --headless`（Windows 使用 `CREATE_NO_WINDOW` 隐藏窗口，不抢焦点），等待控制端口就绪（最多 20 秒）。
- **令牌**：数据目录中的 `control.json`（Unix 权限 0600，应用启动写入、退出删除）：`{"port":11436,"token":"<64 位 hex>","pid":1234}`。只绑定 `127.0.0.1`。
- **数据目录**：macOS `~/Library/Application Support/VouchLens`；Windows `%APPDATA%\VouchLens`；Linux `$XDG_DATA_HOME/VouchLens` 或 `~/.local/share/VouchLens`。

## 2. 连接与协议

| 路径 | 说明 |
| --- | --- |
| stdio | 一行一个 JSON-RPC 消息；支持 `initialize` 握手和 2026-07-28 无状态请求（`_meta` 携带协议版本与 `clientCapabilities`） |
| Streamable HTTP | 单端点 `POST /mcp`；HTTP 请求带 `Authorization: Bearer <token>`；2026-07-28 请求带 `MCP-Protocol-Version`、`Mcp-Method`，`tools/call` / `resources/read` 带 `Mcp-Name` |
| 协议版本 | `2026-07-28`、`2025-11-25`、`2025-06-18`；`server/discover` 返回支持的版本与能力 |
| 协议错误 | `-32601` 未知方法、`-32602` 参数错误、`-32603` 内部错误、`-32020` 请求头不匹配、`-32022` 不支持的协议版本 |

- 无会话：跨调用状态用显式 `runId` / `modelId` 携带。
- 错误响应（工具级）：`isError: true` + `structuredContent.error = {code, message, hint?, details?}`；错误码包括 `invalid_argument`、`empty_expectation`、`file_not_found`、`unsupported_media`、`file_too_large`、`model_unavailable`、`model_not_downloadable`、`busy`、`queue_full`、`run_not_found`、`download_in_progress`、`download_failed`、`engine_failed`、`cancelled`、`internal_error`。

## 3. 工具（11 个，固定顺序）

所有工具返回 `content: [{type:"text", text}]`（给模型看的紧凑文本）与 `structuredContent`（结构化 JSON）。

| 工具 | 作用 | 主要参数 |
| --- | --- | --- |
| `vouchlens_status` | 引擎状态、当前运行、模型是否就绪、MCP 端口 | 无 |
| `vouchlens_judge` | 提交一次判定 | `expectation`（必填）、`title`、`steps`、`checkpoints[]`（最多 12）、`evidence[{path, note}]`、`model`、`validation`（可选交叉验证策略）、`wait_seconds`（0–50，默认 20） |
| `vouchlens_judge_batch` | 批量提交判定（最多 128 例，每例最多 12 检查点） | `cases[{title, expectation, steps, checkpoints[], evidence[]}]`、`model`、`parallel`（1–4，默认 1）、`validation`、`wait_seconds`（0–50，默认 20） |
| `vouchlens_consistency` | 重复裁决一致性 / 稳定性检查 | `expectation` + `repeats`（2–5，默认 3）发起新重复运行；或 `runIds[]` 只分析已有运行；可选 `title`、`steps`、`checkpoints[]`、`evidence[]`、`model`、`validation`、`wait_seconds` |
| `vouchlens_run_wait` | 等待判定完成或超时 | `runId`、`wait_seconds`（0–55，默认 30） |
| `vouchlens_run_get` | 立即查询某次判定（含界面手动触发的运行） | `runId`、`include_raw` |
| `vouchlens_run_cancel` | 取消排队/运行中的判定 | `runId` |
| `vouchlens_history_list` | 分页读取历史 | `limit`、`offset`、`verdict`、`model`、`source`、`since` |
| `vouchlens_report_get` | 读取完整报告 | `runId`、`format`（`markdown` / `json`） |
| `vouchlens_models_list` | 模型就绪度、文件大小、能力、许可、下载进度 | 无 |
| `vouchlens_models_download` | 按 `Resources/model_link.json` 下载模型（续传、大小 + SHA-256 校验、多源回退） | `modelId` |

模型 id：`qwen3-vl-4b`（图片/视频优先）、`lfm3-omni-2b`（音频 / 带声录屏优先）、`qwen3.5-4b`（交叉复核 / 升级裁决备用）。

### 判定结果

```json
{
  "runId": "7b4ed8a25b8aadf0dd9a4e192d0ef441",
  "status": "completed",
  "verdict": "pass",
  "summary": { "passed": 2, "failed": 0, "uncertain": 0, "total": 2 },
  "checkpoints": [
    { "index": 0, "name": "左侧显示测试、记录、设置导航", "verdict": "pass",
      "confidence": 0.98, "rawConfidence": 0.98, "confidenceCalibrated": false,
      "reason": "截图左侧可见三个导航项", "evidence": ["图1"] }
  ],
  "model": { "id": "qwen3-vl-4b", "displayName": "Qwen3-VL-4B" },
  "durationSec": 12.6,
  "reportPath": "…/runs/<runId>/report.md"
}
```

总判定规则：任一检查点 `fail` → `fail`；全部 `pass` → `pass`；其余 → `uncertain`。未完成时 `verdict` 为 `null`，返回 `runId` 与下一步提示（继续调 `vouchlens_run_wait`）。启用校准表后 `confidence` 为校准值、`rawConfidence` 为原始值、`confidenceCalibrated=true`；多模型交叉验证结果放在顶层 `crossValidation` 字段。`vouchlens_judge_batch` 返回 `runIds[]` 与各条 `results[]`；未完成时按 `runIds` 继续等待。`vouchlens_consistency` 返回整体/逐检查点一致率、判定分布、熵（bit）、不稳定检查点索引。

## 4. 资源（只读）

`vouchlens://status`、`vouchlens://models`、`vouchlens://runs`、`vouchlens://runs/{runId}/report`、`vouchlens://runs/{runId}/result`。

## 5. 并发与存储

- 普通判定同一时间只跑一个（单 `llama-server`），FIFO 队列最多 4 个，第 6 个并发请求返回 `queue_full`。批量判定独占执行（一次一批，最多 128 例，`parallel` 1–4 控制同步工作线程与 llama-server `--parallel` 槽位；`parallel>1` 时整批必须同模型），有运行/排队时返回 `busy`。
- 多模型交叉验证 `validation`：`{ "mode": "off" | "require_all" | "escalate_on_disagreement", "models": ["qwen3-vl-4b","lfm3-omni-2b"], "escalationModel": "qwen3-vl-4b" }`；`require_all` 全 pass 才 pass、任一 fail 则 fail、其余 uncertain；`escalate_on_disagreement` 分歧时走 `escalationModel`。
- 一次只下载一个模型，下载不阻塞判定。
- 历史保存在数据目录 `db.sqlite`，报告与证据副本在 `runs/<runId>/`；界面「记录」页的「清空记录」会同时清空这两处与界面列表。

## 6. 安全边界

- 控制服务与 MCP HTTP 只监听 `127.0.0.1`，每次启动随机生成 32 字节令牌，Unix 权限 0600。
- 不提供 shell、鼠标/键盘控制；证据文件只被读取并复制到数据目录 `attachments/`。MCP 工具不抓屏；「监视判定」流程只在桌面界面里抓屏（macOS 需要屏幕录制权限），抓到的帧保存在 `runs/<runId>/evidence/watch/`。
- 不上传证据，无遥测；唯一出站请求是按 `Resources/model_link.json` 下载模型。

## 7. 客户端配置

- macOS：`/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp`
- Windows：解压目录下的 `vouchlens-mcp.exe`
- Linux：解压目录下的 `vouchlens-mcp`

```json
{
  "mcpServers": {
    "vouchlens": {
      "command": "/Applications/VouchLens.app/Contents/MacOS/vouchlens-mcp"
    }
  }
}
```

界面 **设置 › AI 接入** 会按当前平台生成并显示同样的 stdio 配置。

## 8. 已知边界

- 未实现 `notifications/progress` 与 `prompts`；用 `vouchlens_run_wait` / `vouchlens_run_get` 轮询。
- `vouchlens_status` 的 `permissions` 字段：`microphone`、`accessibility` 恒为 `not_required`；`screenRecording` 在 macOS 为 `required_for_monitor`（只有界面「监视判定」流程抓屏，MCP 工具不抓屏），Windows 为 `not_required`，Linux 为 `tool_dependent`（依赖 grim / import / scrot）。
- 本机 ≤4B 模型适合抽检与基于证据的验收，不等于经过校准的准确率；详见 `bench/README.md`。

参考规范：<https://modelcontextprotocol.io/specification/2026-07-28/changelog>
