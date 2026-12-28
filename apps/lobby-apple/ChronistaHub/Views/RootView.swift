import CreoUI
import SwiftUI

struct RootView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        CUEdgeShell(upEdgeSpan: .full, downEdgeSpan: .full) {
            if store.hostState.auth.status != .loggedIn {
                LoginView(store: store)
            } else if store.activeMachineView != nil {
                MachineDetailView(store: store)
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
        } downEdge: {
            if Self.showsDownEdge(
                isLoggedIn: store.hostState.auth.status == .loggedIn,
                usesWideLayout: usesWideLayout,
                hasActiveRoom: store.activeRoom != nil && store.activeMachineView == nil
            ) {
                downEdgeBar
            }
        }
        #if os(visionOS)
        .glassBackgroundEffect()
        #endif
    }

    /// iPhone (compact) でルームチャットを開いている間は、下端にメッセージ入力欄とキーボードが来るので
    /// downEdge を畳む (Apple HIG: 主要な入力の邪魔をしない)。ログイン・ロビー一覧・wide 表示では出す。
    static func showsDownEdge(isLoggedIn: Bool, usesWideLayout: Bool, hasActiveRoom: Bool) -> Bool {
        !(isLoggedIn && !usesWideLayout && hasActiveRoom)
    }

    private var downEdgeBar: some View {
        VStack(spacing: 0) {
            Divider().overlay(theme.surfaceBorderSubtle)
            HStack(spacing: CreoUITokens.spacingS) {
                Spacer(minLength: 0)
                HubThemeMenu(store: store)
            }
            .padding(.horizontal, CreoUITokens.spacingM)
        }
        .background(theme.surfaceBgSubtle, ignoresSafeAreaEdges: .bottom)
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
            // テーマ切替は downEdge へ移したので、未ログイン時はメニュー自体を出さない。
            if store.hostState.auth.status == .loggedIn {
                CreoMenu {
                    Image(systemName: "ellipsis.circle")
                        .creoText(.titleCard)
                        .foregroundStyle(theme.brandPrimary)
                        .frame(minWidth: CreoUITokens.layoutTargetTap,
                               minHeight: CreoUITokens.layoutTargetTap)
                        .accessibilityLabel("Hub メニュー")
                } content: {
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
