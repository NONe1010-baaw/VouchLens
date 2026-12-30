import Foundation

/// 应用级常量。版本号在 Info.plist、CLI 输出、MCP serverInfo 中统一从测试目标读取这里。
public enum TestLensInfo {
    public static let appName = "TestLens"
    public static let version = "0.0.2"
    public static let bundleID = "com.testlens.desktop"
    public static let mcpServerName = "testlens"
    public static let controlPort: Int = 11436
}