import SwiftUI

@main
struct AIUsageMeterApp: App {
    @StateObject private var model = UsageModel()
    private static let underTest = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil

    var body: some Scene {
        MenuBarExtra {
            PopoverView(model: model)
                .onAppear { if !Self.underTest && model.lastRefresh == nil && !model.isRefreshing { model.start() } }
        } label: {
            MenuLabel(model: model)
                .task { if !Self.underTest && model.lastRefresh == nil && !model.isRefreshing { model.start() } }
        }
        .menuBarExtraStyle(.window)

        Settings {
            SettingsView(model: model)
                .background(SettingsWindowReader())
        }
    }
}
