import SwiftUI

/// 主窗口：左侧导航仅保留测试与记录，设置通过独立窗口打开。
public struct ContentView: View {
    @EnvironmentObject private var state: AppState

    public init() {}

    private var selection: Binding<SidebarPage?> {
        Binding(
            get: { state.selectedPage },
            set: { newValue in
                if let newValue {
                    state.selectedPage = newValue
                }
            }
        )
    }

    public var body: some View {
        NavigationSplitView {
            List(SidebarPage.allCases, selection: selection) { page in
                Label(page.title, systemImage: page.icon)
                    .tag(page)
            }
            .navigationTitle("VouchLens")
            .navigationSplitViewColumnWidth(min: 180, ideal: 190, max: 230)
        } detail: {
            switch state.selectedPage {
            case .bench:
                BenchView()
            case .history:
                HistoryView()
            }
        }
        .navigationTitle("VouchLens")
        .task {
            await state.bootstrap()
        }
    }
}
