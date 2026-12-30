import Foundation
import ImageIO
import CoreGraphics
import VTCore
import UniformTypeIdentifiers

public enum MediaError: LocalizedError {
    case unreadable(String)
    case toolMissing(String)
    case toolFailed(String, Int32, String)
    case empty(String)

    public var errorDescription: String? {
        switch self {
        case .unreadable(let p): return "无法读取媒体文件：\(p)"
        case .toolMissing(let name): return "缺少外部工具：\(name)"
        case .toolFailed(let name, let code, let msg): return "\(name) 执行失败（退出码 \(code)）：\(msg)"
        case .empty(let msg): return msg
        }
    }
}

/// 图片预处理：限制长边、转 JPEG，并生成 data URL 供视觉模型直接输入。
public enum ImagePrep {
    public struct Prepared: Sendable {
        public let data: Data
        public let mime: String
        public let width: Int
        public let height: Int
        public var dataURL: String { "data:\(mime);base64,\(data.base64EncodedString())" }
    }

    public static func prepare(path: String, maxEdge: Int) throws -> Prepared {
        let url = URL(fileURLWithPath: AppPaths.expand(path))
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil) else {
            throw MediaError.unreadable(path)
        }

        let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any]
        let srcW = (props?[kCGImagePropertyPixelWidth] as? Int) ?? 0
        let srcH = (props?[kCGImagePropertyPixelHeight] as? Int) ?? 0

        var cg: CGImage?
        if max(srcW, srcH) > maxEdge {
            let opts: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: maxEdge,
                kCGImageSourceShouldCacheImmediately: true
            ]
            cg = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary)
        } else {
            cg = CGImageSourceCreateImageAtIndex(src, 0, nil)
        }
        guard let image = cg else { throw MediaError.unreadable(path) }

        let data = try encodeJPEG(image, quality: 0.9)
        return Prepared(data: data, mime: "image/jpeg", width: image.width, height: image.height)
    }

    public static func encodeJPEG(_ image: CGImage, quality: Double) throws -> Data {
        let out = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw MediaError.unreadable("jpeg encode")
        }
        let opts: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: quality]
        CGImageDestinationAddImage(dest, image, opts as CFDictionary)
        guard CGImageDestinationFinalize(dest) else { throw MediaError.unreadable("jpeg encode") }
        return out as Data
    }
}