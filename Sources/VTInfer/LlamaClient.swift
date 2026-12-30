import Foundation
import VTCore

public enum LlamaError: LocalizedError {
    case http(Int, String)
    case badResponse(String)
    case emptyOutput

    public var errorDescription: String? {
        switch self {
        case .http(let code, let body): return "模型服务返回 \(code)：\(String(body.prefix(300)))"
        case .badResponse(let s): return "模型服务响应格式异常：\(s)"
        case .emptyOutput: return "模型没有输出内容"
        }
    }
}

/// llama-server 的 OpenAI 兼容客户端（/v1/chat/completions、/v1/models）。
public struct LlamaClient: Sendable {
    public let baseURL: URL

    public init(port: Int) {
        self.baseURL = URL(string: "http://127.0.0.1:\(port)")!
    }

    public init(baseURL: URL) {
        self.baseURL = baseURL
    }

    /// 返回 /v1/models 的模型 id 列表；503（加载中）会抛错。
    public func models(timeout: TimeInterval = 3) async throws -> [String] {
        var req = URLRequest(url: baseURL.appendingPathComponent("v1/models"))
        req.timeoutInterval = timeout
        let (data, resp) = try await URLSession.shared.data(for: req)
        guard let http = resp as? HTTPURLResponse else { throw LlamaError.badResponse("no http response") }
        guard http.statusCode == 200 else {
            throw LlamaError.http(http.statusCode, String(data: data, encoding: .utf8) ?? "")
        }
        guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              let arr = obj["data"] as? [[String: Any]] else {
            throw LlamaError.badResponse("missing data")
        }
        return arr.compactMap { $0["id"] as? String }
    }

    public func chat(messages: [[String: Any]],
                     maxTokens: Int = 512,
                     temperature: Double = 0,
                     templateKwargs: [String: Any]? = nil,
                     timeout: TimeInterval = 900) async throws -> String {
        var payload: [String: Any] = [
            "model": "local",
            "messages": messages,
            "max_tokens": maxTokens,
            "temperature": temperature,
            "stream": false
        ]
        if let templateKwargs { payload["chat_template_kwargs"] = templateKwargs }
        var req = URLRequest(url: baseURL.appendingPathComponent("v1/chat/completions"))
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.timeoutInterval = timeout
        req.httpBody = try JSONSerialization.data(withJSONObject: payload)
        let (data, resp) = try await URLSession.shared.data(for: req)
        guard let http = resp as? HTTPURLResponse else { throw LlamaError.badResponse("no http response") }
        guard http.statusCode == 200 else {
            throw LlamaError.http(http.statusCode, String(data: data, encoding: .utf8) ?? "")
        }
        guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              let choices = obj["choices"] as? [[String: Any]],
              let first = choices.first else {
            throw LlamaError.badResponse("missing choices")
        }
        if let msg = first["message"] as? [String: Any] {
            if let content = msg["content"] as? String, !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return content
            }
            if let content = msg["content"] as? [[String: Any]] {
                let joined = content.compactMap { $0["text"] as? String }.joined()
                if !joined.isEmpty { return joined }
            }
        }
        if let text = first["text"] as? String, !text.isEmpty { return text }
        throw LlamaError.emptyOutput
    }

    // MARK: 多模态 content parts

    public static func textPart(_ text: String) -> [String: Any] {
        ["type": "text", "text": text]
    }

    public static func imagePart(dataURL: String) -> [String: Any] {
        ["type": "image_url", "image_url": ["url": dataURL]]
    }

    public static func audioPart(wavBase64: String, format: String = "wav") -> [String: Any] {
        ["type": "input_audio", "input_audio": ["data": wavBase64, "format": format]]
    }

    public static func videoPart(url: String) -> [String: Any] {
        ["type": "video_url", "video_url": ["url": url]]
    }
}