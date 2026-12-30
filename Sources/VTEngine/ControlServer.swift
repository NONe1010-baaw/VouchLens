import Foundation
import Network
import VTCore

public struct HTTPRequest {
    public var method: String
    public var path: String
    public var query: String?
    /// key 已转小写
    public var headers: [String: String]
    public var body: Data
}

public struct HTTPResponse {
    public var status: Int
    public var contentType: String
    public var body: Data

    public init(status: Int, contentType: String = "application/json; charset=utf-8", body: Data = Data()) {
        self.status = status
        self.contentType = contentType
        self.body = body
    }

    public static func json(_ obj: [String: Any], status: Int = 200) -> HTTPResponse {
        let data = (try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])) ?? Data()
        return HTTPResponse(status: status, contentType: "application/json; charset=utf-8", body: data)
    }
}

/// 本机控制服务器：只监听 127.0.0.1，Bearer token 鉴权；token 每次启动随机生成写入 control.json（0600）。
/// 路由：GET /health（免鉴权）、POST /control/rpc（桥接用）、POST /mcp（MCP Streamable HTTP 工具入口）。
public final class ControlServer: @unchecked Sendable {
    public static let shared = ControlServer()

    private let queue = DispatchQueue(label: "com.vouchlens.control-server", qos: .userInitiated, attributes: .concurrent)
    private var listener: NWListener?
    private var handler: ((HTTPRequest) -> HTTPResponse)?
    private var token: String = ""
    public private(set) var isRunning = false
    public private(set) var port: Int = VouchLensInfo.controlPort
    public private(set) var lastError: String?

    public init() {}

    public var currentToken: String { token }

    public func start(port: Int = VouchLensInfo.controlPort, handler: @escaping (HTTPRequest) -> HTTPResponse) throws {
        stop(removeControlFile: false)
        guard let nwPort = NWEndpoint.Port(rawValue: UInt16(port)) else {
            throw NSError(domain: "VouchLens.ControlServer", code: 1, userInfo: [NSLocalizedDescriptionKey: "无效端口 \(port)"])
        }
        let params = NWParameters.tcp
        params.allowLocalEndpointReuse = true
        params.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: nwPort)
        let l = try NWListener(using: params)
        self.token = Self.generateToken()
        self.handler = handler
        self.port = port
        self.lastError = nil

        l.stateUpdateHandler = { [weak self] state in
            switch state {
            case .failed(let e):
                self?.lastError = "控制服务启动失败：\(e.localizedDescription)"
                self?.isRunning = false
            case .cancelled:
                self?.isRunning = false
            default:
                break
            }
        }
        l.newConnectionHandler = { [weak self] conn in
            self?.accept(conn)
        }
        l.start(queue: queue)
        self.listener = l
        self.isRunning = true
        try writeControlFile()
    }

    public func stop(removeControlFile: Bool = true) {
        listener?.cancel()
        listener = nil
        handler = nil
        isRunning = false
        if removeControlFile {
            try? FileManager.default.removeItem(at: AppPaths.controlFileURL)
        }
    }

    private func writeControlFile() throws {
        try FileManager.default.createDirectory(at: AppPaths.supportDir, withIntermediateDirectories: true)
        let obj: [String: Any] = [
            "port": port,
            "token": token,
            "pid": ProcessInfo.processInfo.processIdentifier,
            "version": VouchLensInfo.version,
            "scheme": "http"
        ]
        let data = try JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])
        let url = AppPaths.controlFileURL
        try data.write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    private static func generateToken() -> String {
        var bytes = [UInt8](repeating: 0, count: 32)
        _ = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        return bytes.map { String(format: "%02x", $0) }.joined()
    }

    // MARK: - 连接处理

    private func accept(_ conn: NWConnection) {
        conn.stateUpdateHandler = { state in
            if case .failed = state { conn.cancel() }
        }
        conn.start(queue: queue)
        receive(conn, buffer: Data())
    }

    private func receive(_ conn: NWConnection, buffer: Data) {
        conn.receive(minimumIncompleteLength: 1, maximumLength: 128 * 1024) { [weak self] data, _, isComplete, error in
            guard let self else { conn.cancel(); return }
            var buf = buffer
            if let data { buf.append(data) }
            if let req = Self.parseRequest(buf) {
                let resp: HTTPResponse
                if let handler = self.handler {
                    resp = handler(req)
                } else {
                    resp = .json(["error": "server_not_ready"], status: 503)
                }
                Self.send(resp, on: conn)
                return
            }
            if error != nil || isComplete {
                // 不完整请求：直接回 400
                Self.send(.json(["error": "bad_request"], status: 400), on: conn)
                return
            }
            if buf.count > 8 * 1024 * 1024 {
                Self.send(.json(["error": "request_too_large"], status: 413), on: conn)
                return
            }
            self.receive(conn, buffer: buf)
        }
    }

    /// 尝试从缓冲里解析完整 HTTP/1.1 请求（需 Content-Length 定界）
    static func parseRequest(_ data: Data) -> HTTPRequest? {
        let marker = Data([0x0d, 0x0a, 0x0d, 0x0a])
        guard let headerRange = data.range(of: marker) else { return nil }
        let headerData = data.subdata(in: data.startIndex..<headerRange.lowerBound)
        guard let headerString = String(data: headerData, encoding: .utf8) else { return nil }
        let lines = headerString.components(separatedBy: "\r\n")
        guard let first = lines.first else { return nil }
        let parts = first.split(separator: " ")
        guard parts.count >= 2 else { return nil }
        let method = String(parts[0]).uppercased()
        let target = String(parts[1])
        var path = target
        var query: String? = nil
        if let q = target.firstIndex(of: "?") {
            path = String(target[..<q])
            query = String(target[target.index(after: q)...])
        }
        var headers: [String: String] = [:]
        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            let key = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
            let value = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            headers[key] = value
        }
        let contentLength = Int(headers["content-length"] ?? "0") ?? 0
        let bodyStart = headerRange.upperBound
        let available = data.distance(from: bodyStart, to: data.endIndex)
        if available < contentLength { return nil }
        let bodyEnd = data.index(bodyStart, offsetBy: contentLength)
        let body = data.subdata(in: bodyStart..<bodyEnd)
        return HTTPRequest(method: method, path: path, query: query, headers: headers, body: body)
    }

    private static func reason(_ status: Int) -> String {
        switch status {
        case 200: return "OK"
        case 204: return "No Content"
        case 400: return "Bad Request"
        case 401: return "Unauthorized"
        case 404: return "Not Found"
        case 405: return "Method Not Allowed"
        case 413: return "Payload Too Large"
        case 415: return "Unsupported Media Type"
        case 503: return "Service Unavailable"
        default: return "Status"
        }
    }

    private static func send(_ resp: HTTPResponse, on conn: NWConnection) {
        var head = "HTTP/1.1 \(resp.status) \(reason(resp.status))\r\n"
        head += "Content-Type: \(resp.contentType)\r\n"
        head += "Content-Length: \(resp.body.count)\r\n"
        head += "Connection: close\r\n"
        head += "Cache-Control: no-store\r\n"
        head += "\r\n"
        var out = Data(head.utf8)
        out.append(resp.body)
        conn.send(content: out, completion: .contentProcessed { _ in
            conn.cancel()
        })
    }
}