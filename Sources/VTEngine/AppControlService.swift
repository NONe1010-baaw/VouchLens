import Foundation
import VTCore
import VTInfer
import VTMCP

// MARK: - 同步等待辅助

/// 跨线程传递异步结果的小盒子（配合 DispatchSemaphore 把 async 调用转成同步）
private final class SyncResultBox<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: T?

    func store(_ v: T) {
        lock.lock()
        value = v
        lock.unlock()
    }

    func load() -> T? {
        lock.lock()
        defer { lock.unlock() }
        return value
    }
}

/// 入队结果（避免在 @Sendable 闭包里定义局部类型）
private enum EnqueueOutcome: Sendable {
    case ok(String)
    case full(String?, String?)
    case failed(String)
}

/// 判定来源路由到的任务快照（含 Store 里的历史结果）
private struct ResolvedRun {
    var snapshot: RunCoordinator.JobSnapshot
    var modelDisplayNameOverride: String?
}

/// M2 MCP 控制面：9 个 MCP 工具 + 资源 + 本机 HTTP 路由。
/// 所有工具调用为同步入口（协议层要求），内部 async 工作通过 `Task.detached + DispatchSemaphore` 阻塞等待，
/// 仅由后台线程（ControlServer 并发队列 / stdio 桥经控制端口）调用，绝不在主线程调用。
public final class AppControlService: MCPToolExecutor, @unchecked Sendable {

    public init() {}

    // MARK: - 协议入口

    public func dispatcher() -> MCPDispatcher {
        MCPDispatcher(executor: self, serverName: VouchLensInfo.mcpServerName, serverVersion: VouchLensInfo.version)
    }

    public func handleRPC(_ body: Data, requireModern: Bool) -> Data? {
        dispatcher().handleJSON(body, requireModern: requireModern).output
    }

    // MARK: - HTTP 路由（由 ControlServer 调用）

    /// 路由口径见契约 §5：/health 免鉴权，其余需 Bearer token；/control/rpc 与 /mcp 两个 RPC 入口。
    public func route(_ req: HTTPRequest) -> HTTPResponse {
        let method = req.method.uppercased()
        let path = req.path

        if method == "GET" && path == "/health" {
            return .json([
                "ok": true,
                "app": VouchLensInfo.appName,
                "version": VouchLensInfo.version,
                "pid": Int(ProcessInfo.processInfo.processIdentifier),
                "mcp": true
            ])
        }

        guard isAuthorized(req) else {
            return .json(["error": "unauthorized"], status: 401)
        }

        switch (method, path) {
        case ("POST", "/control/rpc"):
            if let out = handleRPC(req.body, requireModern: false) {
                return HTTPResponse(status: 200, contentType: "application/json; charset=utf-8", body: out)
            }
            return HTTPResponse(status: 204, contentType: "application/json; charset=utf-8", body: Data())

        case ("POST", "/mcp"):
            return handleMCPRoute(req)

        case ("GET", "/mcp"), ("GET", "/control/rpc"):
            return .json(["error": "method_not_allowed"], status: 405)

        default:
            return .json(["error": "not_found"], status: 404)
        }
    }

    private func isAuthorized(_ req: HTTPRequest) -> Bool {
        let token = ControlServer.shared.currentToken
        guard !token.isEmpty, let auth = req.headers["authorization"], !auth.isEmpty else { return false }
        return auth == "Bearer \(token)"
    }

    private func handleMCPRoute(_ req: HTTPRequest) -> HTTPResponse {
        guard let obj = try? JSONSerialization.jsonObject(with: req.body),
              let dict = obj as? [String: Any] else {
            return jsonRPCError(status: 400, id: NSNull(), code: -32600, message: "Invalid Request")
        }
        if let err = MCPHttpRules.validate(body: dict, lowercaseHeaders: req.headers) {
            let idValue: Any = dict["id"] ?? NSNull()
            return jsonRPCError(status: 400, id: idValue, code: err.code, message: err.message)
        }
        if let out = handleRPC(req.body, requireModern: true) {
            return HTTPResponse(status: 200, contentType: "application/json; charset=utf-8", body: out)
        }
        return HTTPResponse(status: 204, contentType: "application/json; charset=utf-8", body: Data())
    }

    private func jsonRPCError(status: Int, id: Any, code: Int, message: String, data: Any? = nil) -> HTTPResponse {
        var err: [String: Any] = ["code": code, "message": message]
        if let data { err["data"] = data }
        let obj: [String: Any] = ["jsonrpc": "2.0", "id": id, "error": err]
        let body = (try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])) ?? Data()
        return HTTPResponse(status: status, contentType: "application/json; charset=utf-8", body: body)
    }

    // MARK: - MCP 工具入口

    public func callTool(name: String, arguments: [String: Any], clientInfo: [String: Any]?) -> MCPToolOutput {
        switch name {
        case "vouchlens_status": return toolStatus()
        case "vouchlens_judge": return toolJudge(arguments, clientInfo: clientInfo)
        case "vouchlens_run_wait": return toolRunWait(arguments)
        case "vouchlens_run_get": return toolRunGet(arguments)
        case "vouchlens_run_cancel": return toolRunCancel(arguments)
        case "vouchlens_history_list": return toolHistoryList(arguments)
        case "vouchlens_report_get": return toolReportGet(arguments)
        case "vouchlens_models_list": return toolModelsList()
        case "vouchlens_models_download": return toolModelsDownload(arguments)
        default:
            return errorOutput("invalid_argument", "未知工具：\(name)")
        }
    }

    // MARK: - 资源（只读）

    public func resources() -> [[String: Any]] {
        [
            [
                "uri": "vouchlens://status",
                "name": "当前状态",
                "description": "VouchLens 当前状态 JSON（同 vouchlens_status 的 structuredContent）",
                "mimeType": "application/json"
            ],
            [
                "uri": "vouchlens://models",
                "name": "模型列表",
                "description": "本机模型与下载进度 JSON（同 vouchlens_models_list 的 structuredContent）",
                "mimeType": "application/json"
            ],
            [
                "uri": "vouchlens://runs",
                "name": "最近判定记录",
                "description": "最近 50 条判定记录 JSON（同 vouchlens_history_list limit=50）",
                "mimeType": "application/json"
            ]
        ]
    }

    public func readResource(uri: String) -> [String: Any]? {
        switch uri {
        case "vouchlens://status":
            let out = toolStatus()
            return ["uri": uri, "mimeType": "application/json", "text": Self.jsonText(out.structured)]
        case "vouchlens://models":
            let out = toolModelsList()
            return ["uri": uri, "mimeType": "application/json", "text": Self.jsonText(out.structured)]
        case "vouchlens://runs":
            let out = toolHistoryList(["limit": 50, "offset": 0])
            return ["uri": uri, "mimeType": "application/json", "text": Self.jsonText(out.structured)]
        default:
            break
        }

        let prefix = "vouchlens://runs/"
        guard uri.hasPrefix(prefix) else { return nil }
        let rest = String(uri.dropFirst(prefix.count))

        if rest.hasSuffix("/report") {
            let runID = String(rest.dropLast("/report".count))
            guard !runID.isEmpty, let run = loadRun(runID),
                  let md = markdownReportContent(for: run) else { return nil }
            return ["uri": uri, "mimeType": "text/markdown", "text": md.text]
        }
        if rest.hasSuffix("/result") {
            let runID = String(rest.dropLast("/result".count))
            guard !runID.isEmpty, let run = loadRun(runID),
                  let data = Self.encodeRunJSON(run),
                  let text = String(data: data, encoding: .utf8) else { return nil }
            return ["uri": uri, "mimeType": "application/json", "text": text]
        }
        return nil
    }

    // MARK: - 1. vouchlens_status

    private func toolStatus() -> MCPToolOutput {
        let settings = AppSettings.load()
        let alias: String? = waitAsync { await EngineManager.shared.readyAlias(settings: settings) }
        let active: RunCoordinator.JobSnapshot? = waitAsync { await RunCoordinator.shared.activeJob() }
        let statuses = EnvironmentInspector.modelStatuses(settings: settings)
        let activeDownload = ModelDownloadManager.shared.active

        let engineState: String
        if alias != nil {
            engineState = "ready"
        } else if active?.status == "running" {
            engineState = "running"
        } else {
            engineState = "idle"
        }

        var models: [[String: Any]] = []
        var modelLines: [String] = []
        for m in statuses {
            var d: [String: Any] = [
                "id": m.id,
                "displayName": m.displayName,
                "params": m.params,
                "capabilities": m.capabilities,
                "available": m.available,
                "missingBytes": m.missingBytes
            ]
            if let a = activeDownload, a.modelID == m.id {
                d["download"] = [
                    "state": a.state.rawValue,
                    "downloadedBytes": a.downloadedBytes,
                    "totalBytes": a.totalBytes
                ]
            } else {
                d["download"] = NSNull()
            }
            models.append(d)

            if m.available {
                modelLines.append("✅ \(m.id)（\(m.displayName)，\(m.params)）已就绪")
            } else if m.downloadable {
                modelLines.append("⬇️ \(m.id)（\(m.displayName)，\(m.params)）未下载，缺 \(Self.formatBytes(m.missingBytes))")
            } else {
                modelLines.append("❌ \(m.id)（\(m.displayName)，\(m.params)）不可用（不可下载）")
            }
        }

        var activeDict: Any = NSNull()
        var activeLine = "无"
        if let a = active {
            activeDict = [
                "runId": a.id,
                "title": a.title,
                "status": a.status,
                "stage": a.stage,
                "modelId": a.modelID,
                "source": a.source,
                "client": Self.orNull(a.client),
                "createdAt": Self.isoString(a.createdAt)
            ]
            activeLine = "\(a.title)（\(a.id)，\(a.status)，\(a.stage)）"
        }

        let engineText: String
        switch engineState {
        case "ready": engineText = "已就绪（\(alias ?? "")）"
        case "running": engineText = "运行中"
        default: engineText = "未启动"
        }

        var lines: [String] = []
        lines.append("VouchLens \(VouchLensInfo.version) · 引擎：\(engineText)")
        lines.append(contentsOf: modelLines)
        lines.append("当前运行：\(activeLine)")

        let structured: [String: Any] = [
            "appVersion": VouchLensInfo.version,
            "platform": "macOS",
            "engine": [
                "state": engineState,
                "modelId": Self.orNull(alias),
                "port": settings.port
            ],
            "activeRun": activeDict,
            "models": models,
            "mcp": [
                "httpPort": VouchLensInfo.controlPort,
                "stdio": "available",
                "enabled": settings.mcpEnabled
            ]
        ]
        let text = Self.truncateUTF8(lines.joined(separator: "\n"), maxBytes: 3000, suffix: "\n…（内容过长已截断）")
        return MCPToolOutput(isError: false, text: text, structured: structured)
    }

    // MARK: - 2. vouchlens_judge

    private struct EvidenceInput {
        var path: String
        var note: String
        var kind: AttachmentKind
    }

    private func toolJudge(_ arguments: [String: Any], clientInfo: [String: Any]?) -> MCPToolOutput {
        let settings = AppSettings.load()

        // expectation（必填非空）
        guard let rawExpectation = arguments["expectation"] as? String else {
            return errorOutput("invalid_argument", "缺少必填参数 expectation", hint: "传入期望结果文本")
        }
        let expectation = rawExpectation.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !expectation.isEmpty else {
            return errorOutput("invalid_argument", "expectation 不能为空", hint: "传入期望结果文本（例如：点击保存后出现「保存成功」提示）")
        }

        // title（缺省 "AI 判定 MM-dd HH:mm"，≤120）
        var title = ""
        if let t = arguments["title"] as? String {
            title = t.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        if title.isEmpty {
            let df = DateFormatter()
            df.locale = Locale(identifier: "en_US_POSIX")
            df.dateFormat = "MM-dd HH:mm"
            title = "AI 判定 " + df.string(from: Date())
        }
        if title.count > 120 { title = String(title.prefix(120)) }

        // steps
        var steps = ""
        if let s = arguments["steps"] as? String {
            steps = s.trimmingCharacters(in: .whitespacesAndNewlines)
        }

        // checkpoints（数组字符串，trim 去空，≤12）
        var checkpoints: [String]? = nil
        if let rawCP = arguments["checkpoints"], !(rawCP is NSNull) {
            guard let arr = rawCP as? [Any] else {
                return errorOutput("invalid_argument", "checkpoints 必须是字符串数组")
            }
            var cleaned: [String] = []
            for item in arr {
                if let s = item as? String {
                    let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !t.isEmpty { cleaned.append(t) }
                } else if let n = item as? NSNumber {
                    cleaned.append(n.stringValue)
                }
            }
            if cleaned.count > 12 { cleaned = Array(cleaned.prefix(12)) }
            checkpoints = cleaned.isEmpty ? nil : cleaned
        }

        // evidence（先全部校验，通过后再复制）
        var evInputs: [EvidenceInput] = []
        if let rawEv = arguments["evidence"], !(rawEv is NSNull) {
            guard let arr = rawEv as? [Any] else {
                return errorOutput("invalid_argument", "evidence 必须是数组（每项 {path, note?}）")
            }
            if arr.count > 12 {
                return errorOutput("invalid_argument", "evidence 最多 12 项（收到 \(arr.count) 项）")
            }
            let fm = FileManager.default
            for (i, item) in arr.enumerated() {
                guard let dict = item as? [String: Any] else {
                    return errorOutput("invalid_argument", "evidence[\(i)] 必须是对象 {path, note?}")
                }
                guard let rawPath = dict["path"] as? String else {
                    return errorOutput("invalid_argument", "evidence[\(i)].path 缺失")
                }
                let path = rawPath.trimmingCharacters(in: .whitespacesAndNewlines)
                if path.isEmpty || !path.hasPrefix("/") {
                    return errorOutput("file_not_found", "证据路径不是绝对路径：\(path)", hint: "请传入本机绝对路径")
                }
                var isDir: ObjCBool = false
                let exists = fm.fileExists(atPath: path, isDirectory: &isDir)
                if !exists || isDir.boolValue {
                    return errorOutput("file_not_found", "证据文件不存在或不是普通文件：\(path)")
                }
                let attrs = try? fm.attributesOfItem(atPath: path)
                if let type = attrs?[.type] as? FileAttributeType, type != .typeRegular {
                    return errorOutput("file_not_found", "证据文件不是普通文件：\(path)")
                }
                let ext = (path as NSString).pathExtension.lowercased()
                guard let kind = Self.attachmentKind(forExtension: ext) else {
                    return errorOutput("unsupported_media",
                                       "不支持的媒体类型：\(path)",
                                       hint: "支持：图片 png jpg jpeg webp heic gif；音频 wav mp3 m4a aiff aif flac；视频 mp4 mov m4v mkv webm")
                }
                var note = ""
                if let n = dict["note"] as? String {
                    note = n.trimmingCharacters(in: .whitespacesAndNewlines)
                }
                evInputs.append(EvidenceInput(path: path, note: note, kind: kind))
            }
        }

        // model（缺省 settings.defaultModelID）
        let modelID: String
        if let m = arguments["model"] as? String, !m.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            modelID = m.trimmingCharacters(in: .whitespacesAndNewlines)
        } else {
            modelID = settings.defaultModelID
        }
        guard let preset = ModelCatalog.preset(id: modelID) else {
            let ids = ModelCatalog.presets.map { $0.id }.joined(separator: "、")
            return errorOutput("model_unavailable", "未知模型：\(modelID)", hint: "可用模型：\(ids)", details: ["modelId": modelID])
        }
        guard preset.isAvailable(settings: settings) else {
            let statuses = EnvironmentInspector.modelStatuses(settings: settings)
            let missing = statuses.first(where: { $0.id == modelID })?.missingBytes ?? 0
            return errorOutput("model_unavailable",
                               "模型「\(preset.displayName)」尚未就绪（文件缺失或大小不符）",
                               hint: "vouchlens_models_download {\"modelId\":\"\(modelID)\"}",
                               details: ["modelId": modelID, "missingBytes": missing])
        }

        // wait_seconds（0–50，默认 20，夹取）
        var waitSeconds: Double = 20
        if let v = arguments["wait_seconds"], !(v is NSNull), let d = Self.doubleValue(v) {
            waitSeconds = min(50, max(0, d))
        }

        // 复制证据到附件目录：<uuid 前 8 位>_<文件名>
        let fm = FileManager.default
        let dir = AppPaths.attachmentsDir
        var attachments: [Attachment] = []
        for ev in evInputs {
            let prefix = String(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(8))
            let fileName = (ev.path as NSString).lastPathComponent
            let dest = dir.appendingPathComponent("\(prefix)_\(fileName)")
            if fm.fileExists(atPath: dest.path) {
                try? fm.removeItem(at: dest)
            }
            do {
                try fm.copyItem(at: URL(fileURLWithPath: ev.path), to: dest)
            } catch {
                for a in attachments { try? fm.removeItem(atPath: a.path) }
                return errorOutput("internal_error", "复制证据失败：\(fileName)（\(error.localizedDescription)）")
            }
            attachments.append(Attachment(path: dest.path, kind: ev.kind, note: ev.note))
        }

        // 入队
        let testCase = TestCase(title: title, instruction: steps, expectation: expectation,
                                attachments: attachments, checkpoints: checkpoints)
        let client = Self.clientString(clientInfo)
        let outcome: EnqueueOutcome = waitAsync {
            do {
                let id = try await RunCoordinator.shared.enqueue(testCase: testCase, modelID: modelID,
                                                                 source: "mcp", client: client, settings: settings)
                return .ok(id)
            } catch let e as RunCoordinator.EnqueueError {
                return .full(e.activeRunID, e.activeTitle)
            } catch {
                return .failed(error.localizedDescription)
            }
        }

        switch outcome {
        case .ok(let runID):
            let timeout = waitSeconds
            let snap: RunCoordinator.JobSnapshot?
            if timeout <= 0 {
                snap = waitAsync { await RunCoordinator.shared.get(runID: runID) }
            } else {
                snap = waitAsync { await RunCoordinator.shared.wait(runID: runID, timeout: timeout) }
            }
            guard let snap else {
                return errorOutput("internal_error", "判定任务已入队但状态丢失（runId：\(runID)）", details: ["runId": runID])
            }
            return judgementOutput(snapshot: snap, modelDisplayNameOverride: nil, includeRaw: false)

        case .full(let activeID, let activeTitle):
            for a in attachments { try? fm.removeItem(atPath: a.path) }
            let details: [String: Any] = [
                "activeRunId": Self.orNull(activeID),
                "activeTitle": Self.orNull(activeTitle)
            ]
            return errorOutput("queue_full",
                               "判定队列已满（1 个运行中 + \(RunCoordinator.maxQueue) 个排队）",
                               hint: "可调用 vouchlens_run_cancel 取消运行中的任务，或稍后重试",
                               details: details)

        case .failed(let msg):
            for a in attachments { try? fm.removeItem(atPath: a.path) }
            return errorOutput("internal_error", "入队失败：\(msg)")
        }
    }

    // MARK: - 3. vouchlens_run_wait

    private func toolRunWait(_ arguments: [String: Any]) -> MCPToolOutput {
        guard let runID = Self.requiredString(arguments, "runId") else {
            return errorOutput("invalid_argument", "缺少必填参数 runId")
        }
        var waitSeconds: Double = 30
        if let v = arguments["wait_seconds"], !(v is NSNull), let d = Self.doubleValue(v) {
            waitSeconds = min(55, max(0, d))
        }
        let timeout = waitSeconds
        let snap: RunCoordinator.JobSnapshot? = waitAsync {
            await RunCoordinator.shared.wait(runID: runID, timeout: timeout)
        }
        if let snap {
            return judgementOutput(snapshot: snap, modelDisplayNameOverride: nil, includeRaw: false)
        }
        if let run = Store.shared.loadRun(id: runID) {
            return judgementOutput(snapshot: Self.pseudoSnapshot(for: run), modelDisplayNameOverride: run.modelName, includeRaw: false)
        }
        return errorOutput("run_not_found", "找不到 runId：\(runID)", hint: "可用 vouchlens_history_list 查看历史记录")
    }

    // MARK: - 4. vouchlens_run_get

    private func toolRunGet(_ arguments: [String: Any]) -> MCPToolOutput {
        guard let runID = Self.requiredString(arguments, "runId") else {
            return errorOutput("invalid_argument", "缺少必填参数 runId")
        }
        var includeRaw = false
        if let b = Self.boolValue(arguments["include_raw"]) { includeRaw = b }

        let snap: RunCoordinator.JobSnapshot? = waitAsync { await RunCoordinator.shared.get(runID: runID) }
        if let snap {
            return judgementOutput(snapshot: snap, modelDisplayNameOverride: nil, includeRaw: includeRaw)
        }
        if let run = Store.shared.loadRun(id: runID) {
            return judgementOutput(snapshot: Self.pseudoSnapshot(for: run), modelDisplayNameOverride: run.modelName, includeRaw: includeRaw)
        }
        return errorOutput("run_not_found", "找不到 runId：\(runID)", hint: "可用 vouchlens_history_list 查看历史记录")
    }

    // MARK: - 5. vouchlens_run_cancel

    private func toolRunCancel(_ arguments: [String: Any]) -> MCPToolOutput {
        guard let runID = Self.requiredString(arguments, "runId") else {
            return errorOutput("invalid_argument", "缺少必填参数 runId")
        }
        let res: String = waitAsync { await RunCoordinator.shared.cancel(runID: runID) }
        let status: String
        let text: String
        switch res {
        case "cancelling":
            status = "cancelling"
            text = "已请求取消（等待收尾）"
        case "cancelled":
            status = "cancelled"
            text = "已取消"
        case "not_found":
            if Store.shared.loadRun(id: runID) != nil {
                status = "not_running"
                text = "任务已结束，无需取消"
            } else {
                return errorOutput("run_not_found", "找不到 runId：\(runID)", hint: "可用 vouchlens_history_list 查看历史记录")
            }
        default:
            // completed / failed / cancelled 等已结束状态
            status = "not_running"
            text = "任务已结束，无需取消"
        }
        return MCPToolOutput(isError: false, text: text, structured: ["runId": runID, "status": status])
    }

    // MARK: - 6. vouchlens_history_list

    private func toolHistoryList(_ arguments: [String: Any]) -> MCPToolOutput {
        var limit = 20
        if let v = arguments["limit"], !(v is NSNull) {
            if let d = Self.doubleValue(v) { limit = Int(d) } else {
                return errorOutput("invalid_argument", "limit 必须是数字")
            }
        }
        limit = min(100, max(1, limit))

        var offset = 0
        if let v = arguments["offset"], !(v is NSNull) {
            if let d = Self.doubleValue(v) { offset = Int(d) } else {
                return errorOutput("invalid_argument", "offset 必须是数字")
            }
        }
        offset = max(0, offset)

        var verdictFilter: String? = nil
        if let raw = arguments["verdict"], !(raw is NSNull) {
            guard let s = raw as? String else { return errorOutput("invalid_argument", "verdict 必须是字符串") }
            let t = s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if !t.isEmpty {
                guard Verdict(rawValue: t) != nil else {
                    return errorOutput("invalid_argument", "verdict 只能是 pass / fail / uncertain")
                }
                verdictFilter = t
            }
        }

        var modelFilter: String? = nil
        if let s = arguments["model"] as? String {
            let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
            if !t.isEmpty { modelFilter = t }
        }

        var sourceFilter: String? = nil
        if let raw = arguments["source"], !(raw is NSNull) {
            guard let s = raw as? String else { return errorOutput("invalid_argument", "source 必须是字符串") }
            let t = s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if !t.isEmpty {
                guard t == "ui" || t == "mcp" else {
                    return errorOutput("invalid_argument", "source 只能是 ui 或 mcp")
                }
                sourceFilter = t
            }
        }

        var sinceDate: Date? = nil
        if let raw = arguments["since"], !(raw is NSNull) {
            guard let s = raw as? String else { return errorOutput("invalid_argument", "since 必须是 ISO-8601 时间字符串") }
            let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
            if !t.isEmpty {
                guard let d = Self.parseISO8601(t) else {
                    return errorOutput("invalid_argument", "since 不是合法的 ISO-8601 时间：\(t)", hint: "例如 2026-12-29T10:00:00Z 或 2026-12-29T10:00:00+08:00")
                }
                sinceDate = d
            }
        }

        var runs = Store.shared.loadRuns(limit: 500)
        if let v = verdictFilter { runs = runs.filter { $0.overall.rawValue == v } }
        if let m = modelFilter { runs = runs.filter { $0.modelID == m } }
        if let s = sourceFilter { runs = runs.filter { ($0.source ?? "ui") == s } }
        if let d = sinceDate { runs = runs.filter { $0.startedAt >= d } }

        let total = runs.count
        let start = min(offset, total)
        let end = min(start + limit, total)
        let page: [TestRun] = start < end ? Array(runs[start..<end]) : []

        let items: [[String: Any]] = page.map { run in
            let s = Self.summaryCounts(run.checkpoints)
            let hl = Self.headline(run.checkpoints, overall: run.overall)
            return [
                "runId": run.id,
                "title": run.caseTitle,
                "verdict": run.overall.rawValue,
                "headline": hl,
                "modelId": run.modelID,
                "createdAt": Self.isoString(run.startedAt),
                "durationSec": run.durationSec,
                "source": run.source ?? "ui",
                "client": Self.orNull(run.client),
                "reportPath": Self.orNull(run.reportPath),
                "summary": [
                    "passed": s.passed,
                    "failed": s.failed,
                    "uncertain": s.uncertain,
                    "total": s.total
                ]
            ] as [String: Any]
        }

        var lines: [String] = []
        if page.isEmpty {
            lines.append("共 \(total) 条")
        } else {
            lines.append("共 \(total) 条（显示 \(start + 1)–\(end)）")
            for run in page {
                let verdictName = run.overall.displayName
                let modelName = ModelCatalog.preset(id: run.modelID)?.displayName ?? run.modelName
                lines.append("- [\(verdictName)] \(run.caseTitle) · \(modelName) · \(Self.displayTime(run.startedAt)) · \(run.id) · \(run.source ?? "ui")")
            }
        }
        let text = Self.truncateUTF8(lines.joined(separator: "\n"), maxBytes: 3000, suffix: "\n…（内容过长已截断）")
        let structured: [String: Any] = [
            "total": total,
            "limit": limit,
            "offset": offset,
            "items": items
        ]
        return MCPToolOutput(isError: false, text: text, structured: structured)
    }

    // MARK: - 7. vouchlens_report_get

    private func toolReportGet(_ arguments: [String: Any]) -> MCPToolOutput {
        guard let runID = Self.requiredString(arguments, "runId") else {
            return errorOutput("invalid_argument", "缺少必填参数 runId")
        }
        var format = "markdown"
        if let raw = arguments["format"], !(raw is NSNull) {
            guard let s = raw as? String else { return errorOutput("invalid_argument", "format 必须是 markdown 或 json") }
            let t = s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if !t.isEmpty { format = t }
        }
        guard format == "markdown" || format == "json" else {
            return errorOutput("invalid_argument", "format 只能是 markdown 或 json")
        }

        guard let run = loadRun(runID) else {
            return errorOutput("run_not_found", "找不到 runId：\(runID)", hint: "可用 vouchlens_history_list 查看历史记录")
        }

        if format == "json" {
            guard let data = Self.encodeRunJSON(run), let text = String(data: data, encoding: .utf8) else {
                return errorOutput("internal_error", "判定结果 JSON 编码失败")
            }
            return MCPToolOutput(isError: false, text: text, structured: [
                "runId": run.id,
                "format": "json",
                "path": Self.orNull(run.reportPath),
                "bytes": data.count
            ])
        }

        guard let md = markdownReportContent(for: run) else {
            return errorOutput("internal_error", "找不到报告文件且无法重建（runId：\(runID)）")
        }
        let text = Self.truncateUTF8(md.text, maxBytes: 20000, suffix: "\n…（报告过长已截断，可用 format=json 获取结构化结果）")
        return MCPToolOutput(isError: false, text: text, structured: [
            "runId": run.id,
            "format": "markdown",
            "path": Self.orNull(md.path),
            "bytes": md.text.data(using: .utf8)?.count ?? 0
        ])
    }

    /// 读取报告文件；不存在时尝试用 ReportWriter 重建到 runsDir/<runId>/report.md
    private func markdownReportContent(for run: TestRun) -> (text: String, path: String?)? {
        if let p = run.reportPath, !p.isEmpty, let s = try? String(contentsOfFile: p, encoding: .utf8) {
            return (s, p)
        }
        let tc = Store.shared.loadCases().first(where: { $0.id == run.caseID })
            ?? TestCase(id: run.caseID, title: run.caseTitle, expectation: "")
        let dir = AppPaths.runsDir.appendingPathComponent(run.id, isDirectory: true)
        if let url = ReportWriter.write(run: run, testCase: tc, to: dir),
           let s = try? String(contentsOf: url, encoding: .utf8) {
            return (s, url.path)
        }
        return nil
    }

    // MARK: - 8. vouchlens_models_list

    private func toolModelsList() -> MCPToolOutput {
        let settings = AppSettings.load()
        let active = ModelDownloadManager.shared.active
        let dict = EnvironmentInspector.modelsListDict(settings: settings, activeDownload: active)

        var lines: [String] = []
        lines.append("模型根目录：\(AppPaths.expand(settings.modelsRoot))")
        if let models = dict["models"] as? [[String: Any]] {
            for m in models {
                let id = m["id"] as? String ?? ""
                let name = m["displayName"] as? String ?? id
                let params = m["params"] as? String ?? ""
                let caps = (m["capabilities"] as? [String] ?? []).joined(separator: "/")
                let available = m["available"] as? Bool ?? false
                let downloadable = m["downloadable"] as? Bool ?? false
                let missing = (m["missingBytes"] as? NSNumber)?.int64Value ?? 0
                var line = "\(id)（\(name)，\(params)，\(caps)）："
                if available {
                    line += "✅ 已就绪"
                } else if downloadable {
                    line += "⬇️ 未下载，缺 \(Self.formatBytes(missing))"
                } else {
                    line += "❌ 不可用（不可下载）"
                }
                if let dl = m["download"] as? [String: Any], let state = dl["state"] as? String {
                    let done = (dl["downloadedBytes"] as? NSNumber)?.int64Value ?? 0
                    let total = (dl["totalBytes"] as? NSNumber)?.int64Value ?? 0
                    let pct = total > 0 ? Double(done) / Double(total) * 100 : 0
                    line += "（下载中：\(state) \(String(format: "%.1f", pct))%）"
                }
                lines.append(line)
            }
        }
        let text = Self.truncateUTF8(lines.joined(separator: "\n"), maxBytes: 3000, suffix: "\n…（内容过长已截断）")
        return MCPToolOutput(isError: false, text: text, structured: dict)
    }

    // MARK: - 9. vouchlens_models_download

    private func toolModelsDownload(_ arguments: [String: Any]) -> MCPToolOutput {
        guard let modelID = Self.requiredString(arguments, "modelId") else {
            return errorOutput("invalid_argument", "缺少必填参数 modelId", hint: "可用 vouchlens_models_list 查看可下载的模型")
        }
        guard let link = ModelLinkStore.load(),
              let linkModel = link.models.first(where: { $0.id == modelID }) else {
            return errorOutput("model_not_downloadable", "模型 \(modelID) 不在 model_link.json 里，无法自动下载",
                               hint: "可用 vouchlens_models_list 查看可下载的模型")
        }
        let settings = AppSettings.load()
        let displayName = linkModel.displayName.replacingOccurrences(of: "-Instruct", with: "")

        switch ModelDownloadManager.shared.start(modelID: modelID, settings: settings) {
        case .failure(let err):
            switch err {
            case .busy(let activeID):
                return errorOutput("download_in_progress", "正在下载另一个模型：\(activeID)",
                                   hint: "请等当前下载完成，或用 vouchlens_models_list 轮询进度",
                                   details: ["activeDownloadModelId": activeID])
            case .notDownloadable(let id):
                return errorOutput("model_not_downloadable", "模型 \(id) 不可下载")
            }

        case .success(let snap):
            let percent = (snap.fraction * 1000).rounded() / 10
            var s: [String: Any] = [
                "modelId": modelID,
                "state": snap.state.rawValue,
                "fileIndex": snap.fileIndex,
                "fileCount": snap.fileCount,
                "currentFile": snap.currentFile,
                "downloadedBytes": snap.downloadedBytes,
                "totalBytes": snap.totalBytes,
                "percent": percent,
                "speedBps": Int(snap.speedBps.rounded()),
                "error": Self.orNull(snap.error)
            ]

            if snap.state == .failed {
                let msg = snap.error ?? "所有下载源均失败"
                s["error"] = ["code": "download_failed", "message": msg]
                return MCPToolOutput(isError: true, text: "错误：下载失败：\(msg)", structured: s)
            }

            let text: String
            switch snap.state {
            case .downloading:
                let speedMB = snap.speedBps / 1_048_576
                text = "正在下载 \(displayName)：\(String(format: "%.1f", percent))%（\(Self.formatBytes(snap.downloadedBytes)) / \(Self.formatBytes(snap.totalBytes))，\(String(format: "%.1f", speedMB)) MB/s）"
            case .verifying:
                text = "正在校验 \(displayName)…"
            case .ready:
                text = "\(displayName) 已就绪"
            case .failed:
                text = "错误：下载失败：\(snap.error ?? "所有下载源均失败")"
            }
            return MCPToolOutput(isError: false, text: text, structured: s)
        }
    }

    // MARK: - 判定结果组装

    private func judgementOutput(snapshot job: RunCoordinator.JobSnapshot,
                                 modelDisplayNameOverride: String?,
                                 includeRaw: Bool) -> MCPToolOutput {
        let displayName = modelDisplayNameOverride ?? ModelCatalog.preset(id: job.modelID)?.displayName ?? job.modelID
        var base: [String: Any] = [
            "runId": job.id,
            "status": job.status,
            "title": job.title,
            "source": job.source,
            "client": Self.orNull(job.client),
            "createdAt": Self.isoString(job.createdAt),
            "model": ["id": job.modelID, "displayName": displayName]
        ]

        switch job.status {
        case "completed":
            if let run = job.run {
                let s = Self.summaryCounts(run.checkpoints)
                let hl = Self.headline(run.checkpoints, overall: run.overall)
                base["verdict"] = run.overall.rawValue
                base["summary"] = ["passed": s.passed, "failed": s.failed, "uncertain": s.uncertain, "total": s.total]
                base["headline"] = hl
                let cps: [[String: Any]] = run.checkpoints.enumerated().map { (idx, cp) in
                    var d: [String: Any] = [
                        "index": idx + 1,
                        "name": cp.name,
                        "verdict": cp.verdict.rawValue,
                        "confidence": Self.orNull(cp.confidence),
                        "reason": cp.reason,
                        "evidence": cp.evidence,
                        "attempts": cp.attempts
                    ]
                    if includeRaw { d["raw"] = cp.raw ?? "" }
                    return d
                }
                base["checkpoints"] = cps
                let evs: [[String: Any]] = run.evidence.map { ev in
                    [
                        "id": ev.id,
                        "kind": ev.kind,
                        "label": ev.label,
                        "timeSec": Self.orNull(ev.timeSec),
                        "path": Self.orNull(ev.path),
                        "detail": Self.orNull(ev.detail)
                    ]
                }
                base["evidence"] = evs
                base["durationSec"] = run.durationSec
                base["reportPath"] = Self.orNull(run.reportPath)
                let text = Self.completedText(run: run, displayName: displayName, summary: s)
                return MCPToolOutput(isError: false, text: text, structured: base)
            }
            // 异常：completed 但缺 run
            base["error"] = ["code": "internal_error", "message": "判定任务状态异常（completed 但缺少结果）"]
            return MCPToolOutput(isError: true, text: "错误：判定任务状态异常（completed 但缺少结果）", structured: base)

        case "failed":
            let code = job.errorCode ?? "internal_error"
            let msg = job.errorMessage ?? "判定失败"
            base["verdict"] = NSNull()
            base["checkpoints"] = [[String: Any]]()
            base["evidence"] = [[String: Any]]()
            base["error"] = ["code": code, "message": msg]
            return MCPToolOutput(isError: true, text: "错误：\(msg)", structured: base)

        case "cancelled":
            let msg = "已取消"
            base["verdict"] = NSNull()
            base["checkpoints"] = [[String: Any]]()
            base["evidence"] = [[String: Any]]()
            base["error"] = ["code": "cancelled", "message": msg, "hint": "需要时重新调用 vouchlens_judge"]
            return MCPToolOutput(isError: true, text: "错误：\(msg)", structured: base)

        default: // queued / running
            base["verdict"] = NSNull()
            base["headline"] = NSNull()
            base["checkpoints"] = [[String: Any]]()
            base["evidence"] = [[String: Any]]()
            base["durationSec"] = NSNull()
            base["reportPath"] = NSNull()
            base["next"] = ["tool": "vouchlens_run_wait", "arguments": ["runId": job.id]]
            let text = "判定仍在进行（状态：\(job.status)｜阶段：\(job.stage)）\nrunId：\(job.id)，可用 vouchlens_run_wait 继续等待。"
            return MCPToolOutput(isError: false, text: text, structured: base)
        }
    }

    private static func completedText(run: TestRun,
                                      displayName: String,
                                      summary: (passed: Int, failed: Int, uncertain: Int, total: Int)) -> String {
        var lines: [String] = []
        let verdictName = run.overall.displayName
        lines.append("**判定：\(verdictName)**（\(summary.total) 个检查点：\(summary.passed) 通过 / \(summary.failed) 不通过 / \(summary.uncertain) 存疑）— \(displayName)，\(String(format: "%.1f", run.durationSec)) 秒")
        for (i, cp) in run.checkpoints.enumerated() {
            let icon: String
            switch cp.verdict {
            case .pass: icon = "✅"
            case .fail: icon = "❌"
            case .uncertain: icon = "❓"
            }
            let name = cp.name.replacingOccurrences(of: "\n", with: " ")
            let reason = cp.reason.replacingOccurrences(of: "\n", with: " ")
            let cut = reason.count > 160 ? String(reason.prefix(160)) + "…" : reason
            lines.append("\(i + 1). \(icon) \(cp.verdict.displayName)｜\(name) — \(cut)")
        }
        if !run.evidence.isEmpty {
            let labels = run.evidence.map { $0.label }.joined(separator: "、")
            lines.append("证据：\(labels)")
        }
        if let rp = run.reportPath, !rp.isEmpty {
            lines.append("报告：\(rp)")
        }
        lines.append("runId：\(run.id)")
        let full = lines.joined(separator: "\n")
        return truncateUTF8(full, maxBytes: 3000, suffix: "\n…（内容过长已截断，完整内容请调用 vouchlens_report_get）")
    }

    // MARK: - 通用辅助

    private func loadRun(_ runID: String) -> TestRun? {
        let snap: RunCoordinator.JobSnapshot? = waitAsync { await RunCoordinator.shared.get(runID: runID) }
        if let run = snap?.run { return run }
        return Store.shared.loadRun(id: runID)
    }

    /// String? → 字符串或 NSNull（用于 JSON 可序列化的字典值）
    private static func orNull(_ s: String?) -> Any {
        if let s { return s }
        return NSNull()
    }

    /// Double? → 数字或 NSNull
    private static func orNull(_ d: Double?) -> Any {
        if let d { return d }
        return NSNull()
    }

    private func errorOutput(_ code: String, _ message: String, hint: String? = nil, details: [String: Any]? = nil) -> MCPToolOutput {
        var err: [String: Any] = ["code": code, "message": message]
        if let hint { err["hint"] = hint }
        if let details { err["details"] = details }
        return MCPToolOutput(isError: true, text: "错误：\(message)", structured: ["error": err])
    }

    private static func summaryCounts(_ checkpoints: [CheckpointVerdict]) -> (passed: Int, failed: Int, uncertain: Int, total: Int) {
        var passed = 0, failed = 0, uncertain = 0
        for c in checkpoints {
            switch c.verdict {
            case .pass: passed += 1
            case .fail: failed += 1
            case .uncertain: uncertain += 1
            }
        }
        return (passed, failed, uncertain, checkpoints.count)
    }

    private static func headline(_ checkpoints: [CheckpointVerdict], overall: Verdict) -> String {
        let s = summaryCounts(checkpoints)
        switch overall {
        case .fail:
            let firstFail = checkpoints.first { $0.verdict == .fail }
            let reason = (firstFail?.reason ?? "").replacingOccurrences(of: "\n", with: " ")
            let cut = String(reason.prefix(60))
            return "\(s.total) 个检查点 \(s.passed) 通过 \(s.failed) 不通过：「\(cut)」"
        case .pass:
            return "\(s.total) 个检查点全部通过"
        case .uncertain:
            return "\(s.total) 个检查点 \(s.passed) 通过 \(s.failed) 不通过 \(s.uncertain) 存疑"
        }
    }

    private static func pseudoSnapshot(for run: TestRun) -> RunCoordinator.JobSnapshot {
        RunCoordinator.JobSnapshot(
            id: run.id,
            title: run.caseTitle,
            modelID: run.modelID,
            source: run.source ?? "ui",
            client: run.client,
            status: "completed",
            stage: "完成：\(run.overall.displayName)",
            createdAt: run.startedAt,
            startedAt: run.startedAt,
            finishedAt: run.startedAt.addingTimeInterval(run.durationSec),
            run: run,
            errorCode: nil,
            errorMessage: nil
        )
    }

    private static func attachmentKind(forExtension ext: String) -> AttachmentKind? {
        switch ext {
        case "png", "jpg", "jpeg", "webp", "heic", "gif":
            return .image
        case "wav", "mp3", "m4a", "aiff", "aif", "flac":
            return .audio
        case "mp4", "mov", "m4v", "mkv", "webm":
            return .video
        default:
            return nil
        }
    }

    private static func clientString(_ info: [String: Any]?) -> String? {
        guard let info else { return nil }
        guard let rawName = info["name"] as? String else { return nil }
        let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return nil }
        if let rawVersion = info["version"] as? String {
            let version = rawVersion.trimmingCharacters(in: .whitespacesAndNewlines)
            if !version.isEmpty { return "\(name)/\(version)" }
        } else if let num = info["version"] as? NSNumber {
            return "\(name)/\(num.stringValue)"
        }
        return name
    }

    private static func requiredString(_ args: [String: Any], _ key: String) -> String? {
        if let raw = args[key] as? String {
            let s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            return s.isEmpty ? nil : s
        }
        if let n = args[key] as? NSNumber {
            let s = n.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            return s.isEmpty ? nil : s
        }
        return nil
    }

    private static func doubleValue(_ v: Any?) -> Double? {
        switch v {
        case let d as Double: return d
        case let i as Int: return Double(i)
        case let n as NSNumber: return n.doubleValue
        case let s as String: return Double(s.trimmingCharacters(in: .whitespacesAndNewlines))
        default: return nil
        }
    }

    private static func boolValue(_ v: Any?) -> Bool? {
        switch v {
        case let b as Bool: return b
        case let n as NSNumber: return n.boolValue
        case let s as String:
            let t = s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if ["true", "1", "yes"].contains(t) { return true }
            if ["false", "0", "no"].contains(t) { return false }
            return nil
        default: return nil
        }
    }

    private static func isoString(_ date: Date) -> String {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        f.timeZone = TimeZone.current
        return f.string(from: date)
    }

    private static func parseISO8601(_ s: String) -> Date? {
        let f1 = ISO8601DateFormatter()
        f1.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = f1.date(from: s) { return d }
        let f2 = ISO8601DateFormatter()
        f2.formatOptions = [.withInternetDateTime]
        return f2.date(from: s)
    }

    private static func displayTime(_ date: Date) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd HH:mm"
        return f.string(from: date)
    }

    private static func formatBytes(_ bytes: Int64) -> String {
        let b = Double(max(0, bytes))
        if b >= 1_073_741_824 { return String(format: "%.1f GB", b / 1_073_741_824) }
        if b >= 1_048_576 { return String(format: "%.0f MB", b / 1_048_576) }
        if b >= 1024 { return String(format: "%.0f KB", b / 1024) }
        return "\(bytes) B"
    }

    /// 按 UTF-8 字节数截断（不切坏多字节字符），末尾附提示
    private static func truncateUTF8(_ s: String, maxBytes: Int, suffix: String = "") -> String {
        let data = s.data(using: .utf8) ?? Data()
        if data.count <= maxBytes { return s }
        let suffixBytes = suffix.data(using: .utf8)?.count ?? 0
        let budget = max(0, maxBytes - suffixBytes)
        var out = ""
        var used = 0
        for ch in s {
            let n = String(ch).utf8.count
            if used + n > budget { break }
            out.append(ch)
            used += n
        }
        return out + suffix
    }

    private static func encodeRunJSON(_ run: TestRun) -> Data? {
        let enc = JSONEncoder()
        enc.dateEncodingStrategy = .iso8601
        enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        return try? enc.encode(run)
    }

    private static func jsonText(_ obj: [String: Any]) -> String {
        if let data = try? JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys]),
           let s = String(data: data, encoding: .utf8) {
            return s
        }
        return "{}"
    }

    // MARK: - 同步桥接

    /// 把 async 操作转成同步：在后台 detached 任务里执行并阻塞当前（后台）线程等待结果
    private func waitAsync<T>(_ operation: @escaping @Sendable () async -> T) -> T {
        let sem = DispatchSemaphore(value: 0)
        let box = SyncResultBox<T>()
        Task.detached(priority: .userInitiated) {
            let value = await operation()
            box.store(value)
            sem.signal()
        }
        sem.wait()
        if let v = box.load() { return v }
        fatalError("AppControlService.waitAsync: 异步操作未返回结果")
    }
}