import Foundation
import VTCore

/// stdio 桥使用的本地控制服务地址。
struct ControlEndpoint: Equatable {
    let port: Int
    let token: String
}

/// 桥接过程中的可恢复或最终错误；JSON-RPC 错误码统一为 -32000。
enum BridgeError: Error {
    case unavailable(String)
    case connection(String)
    case unauthorized(String)
    case http(statusCode: Int, message: String)
    case network(String)

    var code: Int { -32000 }

    var message: String {
        switch self {
        case .unavailable(let reason):
            return "VouchLens app unavailable: \(reason)"
        case .connection(let reason):
            return "VouchLens connection failed: \(reason)"
        case .unauthorized:
            return "VouchLens control authentication failed"
        case .http(let statusCode, let message):
            return message.isEmpty ? "VouchLens control request failed: HTTP \(statusCode)" : message
        case .network(let reason):
            return "VouchLens request failed: \(reason)"
        }
    }

    var isConnectionFailure: Bool {
        if case .connection = self {
            return true
        }
        return false
    }

    var isUnauthorized: Bool {
        if case .unauthorized = self {
            return true
        }
        return false
    }

    var isRetryable: Bool {
        isConnectionFailure || isUnauthorized
    }
}

/// 控制接口返回内容：空响应不向 stdout 写任何内容。
enum BridgeResponse {
    case noContent
    case data(Data)
}

/// 解析 App 路径、测试环境变量和 control.json，并负责同步 HTTP 转发。
final class ControlBridge {
    private struct ControlFile: Decodable {
        let port: Int?
        let token: String?
        let pid: Int?
        let version: String?
        let scheme: String?
    }

    private final class ResponseBox {
        var data: Data?
        var response: URLResponse?
        var error: Error?
    }

    private let appPath: URL?
    private let testEndpoint: ControlEndpoint?
    private let session: URLSession
    private var endpoint: ControlEndpoint?
    private var didLaunchDuringBootstrap = false

    private let bootstrapTimeout: TimeInterval = 25
    private let pollInterval: TimeInterval = 0.25
    private let healthTimeout: TimeInterval = 1
    private let requestTimeout: TimeInterval = 120

    init(appPath: URL?, testEndpoint: ControlEndpoint?) {
        self.appPath = appPath
        self.testEndpoint = testEndpoint
        self.endpoint = testEndpoint

        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = requestTimeout
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        self.session = URLSession(configuration: configuration)
    }

    /// 发送一条原始 JSON-RPC 消息。连接被拒或 401 时，重新引导并重试一次。
    func send(_ body: Data) throws -> BridgeResponse {
        do {
            try ensureReady()
            return try performRPC(body)
        } catch let error as BridgeError where error.isRetryable {
            try recoverAfterTransportFailure()
            return try performRPC(body)
        }
    }

    private func ensureReady() throws {
        if let endpoint {
            do {
                try performHealthCheck(endpoint)
                return
            } catch {
                // 继续走完整引导流程；control.json 可能已更新。
            }
        }

        try bootstrap(allowLaunch: true)
    }

    private func recoverAfterTransportFailure() throws {
        endpoint = nil
        try bootstrap(allowLaunch: true)
    }

    private func bootstrap(allowLaunch: Bool) throws {
        didLaunchDuringBootstrap = false
        let deadline = Date().addingTimeInterval(bootstrapTimeout)
        var lastReason = "控制服务尚未就绪"
        var hasLoggedMissingControlFile = false

        while true {
            if let testEndpoint {
                endpoint = testEndpoint
            } else if let loaded = loadControlFile() {
                endpoint = loaded
                hasLoggedMissingControlFile = false
            } else {
                endpoint = nil
                if !hasLoggedMissingControlFile {
                    vouchLensLog("尚未找到有效的 control.json，将继续等待")
                    hasLoggedMissingControlFile = true
                }
                lastReason = "control.json 不可用"
            }

            if let endpoint {
                do {
                    try performHealthCheck(endpoint)
                    vouchLensLog("已连接 VouchLens 控制服务")
                    return
                } catch {
                    lastReason = error.localizedDescription
                }
            }

            if allowLaunch, testEndpoint == nil, !didLaunchDuringBootstrap {
                if let launchReason = launchAppIfNeeded() {
                    lastReason = launchReason
                }
                didLaunchDuringBootstrap = true
            }

            let remaining = deadline.timeIntervalSinceNow
            if remaining <= 0 {
                vouchLensLog("等待 VouchLens 控制服务超时：\(lastReason)")
                throw BridgeError.unavailable(lastReason)
            }

            Thread.sleep(forTimeInterval: min(pollInterval, remaining))
        }
    }

    private func loadControlFile() -> ControlEndpoint? {
        let url = AppPaths.controlFileURL

        guard let data = try? Data(contentsOf: url) else {
            return nil
        }

        do {
            let file = try JSONDecoder().decode(ControlFile.self, from: data)
            let port: Int
            if let filePort = file.port, (1...65535).contains(filePort) {
                port = filePort
            } else {
                port = VouchLensInfo.controlPort
            }

            guard let token = file.token?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !token.isEmpty else {
                vouchLensLog("control.json 缺少有效的 token")
                return nil
            }

            return ControlEndpoint(port: port, token: token)
        } catch {
            vouchLensLog("control.json 解析失败")
            return nil
        }
    }

    private func launchAppIfNeeded() -> String? {
        guard let appPath else {
            return "未配置 VouchLens.app 路径"
        }

        guard FileManager.default.fileExists(atPath: appPath.path) else {
            return "VouchLens.app 不存在：\(appPath.path)"
        }

        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/open")
        process.arguments = ["-g", appPath.path]

        do {
            try process.run()
            process.waitUntilExit()
        } catch {
            return "无法后台启动 VouchLens.app：\(error.localizedDescription)"
        }

        if process.terminationStatus != 0 {
            return "后台启动 VouchLens.app 失败，退出码 \(process.terminationStatus)"
        }

        vouchLensLog("已请求后台启动 VouchLens.app，不激活前台")
        return nil
    }

    private func performHealthCheck(_ endpoint: ControlEndpoint) throws {
        let url = try makeURL(endpoint: endpoint, path: "/health")
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = healthTimeout

        let (_, response) = try performSynchronous(request)
        guard let httpResponse = response as? HTTPURLResponse,
              httpResponse.statusCode == 200 else {
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            throw BridgeError.unavailable("健康检查未成功（HTTP \(status)）")
        }
    }

    private func performRPC(_ body: Data) throws -> BridgeResponse {
        guard let endpoint else {
            throw BridgeError.unavailable("没有可用的控制服务地址")
        }

        let url = try makeURL(endpoint: endpoint, path: "/control/rpc")
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = requestTimeout
        request.setValue("Bearer \(endpoint.token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = body

        let data: Data
        let response: URLResponse
        do {
            (data, response) = try performSynchronous(request)
        } catch let error as BridgeError {
            throw error
        } catch let urlError as URLError where isRetryableConnectionError(urlError) {
            throw BridgeError.connection(urlError.localizedDescription)
        } catch {
            throw BridgeError.network(error.localizedDescription)
        }

        guard let httpResponse = response as? HTTPURLResponse else {
            throw BridgeError.network("控制服务返回了无效响应")
        }

        switch httpResponse.statusCode {
        case 200:
            guard !data.isEmpty else {
                return .noContent
            }
            return .data(data)
        case 204:
            return .noContent
        case 401:
            throw BridgeError.unauthorized("HTTP 401")
        default:
            throw BridgeError.http(
                statusCode: httpResponse.statusCode,
                message: "VouchLens control request failed: HTTP \(httpResponse.statusCode)"
            )
        }
    }

    private func makeURL(endpoint: ControlEndpoint, path: String) throws -> URL {
        var components = URLComponents()
        components.scheme = "http"
        components.host = "127.0.0.1"
        components.port = endpoint.port
        components.path = path

        guard let url = components.url else {
            throw BridgeError.unavailable("无法构造控制服务 URL")
        }
        return url
    }

    private func performSynchronous(_ request: URLRequest) throws -> (Data, URLResponse) {
        let box = ResponseBox()
        let semaphore = DispatchSemaphore(value: 0)

        let task = session.dataTask(with: request) { data, response, error in
            box.data = data
            box.response = response
            box.error = error
            semaphore.signal()
        }
        task.resume()
        semaphore.wait()

        if let error = box.error {
            throw error
        }

        guard let response = box.response else {
            throw BridgeError.network("控制服务没有返回响应")
        }

        return (box.data ?? Data(), response)
    }

    private func isRetryableConnectionError(_ error: Error) -> Bool {
        guard let urlError = error as? URLError else {
            return false
        }

        switch urlError.code {
        case .cannotConnectToHost,
             .cannotFindHost,
             .dnsLookupFailed,
             .notConnectedToInternet:
            return true
        default:
            return false
        }
    }
}

/// 解析命令行、环境变量与默认 App 路径。
enum AppPathResolver {
    static func resolve(explicit: String?, environment: [String: String]) -> URL? {
        if let path = normalized(explicit) {
            return URL(fileURLWithPath: AppPaths.expand(path))
        }

        if let path = normalized(environment["VOUCHLENS_APP_PATH"]) {
            return URL(fileURLWithPath: AppPaths.expand(path))
        }

        if let inferred = inferredFromExecutable() {
            return inferred
        }

        let homeApplications = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Applications/VouchLens.app", isDirectory: true)
        let systemApplications = URL(fileURLWithPath: "/Applications/VouchLens.app", isDirectory: true)
        let candidates = [homeApplications, systemApplications]

        return candidates.first {
            FileManager.default.fileExists(atPath: $0.path)
        } ?? candidates.first
    }

    static func testEndpoint(from environment: [String: String]) -> ControlEndpoint? {
        guard let portText = normalized(environment["VOUCHLENS_CONTROL_PORT"]),
              let port = Int(portText),
              (1...65535).contains(port),
              let token = normalized(environment["VOUCHLENS_CONTROL_TOKEN"]) else {
            return nil
        }

        return ControlEndpoint(port: port, token: token)
    }

    private static func inferredFromExecutable() -> URL? {
        guard let rawPath = ProcessInfo.processInfo.arguments.first,
              !rawPath.isEmpty else {
            return nil
        }

        var executable = URL(fileURLWithPath: AppPaths.expand(rawPath))
        let components = executable.pathComponents

        guard components.count >= 3,
              components[components.count - 2] == "MacOS",
              components[components.count - 3] == "Contents" else {
            return nil
        }

        for _ in 0..<3 {
            executable = executable.deletingLastPathComponent()
        }
        return executable
    }

    private static func normalized(_ value: String?) -> String? {
        guard let value = value?.trimmingCharacters(in: .whitespacesAndNewlines),
              !value.isEmpty else {
            return nil
        }
        return value
    }
}

/// 仅向 stderr 写运行日志；不得写入 token、请求体或响应体。
func vouchLensLog(_ message: String) {
    let line = "vouchlens-mcp: \(message)\n"
    FileHandle.standardError.write(Data(line.utf8))
}
