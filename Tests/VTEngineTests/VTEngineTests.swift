import XCTest
import VTCore
import VTInfer
import VTEngine

final class VTEngineTests: XCTestCase {
    func testParseStrictJSON() {
        let p = VerdictParser.parse(#"{"verdict":"pass","reason":"图1中显示保存成功","evidence":["图1"],"confidence":0.92}"#)
        XCTAssertEqual(p?.verdict, .pass)
        XCTAssertEqual(p?.reason, "图1中显示保存成功")
        XCTAssertEqual(p?.evidence, ["图1"])
        XCTAssertEqual(p?.confidence ?? 0, 0.92, accuracy: 0.0001)
    }

    func testParseWithFenceAndNoise() {
        let raw = "好的，判定如下：\n```json\n{\"verdict\": \"fail\", \"reason\": \"界面报错“连接超时”\", \"evidence\": [\"帧1@00:03.0\"], \"confidence\": 0.8}\n```\n以上。"
        let p = VerdictParser.parse(raw)
        XCTAssertEqual(p?.verdict, .fail)
        XCTAssertEqual(p?.evidence, ["帧1@00:03.0"])
    }

    func testParseMissingVerdictReturnsNil() {
        XCTAssertNil(VerdictParser.parse(#"{"reason":"没有结论"}"#))
        XCTAssertNil(VerdictParser.parse("我无法判断"))
    }

    func testParseChineseVerdictAndStringConfidence() {
        let p = VerdictParser.parse(#"{"verdict":"不通过","reason":"按钮缺失","evidence":"图2","confidence":"1.7"}"#)
        XCTAssertEqual(p?.verdict, .fail)
        XCTAssertEqual(p?.confidence ?? 0, 1.0, accuracy: 0.0001)
        XCTAssertEqual(p?.evidence, ["图2"])
    }

    func testParseNestedBracesInReason() {
        let p = VerdictParser.parse(#"{"verdict":"uncertain","reason":"出现 {异常} 文本","evidence":[],"confidence":0.3}"#)
        XCTAssertEqual(p?.verdict, .uncertain)
        XCTAssertEqual(p?.reason, "出现 {异常} 文本")
    }

    func testAggregator() {
        XCTAssertEqual(VerdictAggregator.overall([.pass, .pass]), .pass)
        XCTAssertEqual(VerdictAggregator.overall([.pass, .fail]), .fail)
        XCTAssertEqual(VerdictAggregator.overall([.pass, .uncertain]), .uncertain)
        XCTAssertEqual(VerdictAggregator.overall([]), .uncertain)
    }

    func testCheckpointBuilderNumberedExpectations() {
        let tc = TestCase(title: "t", expectation: "1. 弹出登录窗口\n2. 输入错误密码后提示“密码错误”")
        let cps = CheckpointBuilder.checkpoints(for: tc)
        XCTAssertEqual(cps.count, 2)
        XCTAssertEqual(cps[0], "弹出登录窗口")
        XCTAssertEqual(cps[1], "输入错误密码后提示“密码错误”")
    }

    func testCheckpointBuilderPlainExpectation() {
        let tc = TestCase(title: "t", expectation: "主界面左侧有侧边栏")
        let cps = CheckpointBuilder.checkpoints(for: tc)
        XCTAssertEqual(cps, ["期望结果是否成立：主界面左侧有侧边栏"])
    }

    func testCheckpointBuilderCapAtMax() {
        let text = (1...10).map { "\($0). 步骤\($0)" }.joined(separator: "\n")
        let cps = CheckpointBuilder.checkpoints(for: TestCase(title: "t", expectation: text))
        XCTAssertEqual(cps.count, CheckpointBuilder.maxCheckpoints)
    }

    func testCatalogAllWithin4B() {
        for p in ModelCatalog.presets {
            let digits = p.params.replacingOccurrences(of: "B", with: "")
            let v = Double(digits) ?? 99
            XCTAssertLessThanOrEqual(v, 4.0, "\(p.id) 超过 4B 限制")
        }
    }
}