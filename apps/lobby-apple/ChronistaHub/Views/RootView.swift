import CreoUI
import SwiftUI

struct RootView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        CUEdgeShell {
            if store.hostState.auth.status != .loggedIn {
                LoginView(store: store)
            } else if usesWideLayout || store.activeRoom != nil {
                RoomChatView(store: store)
            } else {
                SidebarView(store: store)
            }
        } upEdge: {
            VStack(spacing: 0) {
                appHeader
                if let notice = store.notice {
                    noticeBanner(notice)
                }
            }
        } leftEdge: {
            if usesWideLayout && store.hostState.auth.status == .loggedIn {
                HStack(spacing: 0) {
                    SidebarView(store: store)
                        .frame(width: 350)
                    Divider().overlay(theme.surfaceBorder)
                }
            }
        }
        #if os(visionOS)
        .glassBackgroundEffect()
        #endif
    }

    private var usesWideLayout: Bool {
        #if os(visionOS)
        true
        #else
        horizontalSizeClass != .compact
        #endif
    }

    private var appHeader: some View {
        CreoHeader {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                Text("Chronista Hub")
                    .creoText(.titleCard)
                    .foregroundStyle(theme.textPrimary)
                if store.hostState.auth.status == .loggedIn {
                    HStack(spacing: CreoUITokens.spacingXs) {
                        PresenceDotView(
                            connection: store.snapshot.connection,
                            visibility: store.snapshot.myPresence?.visibility
                        )
                        Text(HubStore.connectionLabel(store.snapshot.connection))
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                    }
                }
            }
        } actions: {
            CreoMenu {
                Image(systemName: "ellipsis.circle")
                    .creoText(.titleCard)
                    .foregroundStyle(theme.brandPrimary)
                    .frame(minWidth: CreoUITokens.layoutTargetTap,
                           minHeight: CreoUITokens.layoutTargetTap)
                    .accessibilityLabel("Hub メニュー")
            } content: {
                Menu("テーマ") {
                    ForEach(HubThemeCatalog.options) { option in
                        Button {
                            store.setTheme(option.id)
                        } label: {
                            if option.id == store.currentThemeOption.id {
                                Label(option.label, systemImage: "checkmark")
                            } else {
                                Text(option.label)
                            }
                        }
                    }
                }
                if store.hostState.auth.status == .loggedIn {
                    CreoMenuItem("更新") { store.refresh() }
                    CreoMenuItem("ログアウト", variant: .destructive) { store.logout() }
                }
            }
        }
    }

    private func noticeBanner(_ item: HubNotice) -> some View {
        let isError = item.tone == .error
        return HStack(spacing: CreoUITokens.spacingS) {
            Text(item.text)
                .creoText(.bodyHelper)
                .foregroundStyle(isError ? theme.semanticErrorText : theme.semanticInfoText)
            Spacer()
            CreoButton("閉じる", variant: .ghost, size: .m) {
                store.notice = nil
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingXs)
        .background(isError ? theme.semanticErrorSubtle : theme.semanticInfoSubtle)
    }
}
