import Foundation

/// 工具调用返回
public struct MCPToolOutput {
    public var isError: Bool
    public var text: String
    public var structured: [String: Any]

    public init(isError: Bool, text: String, structured: [String: Any]) {
        self.isError = isError
        self.text = text
        self.structured = structured
    }
}

/// 由 App 侧实现：执行工具、提供 resources
public protocol MCPToolExecutor: AnyObject {
    func callTool(name: String, arguments: [String: Any], clientInfo: [String: Any]?) -> MCPToolOutput
    func resources() -> [[String: Any]]
    func resourceTemplates() -> [[String: Any]]
    /// 返回 {"uri":..., "mimeType":..., "text":...}（App 内负责补全 error 也走这里）
    func readResource(uri: String) -> [String: Any]?
}

public extension MCPToolExecutor {
    func resourceTemplates() -> [[String: Any]] {
        [
            [
                "uriTemplate": "vouchlens://runs/{runId}/report",
                "name": "判定报告",
                "description": "某次判定的 report.md 原文（markdown）",
                "mimeType": "text/markdown"
            ],
            [
                "uriTemplate": "vouchlens://runs/{runId}/result",
                "name": "判定结果",
                "description": "某次判定的完整判定结果 JSON",
                "mimeType": "application/json"
            ]
        ]
    }
}

/// MCP JSON-RPC 调度（基线 2026-07-28：无握手无会话；兼容 2025-11-25 initialize 客户端）。
public final class MCPDispatcher {
    public static let modernVersion = "2026-07-28"
    public static let supportedVersions = ["2026-07-28"]
    public static let legacyVersions = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]

    public static let metaProtocolVersion = "io.modelcontextprotocol/protocolVersion"
    public static let metaClientCapabilities = "io.modelcontextprotocol/clientCapabilities"
    public static let metaClientInfo = "io.modelcontextprotocol/clientInfo"
    public static let metaServerInfo = "io.modelcontextprotocol/serverInfo"

    public let serverName: String
    public let serverVersion: String
    public let executor: MCPToolExecutor

    public init(executor: MCPToolExecutor, serverName: String = "vouchlens", serverVersion: String = "0.0.3") {
        self.executor = executor
        self.serverName = serverName
        self.serverVersion = serverVersion
    }

    public var serverInfo: [String: Any] { ["name": serverName, "version": serverVersion, "title": "VouchLens 多模态判定器"] }

    public var capabilities: [String: Any] {
        [
            "tools": ["listChanged": false],
            "resources": ["subscribe": false, "listChanged": false]
        ]
    }

    public var instructions: String {
        "VouchLens 是多模态测试判定器：用本机 ≤4B 模型按期望结果逐检查点给出 通过/不通过/存疑。先调 vouchlens_status 看模型和权限；再调 vouchlens_judge 传期望结果和证据文件绝对路径（图片/音频/视频）；未完成时用 vouchlens_run_wait 继续等。"
    }

    /// 处理一条 JSON-RPC 消息。返回 nil 表示通知（无需响应）。
    public func handle(_ message: [String: Any], requireModern: Bool = false) -> [String: Any]? {
        let hasID = message.keys.contains("id")
        let idValue: Any? = hasID ? message["id"] : nil
        guard let method = message["method"] as? String else {
            return hasID ? errorResponse(id: idValue, code: -32600, message: "Invalid Request: missing method") : nil
        }
        if let v = message["jsonrpc"] as? String, v != "2.0" {
            return hasID ? errorResponse(id: idValue, code: -32600, message: "Invalid Request: jsonrpc must be \"2.0\"") : nil
        }
        // 通知：不回
        if !hasID { return nil }

        var params: [String: Any] = [:]
        if let raw = message["params"] {
            if let p = raw as? [String: Any] { params = p } else {
                return errorResponse(id: idValue, code: -32602, message: "Invalid params: params must be an object")
            }
        }
        let meta = params["_meta"] as? [String: Any]
        let pv = meta?[Self.metaProtocolVersion] as? String
        let caps = meta?[Self.metaClientCapabilities]

        // 版本与 _meta 校验
        var modern = false
        if requireModern {
            guard let pv else {
                return errorResponse(id: idValue, code: -32602, message: "Invalid params: missing _meta.\(Self.metaProtocolVersion)")
            }
            guard Self.supportedVersions.contains(pv) else {
                return errorResponse(id: idValue, code: -32022, message: "Unsupported protocol version: \(pv)", data: ["supportedVersions": Self.supportedVersions])
            }
            guard caps != nil else {
                return errorResponse(id: idValue, code: -32602, message: "Invalid params: missing _meta.\(Self.metaClientCapabilities)")
            }
            modern = true
        } else if let pv {
            // 带了 _meta.protocolVersion 就按现代协议校验
            guard Self.supportedVersions.contains(pv) else {
                return errorResponse(id: idValue, code: -32022, message: "Unsupported protocol version: \(pv)", data: ["supportedVersions": Self.supportedVersions])
            }
            guard caps != nil else {
                return errorResponse(id: idValue, code: -32602, message: "Invalid params: missing _meta.\(Self.metaClientCapabilities)")
            }
            modern = true
        }

        switch method {
        case "server/discover":
            guard modern else {
                return errorResponse(id: idValue, code: -32602, message: "Invalid params: server/discover requires _meta.\(Self.metaProtocolVersion) and _meta.\(Self.metaClientCapabilities)")
            }
            var result: [String: Any] = [
                "resultType": "complete",
                "supportedVersions": Self.supportedVersions,
                "capabilities": capabilities,
                "instructions": instructions,
                "ttlMs": 60000,
                "cacheScope": "private",
                "_meta": [Self.metaServerInfo: serverInfo]
            ]
            // 保持 result 原始键序不重要
            result["resultType"] = "complete"
            return response(id: idValue, result: result)

        case "initialize":
            let requested = params["protocolVersion"] as? String
            let chosen: String
            if let requested, Self.legacyVersions.contains(requested) {
                chosen = requested
            } else {
                chosen = Self.legacyVersions[0]
            }
            return response(id: idValue, result: [
                "protocolVersion": chosen,
                "capabilities": capabilities,
                "serverInfo": serverInfo,
                "instructions": instructions
            ])

        case "ping":
            return response(id: idValue, result: modern ? withServerMeta([:]) : [:])

        case "tools/list":
            var result: [String: Any] = ["tools": ToolCatalog.tools]
            return response(id: idValue, result: modern ? withModernCache(withServerMeta(result)) : result)

        case "tools/call":
            guard let name = params["name"] as? String, !name.isEmpty else {
                return errorResponse(id: idValue, code: -32602, message: "Invalid params: tool name is required")
            }
            guard ToolCatalog.toolNames.contains(name) else {
                return errorResponse(id: idValue, code: -32602, message: "Unknown tool: \(name)", data: ["availableTools": ToolCatalog.toolNames])
            }
            let arguments = params["arguments"] as? [String: Any] ?? [:]
            let clientInfo = meta?[Self.metaClientInfo] as? [String: Any]
            let out = executor.callTool(name: name, arguments: arguments, clientInfo: clientInfo)
            var result: [String: Any] = [
                "content": [["type": "text", "text": out.text]],
                "structuredContent": out.structured,
                "isError": out.isError
            ]
            return response(id: idValue, result: modern ? withServerMeta(result) : result)

        case "resources/list":
            var result: [String: Any] = ["resources": executor.resources()]
            return response(id: idValue, result: modern ? withModernCache(withServerMeta(result)) : result)

        case "resources/templates/list":
            var result: [String: Any] = ["resourceTemplates": executor.resourceTemplates()]
            return response(id: idValue, result: modern ? withModernCache(withServerMeta(result)) : result)

        case "resources/read":
            guard let uri = params["uri"] as? String, !uri.isEmpty else {
                return errorResponse(id: idValue, code: -32602, message: "Invalid params: uri is required")
            }
            guard let content = executor.readResource(uri: uri) else {
                return errorResponse(id: idValue, code: -32602, message: "Resource not found: \(uri)")
            }
            var result: [String: Any] = ["contents": [content]]
            return response(id: idValue, result: modern ? withModernCache(withServerMeta(result)) : result)

        case "prompts/list":
            var result: [String: Any] = ["prompts": []]
            return response(id: idValue, result: modern ? withModernCache(withServerMeta(result)) : result)

        case "notifications/initialized", "notifications/cancelled":
            return nil

        default:
            return errorResponse(id: idValue, code: -32601, message: "Method not found: \(method)")
        }
    }

    /// 处理一段 JSON 文本（单条消息）。返回要写回的 JSON 数据（通知时 nil）。
    public func handleJSON(_ data: Data, requireModern: Bool = false) -> (output: Data?, errorCode: Int?) {
        guard let obj = try? JSONSerialization.jsonObject(with: data) else {
            let resp = errorResponse(id: nil, code: -32700, message: "Parse error")
            return (try? JSONSerialization.data(withJSONObject: resp, options: [.sortedKeys]), -32700)
        }
        if let arr = obj as? [[String: Any]] {
            // 批量请求：逐条处理，返回非 nil 的响应数组
            var outs: [[String: Any]] = []
            for msg in arr {
                if let r = handle(msg, requireModern: requireModern) { outs.append(r) }
            }
            if outs.isEmpty { return (nil, nil) }
            return (try? JSONSerialization.data(withJSONObject: outs, options: [.sortedKeys]), nil)
        }
        guard let dict = obj as? [String: Any] else {
            let resp = errorResponse(id: nil, code: -32600, message: "Invalid Request")
            return (try? JSONSerialization.data(withJSONObject: resp, options: [.sortedKeys]), -32600)
        }
        guard let resp = handle(dict, requireModern: requireModern) else { return (nil, nil) }
        return (try? JSONSerialization.data(withJSONObject: resp, options: [.sortedKeys]), nil)
    }

    // MARK: - helpers

    private func withServerMeta(_ result: [String: Any]) -> [String: Any] {
        var r = result
        var m = (r["_meta"] as? [String: Any]) ?? [:]
        m[Self.metaServerInfo] = serverInfo
        r["_meta"] = m
        return r
    }

    private func withModernCache(_ result: [String: Any]) -> [String: Any] {
        var r = result
        r["resultType"] = "complete"
        r["ttlMs"] = 60000
        r["cacheScope"] = "private"
        return r
    }

    private func response(id: Any?, result: [String: Any]) -> [String: Any] {
        ["jsonrpc": "2.0", "id": id ?? NSNull(), "result": result]
    }

    private func errorResponse(id: Any?, code: Int, message: String, data: Any? = nil) -> [String: Any] {
        var err: [String: Any] = ["code": code, "message": message]
        if let data { err["data"] = data }
        return ["jsonrpc": "2.0", "id": id ?? NSNull(), "error": err]
    }
}

/// HTTP 传输层对现代协议要求的请求头校验（Streamable HTTP 入口 /mcp）。
public enum MCPHttpRules {
    public static let hProtocolVersion = "mcp-protocol-version"
    public static let hMethod = "mcp-method"
    public static let hName = "mcp-name"

    public struct HeaderError: Error {
        public var code: Int
        public var message: String
    }

    /// headers 的 key 需已转小写。
    public static func validate(body: [String: Any], lowercaseHeaders h: [String: String]) -> HeaderError? {
        guard let method = body["method"] as? String else { return nil } // 让 dispatcher 报 -32600
        let params = body["params"] as? [String: Any] ?? [:]

        guard let hMethod = h[hMethod], !hMethod.isEmpty else {
            return HeaderError(code: -32020, message: "Missing required header: Mcp-Method")
        }
        guard hMethod == method else {
            return HeaderError(code: -32020, message: "Header Mcp-Method (\(hMethod)) does not match body method (\(method))")
        }
        if method == "tools/call" || method == "resources/read" {
            let expected = (method == "tools/call") ? (params["name"] as? String ?? "") : (params["uri"] as? String ?? "")
            guard let hName = h[hName], !hName.isEmpty else {
                return HeaderError(code: -32020, message: "Missing required header: Mcp-Name")
            }
            guard hName == expected else {
                return HeaderError(code: -32020, message: "Header Mcp-Name (\(hName)) does not match \(method == "tools/call" ? "params.name" : "params.uri") (\(expected))")
            }
        }
        guard let pv = h[hProtocolVersion], !pv.isEmpty else {
            return HeaderError(code: -32020, message: "Missing required header: MCP-Protocol-Version")
        }
        if !MCPDispatcher.supportedVersions.contains(pv) {
            return HeaderError(code: -32022, message: "Unsupported protocol version: \(pv)")
        }
        return nil
    }
}