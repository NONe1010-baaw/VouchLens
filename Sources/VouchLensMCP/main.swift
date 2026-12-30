import Foundation
import VTCore

/// JSON-RPC 请求 id 的三种状态：缺失、显式 null、普通 JSON 值。
enum RequestID {
    case missing
    case value(Any)
}

enum JSONRPCIDExtractor {
    static func extract(from body: Data) -> RequestID {
        guard let json = try? JSONSerialization.jsonObject(with: body),
              let object = json as? [String: Any] else {
            return .missing
        }

        guard object.keys.contains("id") else {
            return .missing
        }

        return .value(object["id"] ?? NSNull())
    }
}

func printVersion() {
    print("vouchlens-mcp \(VouchLensInfo.version)")
}

func printHelp() {
    print("""
    vouchlens-mcp \(VouchLensInfo.version)

    用法：
      vouchlens-mcp [--app <VouchLens.app 路径>]

    环境变量：
      VOUCHLENS_APP_PATH        指定 VouchLens.app 路径
      VOUCHLENS_CONTROL_PORT    指定测试环境控制端口
      VOUCHLENS_CONTROL_TOKEN   指定测试环境控制令牌
    """)
}

func parseArguments(_ arguments: [String]) throws -> String? {
    var appPath: String?
    var index = 1

    while index < arguments.count {
        let argument = arguments[index]

        switch argument {
        case "--version":
            printVersion()
            exit(0)
        case "--help", "-h":
            printHelp()
            exit(0)
        case "--app":
            guard index + 1 < arguments.count else {
                vouchLensLog("--app 后缺少路径")
                exit(2)
            }
            appPath = arguments[index + 1]
            index += 2
        case let value where value.hasPrefix("--app="):
            appPath = String(value.dropFirst("--app=".count))
            index += 1
        default:
            vouchLensLog("不支持的参数：\(argument)")
            exit(2)
        }
    }

    return appPath
}

func writeStdoutLine(_ data: Data) {
    // 直接用 POSIX write(2)：无缓冲、不需要 fsync（FileHandle.synchronize 对管道会抛错）。
    var out = data
    out.append(0x0A)
    out.withUnsafeBytes { (raw: UnsafeRawBufferPointer) in
        guard let base = raw.baseAddress else { return }
        var offset = 0
        while offset < raw.count {
            let n = write(STDOUT_FILENO, base.advanced(by: offset), raw.count - offset)
            if n <= 0 {
                if errno == EINTR { continue }
                break
            }
            offset += n
        }
    }
}

func writeJSONRPCError(id: Any, message: String) {
    let response: [String: Any] = [
        "jsonrpc": "2.0",
        "error": [
            "code": -32000,
            "message": message
        ],
        "id": id
    ]

    guard let data = try? JSONSerialization.data(withJSONObject: response) else {
        return
    }
    writeStdoutLine(data)
}

func handleMessage(_ body: Data, bridge: ControlBridge) {
    let requestID = JSONRPCIDExtractor.extract(from: body)

    do {
        let response = try bridge.send(body)
        switch response {
        case .noContent:
            return
        case .data(let data):
            writeStdoutLine(data)
        }
    } catch let error as BridgeError {
        guard case .value(let id) = requestID else {
            return
        }
        writeJSONRPCError(id: id, message: error.message)
    } catch {
        guard case .value(let id) = requestID else {
            return
        }
        writeJSONRPCError(id: id, message: "VouchLens request failed: \(error.localizedDescription)")
    }
}

let environment = ProcessInfo.processInfo.environment
let explicitAppPath = try parseArguments(CommandLine.arguments)
let appPath = AppPathResolver.resolve(explicit: explicitAppPath, environment: environment)
let testEndpoint = AppPathResolver.testEndpoint(from: environment)
let bridge = ControlBridge(appPath: appPath, testEndpoint: testEndpoint)
let reader = StdinMessageReader()

while true {
    let message: Data?

    do {
        message = try reader.nextMessage()
    } catch {
        vouchLensLog("读取标准输入帧失败：\(error.localizedDescription)")
        exit(1)
    }

    guard let body = message else {
        exit(0)
    }

    handleMessage(body, bridge: bridge)
}
