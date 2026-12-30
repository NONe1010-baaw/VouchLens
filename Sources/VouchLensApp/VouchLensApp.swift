import SwiftUI
import AppKit
import VTCore
import VTInfer
import VTEngine
import VTUI

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        // 不调用 NSApp.activate：MCP 桥会用 `open -g` 在后台拉起 App，不能抢焦点。
        NSApp.setActivationPolicy(.regular)
        // 启动本机控制服务（127.0.0.1:11436）与 MCP 路由，供 stdio 桥 / HTTP 入口使用
        ControlHub.shared.start()
    }

    func applicationWillTerminate(_ notification: Notification) {
        ControlHub.shared.shutdown()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

@main
struct VouchLensApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var appDelegate
    @StateObject private var state = AppState()
    @Environment(\.openWindow) private var openWindow

    var body: some Scene {
        WindowGroup("VouchLens", id: "main") {
            ContentView()
                .environmentObject(state)
                .frame(minWidth: 1060, minHeight: 680)
        }
        .defaultSize(width: 1180, height: 760)
        .windowToolbarStyle(.unified(showsTitle: true))
        .commands {
            CommandGroup(replacing: .newItem) {}
            CommandGroup(replacing: .appSettings) {
                Button("设置…") {
                    openWindow(id: "settings")
                }
                .keyboardShortcut(",", modifiers: .command)
            }
        }

        Window("VouchLens 设置", id: "settings") {
            SettingsWindow()
                .environmentObject(state)
        }
        .windowResizability(.contentSize)
        .defaultPosition(.center)
    }
}