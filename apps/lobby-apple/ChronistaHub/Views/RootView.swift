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
            } else if store.needsHandleOnboarding {
                OnboardingHandleView(store: store)
            } else if store.needsTermsAgreement {
                TermsAgreementView(store: store)
            } else if store.activeMachineView != nil {
                MachineDetailView(store: store)
            } else if usesWideLayout || store.activeRoom != nil {
                RoomChatView(store: store)
            } else {
                SidebarView(store: store)
            }
        } upEdge: {
            VStack(spacing: 0) {
                if store.hostState.auth.status == .loggedIn && !store.needsHandleOnboarding && !store.needsTermsAgreement {
                    appHeader
                }
                if let notice = store.notice {
                    noticeBanner(notice)
                }
            }
        } leftEdge: {
            if usesWideLayout && store.hostState.auth.status == .loggedIn && !store.needsHandleOnboarding && !store.needsTermsAgreement {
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
        .sheet(
            isPresented: Binding(
                get: { store.activeOtherProfile != nil },
                set: { if !$0 { store.activeOtherProfile = nil } }
            ),
            onDismiss: {
                store.consumePendingReportTargetAfterProfileDismiss()
            }
        ) {
            if let other = store.activeOtherProfile {
                UserProfileSheet(store: store, subject: .other(other))
                    .presentationDetents([.medium, .large])
                    .presentationDragIndicator(.visible)
                    .hubTheme(store.currentThemeSelection)
            }
        }
        .sheet(
            item: $store.reportTarget,
            onDismiss: {
                store.consumePendingPostReportBlockCandidate()
            }
        ) { target in
            ReportContentSheet(store: store, target: target)
                .hubTheme(store.currentThemeSelection)
        }
        .alert(
            "このユーザーをブロックしますか？",
            isPresented: Binding(
                get: { store.postReportBlockCandidate != nil },
                set: { if !$0 { store.postReportBlockCandidate = nil } }
            ),
            presenting: store.postReportBlockCandidate
        ) { candidate in
            Button("ブロック", role: .destructive) {
                store.blockUser(usrId: candidate.usrId, label: candidate.label)
            }
            Button("今はしない", role: .cancel) {
                store.postReportBlockCandidate = nil
            }
        } message: { candidate in
            Text("\(candidate.label) からのメッセージ・DM・招待・在席表示を非表示にします。")
        }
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
            HubBrandLockupView()
        } actions: {
            HeaderStatusPillButton(store: store)
            CreoMenu {
                Image(systemName: "ellipsis.circle")
                    .creoText(.titleCard)
                    .foregroundStyle(theme.brandPrimary)
                    .frame(minWidth: CreoUITokens.layoutTargetTap,
                           minHeight: CreoUITokens.layoutTargetTap)
                    .accessibilityLabel("Hub メニュー")
            } content: {
                CreoMenuItem("更新") { store.refresh() }
                CreoMenuItem("利用規約") { store.openTermsInBrowser() }
                CreoMenuItem("プライバシー") { store.openPrivacyPolicyInBrowser() }
                CreoMenuItem("サポート") { store.openSupportInBrowser() }
                CreoMenuItem("ログアウト", variant: .destructive) { store.logout() }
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

struct HeaderStatusPillButton: View {
    @ObservedObject var store: HubStore
    var presentsPopover: Bool = true
    @Environment(\.creoTheme) private var theme
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    private var usesWideLayout: Bool {
        #if os(visionOS)
        true
        #else
        horizontalSizeClass != .compact
        #endif
    }

    var body: some View {
        let pill = store.headerStatusPill
        let button = Button {
            store.activeOtherProfile = nil
            store.showSelfProfile.toggle()
        } label: {
            HStack(spacing: 6) {
                PresenceDotView(
                    connection: store.snapshot.connection,
                    visibility: store.snapshot.myPresence?.visibility
                )
                .accessibilityHidden(true)

                HStack(spacing: 5) {
                    Text(pill.leadText)
                        .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                        .foregroundStyle(pill.isWarning ? theme.semanticWarning : theme.textPrimary)
                        .lineLimit(1)
                        .layoutPriority(1)

                    if let sub = pill.subText {
                        Text("·")
                            .font(.system(size: CreoUITokens.typographySizeXs))
                            .foregroundStyle(theme.textTertiary)
                        Text(sub)
                            .font(.system(size: CreoUITokens.typographySizeXs))
                            .foregroundStyle(theme.textSecondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .layoutPriority(0)
                    }
                }

                if pill.hasPendingDraft {
                    Circle()
                        .fill(theme.brandPrimary)
                        .frame(width: 6, height: 6)
                }

                Image(systemName: "chevron.down")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(store.showSelfProfile ? theme.brandPrimary : theme.textSecondary)
                    .rotationEffect(.degrees(store.showSelfProfile ? 180 : 0))
            }
            .padding(.leading, 8)
            .padding(.trailing, 11)
            .padding(.vertical, 6)
            .background(store.showSelfProfile ? theme.surfaceBgSubtle : theme.surfaceSurface)
            .clipShape(Capsule())
            .overlay(
                Capsule()
                    .stroke(
                        store.showSelfProfile ? theme.brandPrimary : theme.surfaceBorder,
                        lineWidth: 1
                    )
            )
            .frame(
                minWidth: CreoUITokens.layoutTargetTap,
                minHeight: CreoUITokens.layoutTargetTap
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(pill.accessibilityLabel)
        .accessibilityValue(pill.accessibilityValue)
        .accessibilityHint("ステータスと公開範囲を編集します")

        if presentsPopover {
            button.popover(isPresented: $store.showSelfProfile, arrowEdge: .top) {
                UserProfileSheet(store: store, subject: .me)
                    .frame(
                        minWidth: usesWideLayout ? 360 : nil,
                        idealWidth: usesWideLayout ? 380 : nil,
                        idealHeight: usesWideLayout ? 440 : nil
                    )
                    .presentationCompactAdaptation(.sheet)
                    .presentationDetents([.medium, .large])
                    .presentationDragIndicator(.visible)
                    .hubTheme(store.currentThemeSelection)
            }
        } else {
            button
        }
    }
}
