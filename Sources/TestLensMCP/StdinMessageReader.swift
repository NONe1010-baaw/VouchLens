import Foundation

/// 从标准输入读取 MCP 消息；同时支持换行 JSON 与 Content-Length 分帧。
final class StdinMessageReader {
    enum ReadError: Error {
        case incompleteFrame
        case invalidContentLength
    }

    private let fd: Int32
    private var buffer = Data()

    init(fd: Int32 = STDIN_FILENO) {
        self.fd = fd
    }

    /// 用 POSIX read(2) 读一块：管道上有多少读多少立即返回（NSFileHandle.read(upToCount:) 在管道上会等凑满或 EOF）。
    /// 返回 nil 表示 EOF。
    private func readChunk(_ maxBytes: Int) -> Data? {
        var bytes = [UInt8](repeating: 0, count: max(1, maxBytes))
        while true {
            let n = read(fd, &bytes, bytes.count)
            if n < 0 {
                if errno == EINTR { continue }
                return nil
            }
            if n == 0 { return nil }
            return Data(bytes[0..<n])
        }
    }

    /// 返回一条完整消息；标准输入到达 EOF 且没有未完成数据时返回 nil。
    func nextMessage() throws -> Data? {
        while true {
            guard let line = try readLine() else {
                return nil
            }

            if Self.isBlank(line) {
                continue
            }

            if Self.isContentLengthHeader(line) {
                return try readContentLengthFrame(firstHeader: line)
            }

            return line
        }
    }

    private func readContentLengthFrame(firstHeader: Data) throws -> Data {
        var contentLength: Int? = Self.contentLength(from: firstHeader)

        while true {
            guard let header = try readLine() else {
                throw ReadError.incompleteFrame
            }

            if Self.isBlank(header) {
                break
            }

            if contentLength == nil, Self.isContentLengthHeader(header) {
                contentLength = Self.contentLength(from: header)
            }
        }

        guard let length = contentLength, length >= 0 else {
            throw ReadError.invalidContentLength
        }

        return try readExact(length)
    }

    private func readExact(_ count: Int) throws -> Data {
        while buffer.count < count {
            let need = count - buffer.count
            guard let chunk = readChunk(min(need, 64 * 1024)), !chunk.isEmpty else {
                throw ReadError.incompleteFrame
            }
            buffer.append(chunk)
        }

        let body = buffer.prefix(count)
        buffer.removeFirst(count)
        return Data(body)
    }

    /// 读取一行，自动去掉行尾换行；EOF 时若仍有数据则返回最后一段。
    private func readLine() throws -> Data? {
        while true {
            if let newlineIndex = buffer.firstIndex(of: 0x0A) {
                var line = buffer.subdata(in: buffer.startIndex..<newlineIndex)
                buffer.removeSubrange(buffer.startIndex..<(newlineIndex + 1))
                if line.last == 0x0D {
                    line.removeLast()
                }
                return line
            }

            guard let chunk = readChunk(4096) else {
                if buffer.isEmpty {
                    return nil
                }
                let remaining = buffer
                buffer.removeAll()
                return remaining
            }

            if chunk.isEmpty {
                if buffer.isEmpty {
                    return nil
                }
                let remaining = buffer
                buffer.removeAll()
                return remaining
            }

            buffer.append(chunk)
        }
    }

    private static func isBlank(_ data: Data) -> Bool {
        guard let text = String(data: data, encoding: .utf8) else {
            return false
        }
        return text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private static func isContentLengthHeader(_ data: Data) -> Bool {
        guard let text = String(data: data, encoding: .utf8) else {
            return false
        }
        return text.trimmingCharacters(in: .whitespaces)
            .lowercased()
            .hasPrefix("content-length:")
    }

    private static func contentLength(from header: Data) -> Int? {
        guard let text = String(data: header, encoding: .utf8) else {
            return nil
        }

        let components = text.split(separator: ":", maxSplits: 1)
        guard components.count == 2 else {
            return nil
        }

        let value = components[1].trimmingCharacters(in: .whitespaces)
        return Int(value)
    }
}
