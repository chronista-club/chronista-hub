import CreoUI
import SwiftUI

struct RootView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    var body: some View {
        VStack(spacing: 0) {
            topBar
            Divider().overlay(theme.surfaceBorder)

            if let notice = store.notice {
                noticeBanner(notice)
                Divider().overlay(theme.surfaceBorderSubtle)
            }

            if store.hostState.auth.status == .loggedIn {
                workspaceContent
            } else {
                LoginView(store: store)
            }
        }
        .background(theme.surfaceBgBase.ignoresSafeArea())
        #if os(visionOS)
        .glassBackgroundEffect()
        #endif
    }

    private var topBar: some View {
        HStack(spacing: CreoUITokens.spacingS) {
            Text("Chronista Hub")
                .creoText(.titleCard)
                .foregroundStyle(theme.textPrimary)

            if store.hostState.auth.status == .loggedIn {
                HStack(spacing: 6) {
                    PresenceDotView(connection: store.snapshot.connection)
                    Text(HubStore.connectionLabel(store.snapshot.connection))
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(theme.surfaceBgSubtle)
                .clipShape(Capsule())
            }

            Spacer()

            Menu {
                ForEach(HubThemeCatalog.options) { opt in
                    Button {
                        store.setTheme(opt.id)
                    } label: {
                        if opt.id == store.currentThemeOption.id {
                            Label(opt.label, systemImage: "checkmark")
                        } else {
                            Text(opt.label)
                        }
                    }
                }
            } label: {
                HStack(spacing: 4) {
                    Text("テーマ")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                    Image(systemName: "paintpalette")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.brandPrimary)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(theme.surfaceSurface)
                .clipShape(Capsule())
            }

            if store.hostState.auth.status == .loggedIn {
                CreoButton("更新", variant: .ghost, size: .s) {
                    store.refresh()
                }
                CreoButton("ログアウト", variant: .ghost, size: .s) {
                    store.logout()
                }
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingS)
        .background(theme.surfaceSurface)
    }

    private func noticeBanner(_ item: HubNotice) -> some View {
        let isError = item.tone == .error
        return HStack(spacing: CreoUITokens.spacingS) {
            Text(item.text)
                .creoText(.bodyHelper)
                .foregroundStyle(isError ? theme.semanticErrorText : theme.semanticInfoText)
            Spacer()
            CreoButton("閉じる", variant: .ghost, size: .s) {
                store.notice = nil
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingXs)
        .background(isError ? theme.semanticErrorSubtle : theme.semanticInfoSubtle)
    }

    @ViewBuilder
    private var workspaceContent: some View {
        #if os(visionOS)
        HStack(spacing: 0) {
            SidebarView(store: store)
                .frame(width: 380)
            Divider().overlay(theme.surfaceBorder)
            RoomChatView(store: store)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        #else
        if horizontalSizeClass == .compact {
            // Natural list-to-chat push experience on iPhone
            if store.activeRoom != nil {
                RoomChatView(store: store)
            } else {
                SidebarView(store: store)
            }
        } else {
            // Spacious 2-column split on iPad
            HStack(spacing: 0) {
                SidebarView(store: store)
                    .frame(width: 350)
                Divider().overlay(theme.surfaceBorder)
                RoomChatView(store: store)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        #endif
    }
}
