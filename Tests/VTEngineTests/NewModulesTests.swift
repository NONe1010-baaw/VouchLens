import XCTest
import VTCore
import VTInfer
import VTMCP
import VTEngine

/// M5 新增模块单元测试（契约 docs/模块接口契约.md §8）。
/// 只覆盖纯逻辑与临时目录文件状态；不联网、不启动引擎、不读写真实 ~/models 与 ~/Library。
final class NewModulesTests: XCTestCase {

    // MARK: - 1. ToolCatalog

    func testToolCatalogFixedOrderAndFields() throws {
        let expectedNames = [
            "vouchlens_status",
            "vouchlens_judge",
            "vouchlens_run_wait",
            "vouchlens_run_get",
            "vouchlens_run_cancel",
            "vouchlens_history_list",
            "vouchlens_report_get",
            "vouchlens_models_list",
            "vouchlens_models_download"
        ]

        XCTAssertEqual(ToolCatalog.toolNames.count, 9)
        XCTAssertEqual(ToolCatalog.toolNames, expectedNames)
        XCTAssertEqual(ToolCatalog.tools.count, 9)

        for (index, tool) in ToolCatalog.tools.enumerated() {
            XCTAssertEqual(tool["name"] as? String, ToolCatalog.toolNames[index],
                           "第 \(index) 个工具的 name 与 toolNames 不一致")
            XCTAssertNotNil(tool["title"] as? String, "\(tool["name"] ?? "?") 缺少 title")
            XCTAssertNotNil(tool["description"] as? String, "\(tool["name"] ?? "?") 缺少 description")
            XCTAssertNotNil(tool["inputSchema"] as? [String: Any], "\(tool["name"] ?? "?") 缺少 inputSchema")
            XCTAssertNotNil(tool["outputSchema"] as? [String: Any], "\(tool["name"] ?? "?") 缺少 outputSchema")
            XCTAssertNotNil(tool["annotations"] as? [String: Any], "\(tool["name"] ?? "?") 缺少 annotations")
        }

        // 整个工具数组必须能序列化为 JSON（含 schema/annotations 等嵌套结构）
        XCTAssertNoThrow(try JSONSerialization.data(withJSONObject: ToolCatalog.tools))
    }

    // MARK: - 2. MCPDispatcher

    /// 固定返回值的假执行器；同时记录最近一次调用参数，便于断言透传。
    private final class FakeExecutor: MCPToolExecutor {
        var text: String = "fake-output"
        var structured: [String: Any] = ["ok": true, "count": 1]
        var isError: Bool = false
        var resourcesData: [[String: Any]] = []
        var readResult: [String: Any]? = nil

        var lastName: String?
        var lastArguments: [String: Any]?
        var lastClientInfo: [String: Any]?

        func callTool(name: String, arguments: [String: Any], clientInfo: [String: Any]?) -> MCPToolOutput {
            lastName = name
            lastArguments = arguments
            lastClientInfo = clientInfo
            return MCPToolOutput(isError: isError, text: text, structured: structured)
        }

        func resources() -> [[String: Any]] {
            resourcesData
        }

        func readResource(uri: String) -> [String: Any]? {
            readResult
        }
        // resourceTemplates() 使用协议扩展中的默认实现（见 testResourceTemplatesDefault）。
    }

    private func makeDispatcher(
        serverName: String = "vouchlens",
        serverVersion: String = "0.0.3"
    ) -> (MCPDispatcher, FakeExecutor) {
        let fake = FakeExecutor()
        let dispatcher = MCPDispatcher(executor: fake,
                                       serverName: serverName,
                                       serverVersion: serverVersion)
        return (dispatcher, fake)
    }

    private func rpcMessage(
        id: Any = 1,
        method: String,
        params: [String: Any]? = nil
    ) -> [String: Any] {
        var message: [String: Any] = ["jsonrpc": "2.0", "id": id, "method": method]
        if let params { message["params"] = params }
        return message
    }

    private func notificationMessage(method: String, params: [String: Any]? = nil) -> [String: Any] {
        var message: [String: Any] = ["jsonrpc": "2.0", "method": method]
        if let params { message["params"] = params }
        return message
    }

    /// 现代协议 _meta。注意源码使用带命名空间的键（MCPDispatcher.metaProtocolVersion 等），
    /// 契约 §8 简写的 "protocolVersion"/"clientCapabilities" 以源码常量为准。
    private func modernMeta(
        version: String = MCPDispatcher.modernVersion,
        capabilities: Any? = [String: Any](),
        clientInfo: [String: Any]? = nil
    ) -> [String: Any] {
        var meta: [String: Any] = [MCPDispatcher.metaProtocolVersion: version]
        if let capabilities {
            meta[MCPDispatcher.metaClientCapabilities] = capabilities
        }
        if let clientInfo {
            meta[MCPDispatcher.metaClientInfo] = clientInfo
        }
        return meta
    }

    private func resultDict(_ response: [String: Any]?) -> [String: Any]? {
        response?["result"] as? [String: Any]
    }

    private func errorCode(_ response: [String: Any]?) -> Int? {
        (response?["error"] as? [String: Any])?["code"] as? Int
    }

    func testServerDiscoverCompleteFields() {
        let (dispatcher, _) = makeDispatcher()
        let response = dispatcher.handle(
            rpcMessage(method: "server/discover", params: ["_meta": modernMeta()]),
            requireModern: true
        )
        let result = resultDict(response)

        XCTAssertEqual(result?["resultType"] as? String, "complete")
        XCTAssertEqual(result?["ttlMs"] as? Int, 60000)
        XCTAssertEqual(result?["cacheScope"] as? String, "private")
        XCTAssertTrue(
            (result?["supportedVersions"] as? [String])?.contains(MCPDispatcher.modernVersion) ?? false
        )
        XCTAssertNotNil(result?["capabilities"])
        XCTAssertNotNil(result?["instructions"] as? String)

        let meta = result?["_meta"] as? [String: Any]
        let serverInfo = meta?[MCPDispatcher.metaServerInfo] as? [String: Any]
        XCTAssertEqual(serverInfo?["name"] as? String, "vouchlens")
    }

    func testRequireModernValidation() {
        let (dispatcher, _) = makeDispatcher()

        // 缺 _meta（或缺少协议版本字段）→ -32602
        let missingMeta = dispatcher.handle(
            rpcMessage(method: "tools/list"),
            requireModern: true
        )
        XCTAssertEqual(errorCode(missingMeta), -32602)

        // 协议版本不受支持 → -32022
        let badVersion = dispatcher.handle(
            rpcMessage(method: "tools/list",
                       params: ["_meta": modernMeta(version: "2099-01-01")]),
            requireModern: true
        )
        XCTAssertEqual(errorCode(badVersion), -32022)

        // 版本正确但缺 clientCapabilities → -32602
        let missingCaps = dispatcher.handle(
            rpcMessage(method: "tools/list",
                       params: ["_meta": modernMeta(capabilities: nil)]),
            requireModern: true
        )
        XCTAssertEqual(errorCode(missingCaps), -32602)
    }

    func testToolsListAndToolsCall() {
        let (dispatcher, fake) = makeDispatcher()

        let listResponse = dispatcher.handle(
            rpcMessage(method: "tools/list", params: ["_meta": modernMeta()]),
            requireModern: true
        )
        let tools = resultDict(listResponse)?["tools"] as? [[String: Any]]
        XCTAssertEqual(tools?.count, 9)

        // 未知工具 → -32602
        let unknownTool = dispatcher.handle(
            rpcMessage(method: "tools/call", params: ["name": "vouchlens_not_exist"])
        )
        XCTAssertEqual(errorCode(unknownTool), -32602)

        // 已知工具：文本 / 结构化内容 / isError 透传，参数与 clientInfo 到达执行器
        fake.text = "fake-output"
        fake.structured = ["ok": true, "count": 2]
        let clientInfo = ["name": "unit-test-client", "version": "1.0"]
        let callParams: [String: Any] = [
            "name": "vouchlens_status",
            "arguments": ["flag": true, "n": 3],
            "_meta": modernMeta(clientInfo: clientInfo)
        ]
        let callResponse = dispatcher.handle(
            rpcMessage(method: "tools/call", params: callParams),
            requireModern: true
        )
        let callResult = resultDict(callResponse)
        let content = callResult?["content"] as? [[String: Any]]

        XCTAssertEqual(content?.first?["type"] as? String, "text")
        XCTAssertEqual(content?.first?["text"] as? String, "fake-output")
        XCTAssertEqual(callResult?["isError"] as? Bool, false)

        let structured = callResult?["structuredContent"] as? [String: Any]
        XCTAssertEqual(structured?["ok"] as? Bool, true)
        XCTAssertEqual(structured?["count"] as? Int, 2)

        XCTAssertEqual(fake.lastName, "vouchlens_status")
        XCTAssertEqual(fake.lastArguments?["n"] as? Int, 3)
        XCTAssertEqual(fake.lastArguments?["flag"] as? Bool, true)
        XCTAssertEqual(fake.lastClientInfo?["name"] as? String, "unit-test-client")
        XCTAssertEqual(fake.lastClientInfo?["version"] as? String, "1.0")
    }

    func testUnknownMethodInitializeAndNotification() {
        let (dispatcher, _) = makeDispatcher()

        let unknownMethod = dispatcher.handle(rpcMessage(method: "no/such/method"))
        XCTAssertEqual(errorCode(unknownMethod), -32601)

        // 旧版 initialize：回退到 legacy 支持版本，且现代结果字段 resultType 不应出现
        let initialize = dispatcher.handle(
            rpcMessage(method: "initialize",
                       params: ["protocolVersion": "2025-11-25"])
        )
        let initResult = resultDict(initialize)
        XCTAssertEqual(initResult?["protocolVersion"] as? String, "2025-11-25")
        XCTAssertNil(initResult?["resultType"])
        XCTAssertNotNil(initResult?["serverInfo"])

        // 通知（无 id）不回包
        let initialized = dispatcher.handle(notificationMessage(method: "notifications/initialized"))
        XCTAssertNil(initialized)
    }

    func testResourcesReadAndDefaultTemplates() {
        let (dispatcher, fake) = makeDispatcher()

        // 未知 uri（执行器返回 nil）→ -32602
        let missing = dispatcher.handle(
            rpcMessage(method: "resources/read",
                       params: ["uri": "vouchlens://not-found"])
        )
        XCTAssertEqual(errorCode(missing), -32602)

        // 命中时返回 contents[0]
        fake.readResult = [
            "uri": "vouchlens://status",
            "mimeType": "application/json",
            "text": "{}"
        ]
        let found = dispatcher.handle(
            rpcMessage(method: "resources/read",
                       params: ["uri": "vouchlens://status"])
        )
        let contents = resultDict(found)?["contents"] as? [[String: Any]]
        XCTAssertEqual(contents?.first?["uri"] as? String, "vouchlens://status")
        XCTAssertEqual(contents?.first?["mimeType"] as? String, "application/json")

        // resourceTemplates 的协议扩展默认实现
        XCTAssertEqual(fake.resourceTemplates().count, 2)
    }

    // MARK: - 3. MCPHttpRules.validate

    func testMCPHttpRulesValidationBranches() {
        let supportedVersion = MCPDispatcher.modernVersion

        func headers(
            method: String? = "tools/call",
            name: String? = "vouchlens_status",
            version: String? = supportedVersion
        ) -> [String: String] {
            var result: [String: String] = [:]
            if let method { result[MCPHttpRules.hMethod] = method }
            if let name { result[MCPHttpRules.hName] = name }
            if let version { result[MCPHttpRules.hProtocolVersion] = version }
            return result
        }

        let callBody: [String: Any] = [
            "method": "tools/call",
            "params": ["name": "vouchlens_status"]
        ]
        let readBody: [String: Any] = [
            "method": "resources/read",
            "params": ["uri": "vouchlens://status"]
        ]

        // 缺 Mcp-Method → -32020
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: ["method": "initialize"],
                lowercaseHeaders: headers(method: nil, name: nil)
            )?.code,
            -32020
        )

        // Mcp-Method 与 body.method 不一致 → -32020
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: ["method": "tools/list"],
                lowercaseHeaders: headers(method: "initialize", name: nil)
            )?.code,
            -32020
        )

        // tools/call 缺 Mcp-Name → -32020
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: callBody,
                lowercaseHeaders: headers(method: "tools/call", name: nil)
            )?.code,
            -32020
        )

        // Mcp-Name 与 params.name 不一致 → -32020
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: callBody,
                lowercaseHeaders: headers(method: "tools/call", name: "vouchlens_judge")
            )?.code,
            -32020
        )

        // resources/read 同样校验 Mcp-Name（对应 params.uri）：缺失与不一致
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: readBody,
                lowercaseHeaders: headers(method: "resources/read", name: nil)
            )?.code,
            -32020
        )
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: readBody,
                lowercaseHeaders: headers(method: "resources/read", name: "vouchlens://other")
            )?.code,
            -32020
        )

        // 缺 MCP-Protocol-Version → -32020
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: ["method": "initialize"],
                lowercaseHeaders: headers(method: "initialize", name: nil, version: nil)
            )?.code,
            -32020
        )

        // 版本不支持 → -32022
        XCTAssertEqual(
            MCPHttpRules.validate(
                body: ["method": "initialize"],
                lowercaseHeaders: headers(method: "initialize", name: nil, version: "2099-01-01")
            )?.code,
            -32022
        )

        // 全部正确（tools/call + 匹配的 Mcp-Name + 受支持版本）→ nil
        XCTAssertNil(
            MCPHttpRules.validate(body: callBody, lowercaseHeaders: headers())
        )

        // resources/read 全部正确也应通过
        XCTAssertNil(
            MCPHttpRules.validate(
                body: readBody,
                lowercaseHeaders: headers(method: "resources/read", name: "vouchlens://status")
            )
        )

        // body 没有 method 时交给 dispatcher 报 -32600，HTTP 规则不拦截
        XCTAssertNil(
            MCPHttpRules.validate(
                body: [:] as [String: Any],
                lowercaseHeaders: [:]
            )
        )
    }

    // MARK: - 4. CheckpointBuilder

    func testCheckpointNilKeepsNumberedExpectationParsing() {
        // checkpoints 为 nil：保持老行为，从编号期望文本拆成 2 条
        let testCase = TestCase(
            title: "t",
            expectation: "1. 弹出登录窗口\n2. 输入错误密码后提示“密码错误”"
        )
        let checkpoints = CheckpointBuilder.checkpoints(for: testCase)
        XCTAssertEqual(checkpoints, ["弹出登录窗口", "输入错误密码后提示“密码错误”"])
    }

    func testCheckpointExplicitTrimAndEmptyFallback() {
        // 显式检查点：trim 空白、丢弃空字符串后覆盖期望文本
        let explicit = TestCase(
            title: "t",
            expectation: "无关的期望文本",
            checkpoints: ["  甲 ", "", "乙"]
        )
        XCTAssertEqual(CheckpointBuilder.checkpoints(for: explicit), ["甲", "乙"])

        // 空数组或全空白：回退到期望解析
        let numberedExpectation = "1. 甲\n2. 乙"
        for blank in [[String](), ["   "], ["", "\n", "  "]] {
            let testCase = TestCase(
                title: "t",
                expectation: numberedExpectation,
                checkpoints: blank
            )
            XCTAssertEqual(
                CheckpointBuilder.checkpoints(for: testCase),
                ["甲", "乙"],
                "空白检查点 \(blank) 应回退到期望解析"
            )
        }

        // 回退到非编号的普通期望：整体包一条
        let plain = TestCase(
            title: "t",
            expectation: "主界面左侧有侧边栏",
            checkpoints: ["  "]
        )
        XCTAssertEqual(
            CheckpointBuilder.checkpoints(for: plain),
            ["期望结果是否成立：主界面左侧有侧边栏"]
        )
    }

    func testCheckpointTruncatedToSix() {
        // 显式给出 8 条，超过上限 6，截断为前 6 条（按源码 prefix(maxCheckpoints) 实际行为）
        let eight = (1...8).map { "检查点\($0)" }
        let testCase = TestCase(
            title: "t",
            expectation: "无关文本",
            checkpoints: eight
        )
        let checkpoints = CheckpointBuilder.checkpoints(for: testCase)
        XCTAssertEqual(checkpoints.count, CheckpointBuilder.maxCheckpoints)
        XCTAssertEqual(checkpoints.first, "检查点1")
        XCTAssertEqual(checkpoints.last, "检查点6")
    }

    // MARK: - 5. ModelLinkStore 与 fileState

    func testModelLinkDecodeAndFileState() throws {
        let json = #"""
        {
          "schema": 1,
          "updated": "2026-12-29",
          "note": "单元测试样例",
          "models": [
            {
              "id": "model-a",
              "displayName": "模型A",
              "params": "4B",
              "quant": "Q4_K_M",
              "license": "MIT",
              "repo": "https://example.com/a",
              "capabilities": ["text", "image"],
              "totalBytes": 128,
              "files": [
                {
                  "path": "a.bin",
                  "role": "model",
                  "bytes": 128,
                  "sha256": "deadbeef",
                  "urls": ["https://example.com/a1.bin", "https://example.com/a2.bin"]
                }
              ]
            },
            {
              "id": "model-b",
              "displayName": "模型B",
              "params": "2B",
              "capabilities": ["text", "audio", "video"],
              "totalBytes": 64,
              "files": [
                {
                  "path": "b-mmproj.bin",
                  "role": "mmproj",
                  "bytes": 64,
                  "urls": ["https://example.com/b-mmproj.bin"]
                },
                {
                  "path": "b-extra.bin",
                  "bytes": 0,
                  "urls": []
                }
              ]
            }
          ]
        }
        """#

        let file = try ModelLinkFile.decode(Data(json.utf8))
        XCTAssertEqual(file.models.count, 2)

        let first = file.models[0]
        XCTAssertEqual(first.id, "model-a")
        XCTAssertEqual(first.params, "4B")
        XCTAssertEqual(first.totalBytes, 128)
        XCTAssertEqual(first.capabilities, ["text", "image"])
        XCTAssertEqual(first.files.count, 1)
        let entry = first.files[0]
        XCTAssertEqual(entry.path, "a.bin")
        XCTAssertEqual(entry.role, "model")
        XCTAssertEqual(entry.bytes, 128)
        XCTAssertEqual(entry.sha256, "deadbeef")
        XCTAssertEqual(entry.urls.count, 2)

        let second = file.models[1]
        XCTAssertEqual(second.files.count, 2)
        XCTAssertEqual(second.files[1].bytes, 0)
        XCTAssertTrue(second.files[1].urls.isEmpty)

        // 临时 modelsRoot：不触碰真实 ~/models
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        addTeardownBlock {
            try? FileManager.default.removeItem(at: root)
        }

        var settings = AppSettings()
        settings.modelsRoot = root.path
        XCTAssertNotEqual(settings.modelsRoot, "~/models")

        let targetURL = root.appendingPathComponent(entry.path)
        XCTAssertEqual(entry.absolutePath(settings: settings), targetURL.path)

        // 字节数相符：present + sizeOK
        try Data(count: 128).write(to: targetURL)
        let okState = ModelLinkStore.fileState(entry, settings: settings)
        XCTAssertTrue(okState.present)
        XCTAssertTrue(okState.sizeOK)
        XCTAssertEqual(okState.actualBytes, 128)

        // 改小后大小不符：sizeOK=false，但文件仍存在
        try Data(count: 64).write(to: targetURL)
        let resizedState = ModelLinkStore.fileState(entry, settings: settings)
        XCTAssertTrue(resizedState.present)
        XCTAssertFalse(resizedState.sizeOK)
        XCTAssertEqual(resizedState.actualBytes, 64)

        // 删除后：present=false、sizeOK=false、实际字节 0
        try FileManager.default.removeItem(at: targetURL)
        let missingState = ModelLinkStore.fileState(entry, settings: settings)
        XCTAssertFalse(missingState.present)
        XCTAssertFalse(missingState.sizeOK)
        XCTAssertEqual(missingState.actualBytes, 0)
    }

    // MARK: - 6. AppSettings 自定义解码与往返

    func testAppSettingsPartialJSONDefaultsAndRoundTrip() throws {
        let data = Data(#"{"port": 12345}"#.utf8)
        let settings = try JSONDecoder().decode(AppSettings.self, from: data)

        XCTAssertEqual(settings.port, 12345)
        XCTAssertTrue(settings.mcpEnabled)
        XCTAssertEqual(settings.modelsRoot, "~/models")
        // 其余老字段同样应回落默认值
        XCTAssertEqual(settings.contextLength, 32768)
        XCTAssertEqual(settings.defaultModelID, "qwen3-vl-4b")
        XCTAssertEqual(settings.maxImageEdge, 1400)
        XCTAssertEqual(settings.maxFrames, 8)

        let encoded = try JSONEncoder().encode(settings)
        let roundTrip = try JSONDecoder().decode(AppSettings.self, from: encoded)
        XCTAssertEqual(settings, roundTrip)
    }

    // MARK: - 7. EnvironmentInspector

    /// 确保能读到仓库自带的 Resources/model_link.json。
    /// swift test 通常以包根为工作目录；若不是，用本文件编译期路径回溯到项目根，
    /// 并通过 VOUCHLENS_MODEL_LINK 让 ModelLinkStore 优先命中（仅当前测试进程）。
    @discardableResult
    private func ensureRealModelLinkLoaded() -> Bool {
        let sourceURL = URL(fileURLWithPath: #filePath)
        let projectRoot = sourceURL
            .deletingLastPathComponent() // VTEngineTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // VouchLens
        let candidate = projectRoot
            .appendingPathComponent("Resources", isDirectory: true)
            .appendingPathComponent("model_link.json")

        if FileManager.default.fileExists(atPath: candidate.path) {
            setenv("VOUCHLENS_MODEL_LINK", candidate.path, 1)
            ModelLinkStore.reload()
        } else {
            ModelLinkStore.reload()
        }
        return ModelLinkStore.load() != nil
    }

    func testModelStatusesOrderDownloadableAndFiles() {
        let linkReady = ensureRealModelLinkLoaded()

        // 仅用内存默认设置（不调用 save/load，不读写 ~/Library）；
        // 不假设模型文件真实存在，只校验状态结构与顺序。
        let settings = AppSettings()
        let statuses = EnvironmentInspector.modelStatuses(settings: settings)

        let expectedIDs = ["qwen3-vl-4b", "lfm3-omni-2b", "qwen3.5-4b"]
        XCTAssertEqual(statuses.count, 3)
        XCTAssertEqual(statuses.map(\.id), expectedIDs)

        for status in statuses {
            XCTAssertFalse(status.files.isEmpty, "\(status.id) 应至少有一个文件条目")
            XCTAssertFalse(status.displayName.isEmpty)
        }

        if linkReady {
            // 清单内的两个模型可下载；qwen3.5-4b 仅来自内置预设、不在 model_link.json，不可下载。
            XCTAssertEqual(statuses.map(\.downloadable), [true, true, false])
        } else {
            // 契约 §8 注释：cwd/Resources 缺失时 ModelLinkStore 可能为 nil，
            // 此时三个模型都走预设分支，downloadable 恒为 false；顺序与 files 结构仍已断言。
            print("⚠️ [NewModulesTests] 未加载到 model_link.json，downloadable=true/true/false 分支跳过。")
        }

        let permissions = EnvironmentInspector.permissions()
        XCTAssertFalse(permissions.microphone.isEmpty, "microphone 权限状态不应为空")
        XCTAssertFalse(permissions.screenRecording.isEmpty, "screenRecording 权限状态不应为空")
        XCTAssertFalse(permissions.accessibility.isEmpty, "accessibility 权限状态不应为空")
    }


    // MARK: - VerdictParser：小模型漏写闭合引号的修复

    func testVerdictParserRepairsUnterminatedReasonString() {
        let raw = "{\"verdict\":\"pass\",\"reason\":\"视频里显示保存成功；confidence:0.99}"
        let parsed = VerdictParser.parse(raw)
        XCTAssertEqual(parsed?.verdict, .pass, "缺少闭合引号时应修复后解析")
        XCTAssertEqual(parsed?.confidence, nil)
        XCTAssertEqual(parsed?.reason, "视频里显示保存成功；confidence:0.99")

        // 正常 JSON 不受影响
        let normal = "{\"verdict\":\"fail\",\"reason\":\"未通过\",\"evidence\":[\"图1\"],\"confidence\":0.9}"
        let p2 = VerdictParser.parse(normal)
        XCTAssertEqual(p2?.verdict, .fail)
        XCTAssertEqual(p2?.confidence ?? 0, 0.9, accuracy: 0.0001)
    }


    // MARK: - 0.0.2：视频直喂策略与上下文上限（防 Metal OOM）

    func testModelPresetsVideoPolicy() {
        let qwen = ModelCatalog.preset(id: "qwen3-vl-4b")!
        XCTAssertEqual(qwen.nativeVideoMaxSeconds, 0, "Qwen3-VL 不直喂视频，走抽帧")
        XCTAssertEqual(qwen.contextLength, 16384)
        XCTAssertLessThanOrEqual(qwen.maxVideoFrames, 6)
        let lfm = ModelCatalog.preset(id: "lfm3-omni-2b")!
        XCTAssertEqual(lfm.nativeVideoMaxSeconds, 20, "LFM3-Omni 保留直喂（带声音）")
        XCTAssertEqual(lfm.contextLength, 32768)
        let q35 = ModelCatalog.preset(id: "qwen3.5-4b")!
        XCTAssertEqual(q35.nativeVideoMaxSeconds, 0)
        XCTAssertEqual(q35.contextLength, 16384)
        for p in ModelCatalog.presets {
            XCTAssertGreaterThan(p.contextLength, 0)
            XCTAssertGreaterThanOrEqual(p.maxVideoFrames, 1)
        }
    }
}
