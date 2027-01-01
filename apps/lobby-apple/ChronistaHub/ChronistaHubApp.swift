import CreoUI
import SwiftUI

@main
struct ChronistaHubApp: App {
    @StateObject private var store: HubStore
    @Environment(\.scenePhase) private var scenePhase

    init() {
        let initialStore: HubStore
        do {
            initialStore = try HubStore()
            initialStore.observeApplicationTermination()
        } catch {
            fatalError("Failed to initialize ChronistaHub store: \(error)")
        }
        _store = StateObject(wrappedValue: initialStore)
    }

    var body: some Scene {
        WindowGroup {
            RootView(store: store)
                .hubTheme(store.currentThemeSelection)
                .onChange(of: scenePhase) { _, newPhase in
                    switch newPhase {
                    case .active:
                        store.onForeground()
                    case .background:
                        store.flushInFlightRefreshForBackground()
                    case .inactive:
                        break
                    @unknown default:
                        break
                    }
                }
        }
        #if os(visionOS)
        .defaultSize(width: 1040, height: 720)
        #endif
    }
}
