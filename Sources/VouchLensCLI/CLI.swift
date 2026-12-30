import Foundation
import VTCore
import VTInfer
import VTEngine
import VTMedia

@main
struct VouchLensCLI {
    static func main() async {
        let args = Array(CommandLine.arguments.dropFirst())
        guard let cmd = args.first else {
            printHelp()
            exit(0)
        }
        switch cmd {
        case "models":
            listModels()
        case "run":
            await runCommand(Array(args.dropFirst()))
        case "stop":
            EngineManager.shared.stop()
            print("引擎已停止")
        case "status":
            await statusCommand()
        case "-h", "--help", "help":
            printHelp()
        default:
            FileHandle.standardError.write("未知命令：\(cmd)\n".data(using: .utf8)!)
            printHelp()
            exit(2)
        }
    }

    static func printHelp() {
        print("""
        vouchlens — 本机多模态软件测试判定 CLI

        用法：
          vouchlens models                                 列出模型预设与可用状态
          vouchlens status                                 查看 11435 引擎状态
          vouchlens stop                                   停止 VouchLens 引擎进程
          vouchlens run --model <id> --expect "<期望>" [--title "<标题>"] [--instruction "<步骤>"]
                       [--image <路径>]... [--audio <路径>]... [--video <路径>]... [--json] [--quiet]

        示例：
          vouchlens run --model qwen3-vl-4b --title "登录弹窗" --expect "界面上有登录按钮" --image shot.png
        """)
    }

    static func listModels() {
        let s = AppSettings.load()
        let fm = FileManager.default
        for p in ModelCatalog.presets {
            let ok = p.isAvailable(settings: s)
            let modelPath = p.modelPath(settings: s)
            let size = (try? fm.attributesOfItem(atPath: modelPath)[.size] as? Int64).flatMap { $0 } ?? 0
            let sizeStr = size > 0 ? String(format: "%.2fGB", Double(size) / 1e9) : "-"
            print("\(ok ? "✅" : "❌") \(p.id.padding(toLength: 14, withPad: " ", startingAt: 0)) \(p.params.padding(toLength: 5, withPad: " ", startingAt: 0)) \(sizeStr)  \(p.displayName)")
            print("   \(p.notes)")
            if !ok {
                print("   缺文件：\(modelPath) 或 \(p.mmprojPath(settings: s))")
            }
        }
    }

    static func statusCommand() async {
        let s = AppSettings.load()
        let alias = await EngineManager.shared.readyAlias(settings: s)
        print("端口 \(s.port)：\(alias.map { "就绪（\($0)）" } ?? "未启动 / 未加载")")
    }

    static func runCommand(_ args: [String]) async {
        var modelID = AppSettings.load().defaultModelID
        var title = "CLI 测试"
        var instruction = ""
        var expect = ""
        var images: [String] = []
        var audios: [String] = []
        var videos: [String] = []
        var jsonOut = false
        var quiet = false

        var i = 0
        while i < args.count {
            let a = args[i]
            func next() -> String {
                i += 1
                return i < args.count ? args[i] : ""
            }
            switch a {
            case "--model": modelID = next()
            case "--title": title = next()
            case "--instruction": instruction = next()
            case "--expect": expect = next()
            case "--image": images.append(next())
            case "--audio": audios.append(next())
            case "--video": videos.append(next())
            case "--json": jsonOut = true
            case "--quiet": quiet = true
            default: break
            }
            i += 1
        }
        if expect.isEmpty {
            FileHandle.standardError.write("缺少 --expect\n".data(using: .utf8)!)
            exit(2)
        }

        var atts: [Attachment] = []
        for p in images { atts.append(Attachment(path: p, kind: .image)) }
        for p in audios { atts.append(Attachment(path: p, kind: .audio)) }
        for p in videos { atts.append(Attachment(path: p, kind: .video)) }

        let tc = TestCase(title: title, instruction: instruction, expectation: expect, attachments: atts)
        let runner = TestRunner()
        do {
            let run = try await runner.run(testCase: tc, modelID: modelID) { msg in
                if !quiet && !jsonOut {
                    FileHandle.standardError.write(("▸ " + msg + "\n").data(using: .utf8)!)
                }
            }
            if jsonOut {
                let enc = JSONEncoder()
                enc.outputFormatting = [.prettyPrinted, .sortedKeys]
                enc.dateEncodingStrategy = .iso8601
                let data = try enc.encode(run)
                print(String(data: data, encoding: .utf8) ?? "")
            } else {
                print("")
                print("总判定：\(run.overall.displayName)  （模型 \(run.modelName)，耗时 \(String(format: "%.1f", run.durationSec))s）")
                for (idx, cp) in run.checkpoints.enumerated() {
                    let conf = cp.confidence.map { String(format: " %.2f", $0) } ?? ""
                    print("  \(idx + 1). [\(cp.verdict.displayName)\(conf)] \(cp.name.prefix(40))")
                    print("     理由：\(cp.reason)")
                    if !cp.evidence.isEmpty { print("     证据：\(cp.evidence.joined(separator: "、"))") }
                }
                if let rp = run.reportPath { print("报告：\(rp)") }
            }
            EngineManager.shared.stop()
            exit(0)
        } catch {
            FileHandle.standardError.write("失败：\(error.localizedDescription)\n".data(using: .utf8)!)
            EngineManager.shared.stop()
            exit(1)
        }
    }
}