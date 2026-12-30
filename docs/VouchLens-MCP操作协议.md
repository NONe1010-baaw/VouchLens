# VouchLens MCP 操作协议 v1（方案稿，待拍板）

日期：2026-12-29 · 定位：VouchLens 是 **AI 测试的判定器**——AI 测试代理负责操作被测软件、产出证据；VouchLens 负责用本机 ≤4B 模型对证据做 通过 / 不通过 / 存疑 判定并落报告。本协议定义 AI 如何通过 **MCP（Model Context Protocol）** 调用它，同时界面（人手操作）保留，两边共用同一份记录。

依据的 MCP 规范：当前修订为 **2026-07-28**（无握手、无会话，每个请求在 `_meta` 里自带 `protocolVersion` 与 `clientCapabilities`，服务端必须实现 `server/discover`，结果必须带 `resultType`；HTTP 请求必须带头 `MCP-Protocol-Version` / `Mcp-Method` / `Mcp-Name`）。同时向下兼容 2025-11-25 / 2025-06-18 的 `initialize` 握手客户端（多数已装客户端仍走这条路径）。来源见文末。

---

## 1. 架构：一个执行者，两个入口

```
AI 测试代理（MCP Client：Claude Desktop / Cursor / 自研 agent）
   │  A. stdio（推荐，新旧客户端通吃）           │  B. Streamable HTTP（2026-07-28 无状态）
   ▼                                             ▼
vouchlens-mcp（.app/Contents/MacOS/ 下的桥）     POST http://127.0.0.1:11436/mcp
   │  本地控制 API  POST http://127.0.0.1:11436/control/<tool>   Authorization: Bearer <token>
   ▼
VouchLens.app —— 唯一执行者
   ├─ RunCoordinator：排队 / 等待 / 取消（UI 的「开始判定」也走它）
   ├─ Store（db.sqlite + runs/<id>/report.md）←→ 界面「记录」看到的是同一份
   ├─ EngineManager → llama-server 127.0.0.1:11435
   └─ model_link.json → 模型检查 / 下载
```

- **唯一执行者**：引擎、数据库、模型下载、排队都只在 App 进程里；MCP 桥不自己加载模型，避免双引擎抢内存和端口。
- **App 没开时**：`vouchlens-mcp` 用 `open -g`（后台、不激活、不抢焦点）拉起 App，等控制端口就绪（最多 10 秒）再转发。
- **令牌**：`~/Library/Application Support/VouchLens/control.json`（权限 0600，App 启动写入、退出删除）：`{"port":11436,"token":"<64 位 hex>","pid":1234}`。stdio 桥自己读；HTTP 客户端带 `Authorization: Bearer <token>`。**只绑 127.0.0.1**，局域网访问不到。

---

## 2. 版本协商与连接生命周期

| 路径 | 客户端动作 | 服务端行为 |
|---|---|---|
| 现代（2026-07-28） | 先发 `server/discover`（可省略，直接调也行）；之后每个请求 `_meta` 带 `io.modelcontextprotocol/protocolVersion: "2026-07-28"` 与 `clientCapabilities` | 返回 `supportedVersions:["2026-07-28"]`、`capabilities:{tools:{},resources:{}}`、`_meta.io.modelcontextprotocol/serverInfo`、`instructions`、`ttlMs`、`cacheScope:"private"`；所有结果带 `resultType:"complete"` |
| 旧版（2025-11-25 / 2025-06-18 / 2025-03-26） | `initialize`（带 `protocolVersion`）→ `notifications/initialized` → 正常调 | 回显其中一个受支持版本；之后按旧格式返回（不带 `resultType`） |
| 协议错误 | `_meta` 缺必填字段 | `-32602` Invalid params（HTTP 同时 400） |
| 协议错误 | HTTP 缺 `Mcp-Method` / `Mcp-Name`（tools/call、resources/read 时）或与 body 不一致 | `-32020` HeaderMismatch |
| 协议错误 | 请求的版本不在支持列表 | `-32022` UnsupportedProtocolVersion |
| 协议错误 | 未知方法 | `-32601` Method not found |

- stdio 帧格式：一行一个 JSON-RPC 消息（换行分隔，消息内不得含换行）。
- Streamable HTTP：单个 POST 端点 `/mcp`；响应为 `application/json` 或该请求作用域的 `text/event-stream`（带进度通知时用 SSE）。
- **无会话**：任何跨调用状态（一次判定、一次下载）都用显式 `runId` / `modelId` 参数携带。

---

## 3. 能力与给模型的 instructions

- `capabilities`: `{ "tools": {}, "resources": {} }`
- `instructions`（`server/discover` 里的自然语言说明，直接进 LLM 上下文）：

> VouchLens 是本机多模态软件测试判定器。调用顺序：vouchlens_status 看引擎/权限/模型 →（缺模型时）vouchlens_models_download → vouchlens_judge 提交「期望结果 + 证据（本机绝对路径）」→ 若返回未完成，用 vouchlens_run_wait 等 → 失败时 vouchlens_report_get 取全文报告。证据可以是截图、录音、录屏；模型全部在本机、≤4B。判定只作辅助参考。

---

## 4. 工具目录（9 个，固定顺序）

所有工具结果：`content:[{type:"text", text}]`（给 LLM 看的紧凑文本）+ `structuredContent`（给程序校验的结构化 JSON，`outputSchema` 已声明）。
**工具级错误**统一包成 `isError:true` + `structuredContent.error = {code, message, hint?, details?}`；JSON-RPC 错误只留给协议问题。

### 4.1 `vouchlens_status`
注解：`readOnlyHint:true, openWorldHint:false`。入参：无。
返回：
```json
{
  "appVersion": "1.1.0", "platform": "macOS",
  "engine": { "state": "ready", "modelId": "qwen3-vl-4b", "port": 11435 },
  "activeRun": null,
  "models": [
    { "id": "qwen3-vl-4b", "displayName": "Qwen3-VL-4B-Instruct", "params": "4B",
      "capabilities": ["text","image","video"], "available": true, "download": null },
    { "id": "lfm3-omni-2b", "displayName": "LFM3-Omni-2B", "params": "2.2B",
      "capabilities": ["text","image","audio","video"], "available": false, "missingBytes": 1606472608,
      "download": { "state": "idle", "downloadedBytes": 0, "totalBytes": 1606472608 } }
  ],
  "permissions": { "microphone": "authorized", "screenRecording": "granted", "accessibility": "trusted" },
  "mcp": { "httpPort": 11436, "stdio": "available" }
}
```
用途：AI 调别的工具前先确认能用哪个模型、引擎是否忙、权限状态（只报告，不弹窗）。

### 4.2 `vouchlens_judge`（核心）
注解：`readOnlyHint:false, destructiveHint:false, idempotentHint:false, openWorldHint:false`。

入参 `inputSchema`：
```json
{
  "type": "object",
  "required": ["expectation"],
  "additionalProperties": false,
  "properties": {
    "title":       { "type": "string", "maxLength": 120, "description": "这次判定的名字（可选）" },
    "expectation": { "type": "string", "minLength": 1, "maxLength": 4000, "description": "期望结果（判定依据，必填）" },
    "steps":       { "type": "string", "maxLength": 4000, "description": "操作步骤或补充上下文（可选）" },
    "checkpoints": { "type": "array", "maxItems": 12, "items": { "type": "string" },
                     "description": "可选：自己列检查点；不传则由 VouchLens 从期望结果拆" },
    "evidence":    { "type": "array", "maxItems": 12, "items": {
                       "type": "object", "required": ["path"],
                       "properties": {
                         "path": { "type": "string", "description": "本机绝对路径：图片 / 音频 / 视频" },
                         "note": { "type": "string", "description": "这条证据的说明（可选）" } } } },
    "model":       { "type": "string", "enum": ["qwen3-vl-4b", "lfm3-omni-2b", "qwen3.5-4b"],
                     "description": "不传用设置里的默认模型" },
    "wait_seconds":{ "type": "number", "minimum": 0, "maximum": 50, "default": 20,
                     "description": "最多同步等多少秒；超时返回 running 和 next 提示，再用 vouchlens_run_wait 等" }
  }
}
```
行为：
1. 校验参数 → 建 run（写入与界面同库；`source:"mcp"`，`client` 取 `_meta.clientInfo` 的 name/version）→ 入队（见 §8）。
2. 媒体类型按扩展名识别：图片 `png jpg jpeg webp heic gif`；音频 `wav mp3 m4a aiff flac`；视频 `mp4 mov m4v mkv webm`。不存在 / 非普通文件 → `file_not_found`；不支持 → `unsupported_media`。文件会被复制到 VouchLens 附件目录（与界面添加附件一致）。
3. 同步等待 `wait_seconds`；期间若请求带 `progressToken`，发 `notifications/progress`（`progress` 为阶段序号 / `total` 5，`message` 为当前阶段文字：排队中 → 准备素材 → 加载模型 → 分析证据 → 生成判定）。
4. 返回 `JudgementResult`：

```json
{
  "runId": "A6E5B89B",
  "status": "completed",
  "verdict": "fail",
  "summary": { "passed": 1, "failed": 1, "uncertain": 0, "total": 2 },
  "headline": "2 个检查点 1 通过 1 不通过：「保存」按钮仍是灰色禁用状态。",
  "title": "登录后保存设置",
  "source": "mcp", "client": "claude-desktop/1.4",
  "checkpoints": [
    { "index": 1, "name": "界面顶部出现「保存成功」提示", "verdict": "pass",
      "confidence": 0.95, "reason": "截图顶部可见绿色横幅，文字为「保存成功」。", "evidence": ["截图-保存成功.png"] },
    { "index": 2, "name": "保存按钮恢复可点击", "verdict": "fail",
      "confidence": 0.88, "reason": "截图中「保存」按钮仍是灰色禁用状态，与期望不符。", "evidence": ["截图-保存成功.png"] }
  ],
  "evidence": [
    { "kind": "image", "label": "截图-保存成功.png", "path": "/Users/…/attachments/1a2b3c4d_截图-保存成功.png", "detail": "1200×800" }
  ],
  "model": { "id": "qwen3-vl-4b", "displayName": "Qwen3-VL-4B-Instruct" },
  "durationSec": 12.4,
  "createdAt": "2026-12-29T17:42:03+08:00",
  "reportPath": "/Users/…/Library/Application Support/VouchLens/runs/A6E5B89B/report.md"
}
```
- `verdict` 取值 `pass | fail | uncertain`；未完成时为 `null`，同时给 `"next": {"tool":"vouchlens_run_wait","arguments":{"runId":"…"}}`。
- `content.text` 是同一结果的紧凑 Markdown（判定行 + 每检查点一行 + 证据 + 报告路径，上限约 3 KB，超出提示调 `vouchlens_report_get`）。
- 缺模型：`error.code = "model_unavailable"`，`hint` 里给 `vouchlens_models_download {modelId}`。

### 4.3 `vouchlens_run_wait`
入参 `{ "runId": "…", "wait_seconds": 30 }`（0–55，默认 30）。注解：`readOnlyHint:true`。
阻塞等这次 run 结束或超时；返回同一个 `JudgementResult`（超时则 `status` 仍为 `queued|running` 并再给 `next`）。`run_not_found` 报错。

### 4.4 `vouchlens_run_get`
入参 `{ "runId": "…", "include_raw": false }`。返回 `JudgementResult`；`include_raw:true` 时每个检查点多带 `raw`（模型原始输出）。可查历史任何一次（含界面手动跑的）。

### 4.5 `vouchlens_run_cancel`
入参 `{ "runId": "…" }` → `{ "runId": "…", "status": "cancelling | cancelled | not_running" }`。`idempotentHint:true`。取消实现与界面「取消」同一套（断开请求，必要时停引擎）。

### 4.6 `vouchlens_history_list`
入参 `{ "limit": 20, "offset": 0, "verdict": "pass|fail|uncertain", "model": "…", "source": "ui|mcp", "since": "ISO8601" }`（均可选）。
返回 `{ "total": 42, "items": [ { "runId","title","verdict","modelId","createdAt","durationSec","source","client" } ] }`，按时间倒序。

### 4.7 `vouchlens_report_get`
入参 `{ "runId": "…", "format": "markdown | json" }`（默认 markdown）→ `content:[{type:"text", text:"<报告全文>"}]` + `structuredContent:{runId, format, path, bytes}`。

### 4.8 `vouchlens_models_list`
入参：无。返回：
```json
{
  "modelsRoot": "/Users/you/models",
  "linkFile": "Resources/model_link.json",
  "models": [
    { "id": "qwen3-vl-4b", "displayName": "Qwen3-VL-4B-Instruct", "params": "4B", "quant": "Q4_K_M + mmproj F16",
      "capabilities": ["text","image","video"], "license": "Apache-2.0", "repo": "Qwen/Qwen3-VL-4B-Instruct-GGUF",
      "totalBytes": 3333461920, "available": true,
      "files": [ { "path": "qwen3-vl-4b-instruct/Qwen3VL-4B-Instruct-Q4_K_M.gguf", "role": "model", "bytes": 2497281664, "present": true, "sizeOK": true } ],
      "download": null },
    { "id": "lfm3-omni-2b", "…": "…", "available": false,
      "download": { "state": "downloading", "downloadedBytes": 402653184, "totalBytes": 1606472608 } }
  ],
  "activeDownloadModelId": "lfm3-omni-2b"
}
```

### 4.9 `vouchlens_models_download`
注解：`openWorldHint:true`（会按 `model_link.json` 的 URL 连外网下载）。入参 `{ "modelId": "lfm3-omni-2b" }`。
- 已就绪 → 直接 `{ state:"ready" }`；正在下 → 返回同一进度；别的模型正在下 → `download_in_progress`。
- 行为：读 `Resources/model_link.json` 的 `files[].urls`，按顺序尝试（豆包 CDN → ModelScope → HF），写 `<file>.part`（支持 Range 续传），完成后校验字节数 + SHA-256，再改名就位；失败自动切下一个源。
- 返回 `{ modelId, state:"downloading | verifying | ready | failed", downloadedBytes, totalBytes, error? }`；进度用 `vouchlens_models_list` 轮询（或再调本工具）。

---

## 5. 资源（只读，可选）

| URI | MIME | 内容 |
|---|---|---|
| `vouchlens://status` | application/json | 同 `vouchlens_status` 结果 |
| `vouchlens://models` | application/json | 同 `vouchlens_models_list` 结果 |
| `vouchlens://runs` | application/json | 最近 50 条判定（同 history_list） |
| `vouchlens://runs/{runId}/report` | text/markdown | 报告全文 |
| `vouchlens://runs/{runId}/result` | application/json | 判定结果 JSON |

资源不存在 → `-32602`（2026-07-28 起使用该码）。`ttlMs` / `cacheScope:"private"` 按规范填写。

## 6. 提示词（Prompts，v1 可不做）

可选 1 个：`judge_screenshot`，参数 `{expectation}` —— 引导代理「把被测界面截图存到本机临时路径 → 调 vouchlens_judge（evidence 传该路径）→ 拿判定」。v1 先不实现，不影响主流程。

---

## 7. 一轮典型 AI 测试时序

```
agent → vouchlens_status                        （引擎状态 / 可用模型 / 权限）
      → [缺模型] vouchlens_models_download      （按 model_link.json 下载，轮询 models_list）
      → （代理自己操作被测软件并截图/录音：/tmp/run-01/shot-01.png …）
      → vouchlens_judge {
            expectation: "点击保存后顶部出现绿色提示「保存成功」，且保存按钮恢复可点击",
            steps: "在设置页改昵称后点保存",
            evidence: [{ path: "/tmp/run-01/shot-01.png", note: "点击保存 2 秒后的截图" }],
            wait_seconds: 20 }
      ← { status: "running", runId: "A6E5B89B",
          next: { tool: "vouchlens_run_wait", arguments: { runId: "A6E5B89B" } } }
      → vouchlens_run_wait { runId: "A6E5B89B", wait_seconds: 40 }
      ← { status: "completed", verdict: "fail", checkpoints: [ … ], reportPath: "…" }
      → vouchlens_report_get { runId: "A6E5B89B" }   （把全文贴进测试报告 / 决定是否重试）
```

---

## 8. 并发与状态模型

- **判定并发 1**：llama-server 单实例。`RunCoordinator`（actor）：1 个执行 + FIFO 队列最多 4 个；第 6 个返回 `queue_full`。排队中的 run 立刻可见 `runId`（status=`queued`）。
- **等待不占线程**：`run_wait` 用 continuation 挂起，不轮询数据库。
- **取消**：对 queued 直接移除；对 running 断请求 + 必要时停引擎，与界面取消同一逻辑。
- **持久化**：与界面同一 Store；App 重启后旧 runId 仍可 `run_get` / `history_list` / `report_get`。App 退出时把在跑的 run 标 `failed`（reason `app_terminated`）。
- **下载**：同一时刻 1 个模型下载；下载与判定互不阻塞；下载完自动刷新可用模型。

## 9. 错误码表

**工具级（`isError:true`，`structuredContent.error.code`）**

| code | 含义 | hint 里给什么 |
|---|---|---|
| `invalid_argument` | 参数不合法（含 JSON Schema 校验失败） | 哪个字段错 |
| `empty_expectation` | 期望结果为空 | — |
| `file_not_found` | 证据路径不存在 / 不是常规文件 | 原样回传 path |
| `unsupported_media` | 扩展名不在白名单 | 支持的扩展名列表 |
| `file_too_large` | 单文件超上限（图片 30 MB、音视频 2 GB） | 上限 |
| `model_unavailable` | 指定/默认模型文件缺失或大小不对 | 调 `vouchlens_models_download` |
| `model_not_downloadable` | 该模型不在 model_link.json（如 Qwen3.5 备用） | — |
| `busy` / `queue_full` | 队列满（4） | 当前 activeRunId；可 `run_cancel` 或稍后再试 |
| `run_not_found` | runId 不存在 | — |
| `download_in_progress` | 另一个模型正在下载 | activeDownloadModelId |
| `download_failed` | 所有源都失败 | 最后错误摘要 + 已试源 |
| `engine_failed` | llama-server 启动/绑定失败 | 引擎日志路径 `~/Library/Logs/VouchLens/engine.log` |
| `cancelled` | 被取消 | — |

**协议级（JSON-RPC error）**：`-32601` 未知方法、`-32602` 参数/缺 `_meta`/资源不存在、`-32603` 内部错误、`-32020` HeaderMismatch、`-32022` UnsupportedProtocolVersion。

## 10. 安全与边界

1. 只绑 `127.0.0.1`；所有 HTTP（控制 API 与 `/mcp`）都校验 `Authorization: Bearer <token>`；token 随机 32 字节、文件 0600、只在 App 启动期间存在。
2. **不做**：任意 shell、读任意系统文件、鼠标键盘控制、弹系统权限框。`evidence.path` 只读调用方给的这几个文件并复制进 VouchLens 附件目录；权限只在 `status` 里汇报，授权必须由用户在设置窗口点。
3. 每次调用在输出里回显 `_meta.clientInfo` 记为 run 的 `client`，写入记录（审计）。
4. 除 `vouchlens_models_download` 访问 `model_link.json` 里的 URL 外，全部本机完成，不上传任何素材。
5. 证据 / 判定文本里的敏感信息只留在本机 `~/Library/Application Support/VouchLens/`。

## 11. 与界面的对应（界面保留，只加 3 处）

- **记录**列表行：`source == "mcp"` 的判定标题后加小徽标 **AI**（悬停显示 client 名）；正在由 AI 触发的 run 会在列表顶部实时出现一行（判定中…）。
- **设置 › AI 接入**（第 3 个分段，见预览图 4）：本地 MCP 服务开关（默认开）+ 状态「运行中 · 127.0.0.1:11436」；stdio 启动命令 `…/Contents/MacOS/vouchlens-mcp` +「复制配置」按钮（生成 `{"mcpServers":{"vouchlens":{"command":"…/vouchlens-mcp"}}}` 放剪贴板）；9 个工具名清单；一句说明。
- 其余界面不变（主窗口、记录详情、模型与权限、高级）。

## 12. 代码落位

**新增**
- `Sources/VTMCP/`（库，只依赖 VTCore，不依赖 AppKit）：
  - `ToolCatalog.swift`：9 个工具的 `name/title/description/inputSchema/outputSchema/annotations`（单一事实来源；`tools/list`、校验、文档都从这里出）
  - `MCPDispatcher.swift`：JSON-RPC 路由；现代路径校验 `_meta`（缺 → `-32602`）、`server/discover`、`resultType`；旧路径 `initialize` 回显版本；`resources/list|read`、`resources/templates/list`
  - `ControlDTO.swift`：`JudgementResult`、`StatusResult`、`ModelListResult`、`ToolError` 等 Codable 结构
- `Sources/VouchLensMCP/main.swift`（可执行 `vouchlens-mcp`）：stdio 换行分隔 JSON-RPC；读 `control.json`；App 未开就 `open -g` 拉起并等端口；将 `tools/call` 等转发到 `http://127.0.0.1:11436`；新老协议都能转发
- App 内：
  - `Sources/VTEngine/ControlServer.swift`：`NWListener` 绑 `127.0.0.1:11436`，处理 `POST /mcp`、`POST /control/<tool>`、`GET /health`；校验 Bearer；不引第三方依赖
  - `Sources/VTEngine/RunCoordinator.swift`（actor）：排队/等待/取消/进度回调；`source`、`client` 字段
  - `Sources/VTCore/PermissionChecker.swift`、`Sources/VTInfer/ModelLink.swift`、`ModelDownloader.swift`（上一版方案已列）

**修改**
- `Sources/VTCore/Models.swift`：`TestCase` 加 `checkpoints: [String]?`、`TestRun` 加 `source: String = "ui"`、`client: String?`
- `Sources/VTEngine/CheckpointBuilder.swift`：有 `checkpoints` 就用它，否则保持原逻辑（无该字段时行为完全同现状）
- `Sources/VTCore/Store.swift`：表加列（`ALTER TABLE … ADD COLUMN`，老库自动迁移），查询返回 `source/client`
- `Sources/VTUI/AppState.swift`：`startRun` 改为调 `RunCoordinator`（UI 与 MCP 共用），记录刷新
- `Package.swift`：新增 `VTMCP` 库、`VouchLensMCP` 可执行；`build.sh`：把 `vouchlens-mcp` 拷进 `Contents/MacOS/`，把 `model_link.json` 拷进 `Contents/Resources/`
- `Sources/VTUI/NewSettingsWindow.swift`：加「AI 接入」第 3 段

**不改**：Prompts / VerdictParser / ReportWriter / LlamaClient 的判定与报告逻辑。

## 13. MCP 验证计划

1. 单测（`swift test`，无需真模型）：`server/discover` 返回字段齐全（含 `ttlMs`/`cacheScope`/`resultType`）；缺 `_meta` → `-32602`；版本错 → `-32022`；缺 `Mcp-Method` → `-32020`；`tools/list` 恒为 9 个且顺序固定、schema 可编码；错误码表映射；CheckpointBuilder 用/不用 `checkpoints` 两种；队列满/取消。
2. `scripts/mcp-smoke.py`（临时脚本）冒充 MCP 客户端走 stdio：`server/discover` → `tools/list` → `vouchlens_status` → `vouchlens_judge`（证据 `/tmp/vouchlens-ui.png`，`wait_seconds:50`）→ 校验 `structuredContent` 与 `reportPath` 文件存在 → `vouchlens_history_list` → `vouchlens_report_get` → `vouchlens_run_get`。
3. HTTP：`curl POST /mcp` 带 `MCP-Protocol-Version: 2026-07-28`、`Mcp-Method: tools/list`、`Authorization: Bearer …` 通过；去掉 `Mcp-Method` 得 `-32020`；去掉 token 得 401。
4. 旧协议：发 `initialize {protocolVersion:"2025-11-25"}` → 回 `2025-11-25` → `tools/list` 正常。
5. App 未启动时经 `vouchlens-mcp` 调用：App 被 `open -g` 拉起、当前前台 App 不变、鼠标不动；等待后调用成功。
6. 并发：连发 2 个 `judge` → 第 2 个 `queued`，先完成第 1 个；对第 2 个 `run_cancel` 生效；再发 5 个测 `queue_full`。
7. `models_download`：临时改名 LFM3 的 mmproj（506,842,528 字节）→ `models_list` 显示缺失 → `models_download` → 轮询到 `ready` → 文件大小 + SHA-256 与 `model_link.json` 一致。

## 14. 待拍板（MCP 部分）

| # | 决策点 | 推荐 | 备选 |
|---|---|---|---|
| M1 | 入口：stdio 桥 `vouchlens-mcp`（含旧握手兼容）+ App 内 `/mcp`（2026-07-28 无状态 HTTP） | **双入口照此** | 只做 stdio 桥（最简单，但新式 HTTP 客户端连不上） |
| M2 | 工具面固定 9 个，不暴露截屏/点击/权限弹窗 | **照此** | 追加 `vouchlens_permissions_check`（status 已含，不必要） |
| M3 | 本地 MCP 服务默认开启（仅 127.0.0.1 + token 文件），设置里可关 | **照此** | 默认关闭，用户手动开 |
| M4 | `vouchlens_models_download` 允许 AI 触发外网下载（按 model_link.json） | **允许** | 只报告缺模型，下载必须人点 |
| M5 | `vouchlens_judge` 允许传 `checkpoints`（给 `TestCase` 加可选字段） | **允许** | v1 不支持，只能传一段 expectation |

---

## 参考

- MCP 规范 2026-07-28 变更（无握手/无会话、`server/discover`、`resultType`、数组/结果任意 JSON）：https://modelcontextprotocol.io/specification/2026-07-28/changelog
- MCP 基础协议（每请求 `_meta`、错误码、无状态）：https://modelcontextprotocol.io/specification/2026-07-28/basic
- `server/discover`：https://modelcontextprotocol.io/specification/2026-07-28/server/discover
- Streamable HTTP（2026-07-28 变化：去 GET 流、去会话、必需头）：https://modelcontextprotocol.io/specification/draft/basic/transports/streamable-http
- 版本沿革与当前版本 2026-07-28 的旁证：https://scalar.com/learn/mcp/what-is-mcp 、https://www.popmcp.com/blog/model-context-protocol/ 、https://hidekazu-konishi.com/entry/mcp_specification_version_timeline.html
