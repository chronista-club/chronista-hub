import CreoUI
import SwiftUI

@MainActor
private final class AppBootstrap: ObservableObject {
    @Published private(set) var store: HubStore?
    @Published private(set) var initError: String?

    init() {
        start()
    }

    func start() {
        do {
            let created = try HubStore()
            created.observeApplicationTermination()
            store = created
            initError = nil
        } catch {
            store = nil
            initError = HubErrorText.describe(error, context: .general)
        }
    }
}

@main
struct ChronistaHubApp: App {
    @StateObject private var bootstrap = AppBootstrap()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            if let store = bootstrap.store {
                AuthenticatedAppView(store: store)
                    .onAppear {
                        store.setSceneActive(scenePhase == .active)
                    }
            } else {
                StartupRecoveryView(
                    errorMessage: bootstrap.initError ?? "アプリの初期化に失敗しました。",
                    onRetry: { bootstrap.start() }
                )
                .hubTheme(HubThemeSelection(family: .oldschool, mode: .dark))
            }
        }
        #if os(visionOS)
        .defaultSize(width: 1040, height: 720)
        #endif
        .onChange(of: scenePhase) { _, newPhase in
            guard let store = bootstrap.store else { return }
            store.setSceneActive(newPhase == .active)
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
}

private struct AuthenticatedAppView: View {
    @ObservedObject var store: HubStore

    var body: some View {
        RootView(store: store)
            .hubTheme(store.currentThemeSelection)
    }
}

private struct StartupRecoveryView: View {
    let errorMessage: String
    let onRetry: () -> Void
    @Environment(\.creoTheme) private var theme

    var body: some View {
        VStack(spacing: CreoUITokens.spacingM) {
            Spacer()
            Text("Chronista Hub を起動できませんでした")
                .creoText(.titleCard)
                .foregroundStyle(theme.textPrimary)
                .multilineTextAlignment(.center)
            Text(errorMessage)
                .creoText(.bodyHelper)
                .foregroundStyle(theme.textSecondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, CreoUITokens.spacingL)
            CreoButton("再試行", variant: .primary, size: .m) {
                onRetry()
            }
            if let supportURL = URL(string: "https://hub.anycreative.tech/support") {
                Link("サポートを開く", destination: supportURL)
                    .font(.system(size: CreoUITokens.typographySizeS))
                    .foregroundStyle(theme.brandPrimary)
            }
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(CreoUITokens.spacingL)
        .background(theme.surfaceBgBase)
    }
}
