import Foundation

/// 应用级常量。版本号在 Info.plist、CLI 输出、MCP serverInfo 中统一从测试目标读取这里。
public enum VouchLensInfo {
    public static let appName = "VouchLens"
    public static let version = "0.0.3"
    public static let bundleID = "com.vouchlens.desktop"
    public static let mcpServerName = "vouchlens"
    public static let controlPort: Int = 11436
}