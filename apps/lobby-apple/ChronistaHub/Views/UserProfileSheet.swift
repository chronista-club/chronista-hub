import CreoUI
import SwiftUI

enum ProfileSheetSubject: Equatable, Sendable {
    case me
    case other(AppleHumanEntry)
}

/// 自分（ステータス・公開範囲・表示名編集）と別ユーザ（プロフィール・玄関ページ起動）の共通シート / Popover。
struct UserProfileSheet: View {
    @ObservedObject var store: HubStore
    let subject: ProfileSheetSubject
    @Environment(\.creoTheme) private var theme
    @Environment(\.dismiss) private var dismiss
    @State private var confirmBlockTarget: BlockCandidate?

    var body: some View {
        VStack(spacing: 0) {
            if let item = store.notice {
                noticeBanner(item)
                Divider().overlay(theme.surfaceBorderSubtle)
            }

            ScrollView {
                VStack(alignment: .leading, spacing: CreoUITokens.spacingM) {
                    profileHeader
                    switch subject {
                    case .me:
                        selfContent
                    case .other(let entry):
                        otherContent(entry)
                    }
                }
                .padding(CreoUITokens.spacingM)
            }
        }
        .background(theme.surfaceBgBase)
        .sheet(isPresented: $store.showDeleteAccount) {
            DeleteAccountSheet(store: store)
        }
        .sheet(isPresented: $store.showBlockedUsersSheet) {
            BlockedUsersSheet(store: store)
                .hubTheme(store.currentThemeSelection)
        }
        .confirmationDialog(
            "このユーザーをブロックしますか？",
            isPresented: Binding(
                get: { confirmBlockTarget != nil },
                set: { if !$0 { confirmBlockTarget = nil } }
            ),
            titleVisibility: .visible
        ) {
            if let candidate = confirmBlockTarget {
                Button("\(candidate.label) をブロック", role: .destructive) {
                    confirmBlockTarget = nil
                    store.blockUser(usrId: candidate.usrId, label: candidate.label)
                    closeSheet()
                }
            }
            Button("キャンセル", role: .cancel) {
                confirmBlockTarget = nil
            }
        } message: {
            Text("相手からのメッセージ・DM・招待・在席表示を双方向で遮断します。")
        }
    }

    private var profileHeader: some View {
        HStack(alignment: .center, spacing: CreoUITokens.spacingS) {
            switch subject {
            case .me:
                let profile = store.me
                let initials = HubStore.avatarInitials(
                    displayName: profile?.displayName,
                    handle: profile?.handle,
                    fallbackId: profile?.usrId ?? "me",
                    isUnclaimedSelf: profile != nil && profile?.handle == nil
                )
                CreoAvatar(initials: initials, size: .m, shape: .circle)

                VStack(alignment: .leading, spacing: 2) {
                    if let profile {
                        if let handle = profile.handle {
                            if let displayName = profile.displayName, !displayName.isEmpty {
                                Text(displayName)
                                    .creoText(.bodyEmphasis)
                                    .foregroundStyle(theme.textPrimary)
                                    .lineLimit(1)
                                Text("@\(handle)")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textSecondary)
                                    .lineLimit(1)
                            } else {
                                Text("@\(handle)")
                                    .creoText(.bodyEmphasis)
                                    .foregroundStyle(theme.textPrimary)
                                    .lineLimit(1)
                            }
                        } else if let displayName = profile.displayName, !displayName.isEmpty {
                            Text(displayName)
                                .creoText(.bodyEmphasis)
                                .foregroundStyle(theme.textPrimary)
                                .lineLimit(1)
                        }
                    } else {
                        Text("プロフィールを同期しています…")
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                    }
                }

                Spacer(minLength: 4)

                HStack(spacing: CreoUITokens.spacingXs) {
                    if let profile {
                        CreoButton("表示名", variant: .ghost, size: .s) {
                            store.displayNameDraft = profile.displayName ?? ""
                            store.editingDisplayName.toggle()
                        }
                        if profile.handle != nil {
                            CreoButton("設定", variant: .ghost, size: .s) {
                                store.openSettingsInBrowser()
                            }
                        }
                    }
                    CreoButton("閉じる", variant: .ghost, size: .s) {
                        closeSheet()
                    }
                }

            case .other(let entry):
                let identity = store.humanIdentity(entry)
                CreoAvatar(initials: identity.initials, size: .m, shape: .circle)

                VStack(alignment: .leading, spacing: 2) {
                    Text(identity.primary)
                        .creoText(.bodyEmphasis)
                        .foregroundStyle(theme.textPrimary)
                        .lineLimit(1)
                    if let secondary = identity.secondary {
                        Text(secondary)
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                            .lineLimit(1)
                    }
                    Text(entry.liveness == .connected ? "オンライン" : "切断猶予中")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                }

                Spacer(minLength: 4)

                HStack(spacing: CreoUITokens.spacingXs) {
                    if let handle = identity.handle {
                        CreoButton("玄関", variant: .ghost, size: .s) {
                            store.openFrontDoorInBrowser(handle: handle)
                        }
                    }
                    CreoButton("閉じる", variant: .ghost, size: .s) {
                        closeSheet()
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var selfContent: some View {
        if store.me != nil && store.editingDisplayName {
            HStack(spacing: CreoUITokens.spacingXs) {
                CreoTextField("表示名 (空欄で解除)", text: $store.displayNameDraft, size: .s)
                CreoButton("保存", variant: .primary, size: .s) {
                    store.saveDisplayName()
                }
            }
        }

        HStack(spacing: 6) {
            ForEach(DoorMode.allCases) { mode in
                let isActive = store.currentDoor == mode
                Button {
                    store.selectDoor(mode)
                } label: {
                    VStack(spacing: CreoUITokens.spacingS) {
                        PresenceDotView(state: .connected, visibility: mode.ffiVisibility)
                            .accessibilityHidden(true)
                        Text(mode.label)
                    }
                    .font(.system(size: CreoUITokens.typographySizeXs, weight: isActive ? .semibold : .regular))
                    .foregroundStyle(isActive ? theme.textPrimary : theme.textSecondary)
                    .frame(maxWidth: .infinity, minHeight: spatialControlHeight)
                    .padding(.vertical, CreoUITokens.spacingS)
                    .background(isActive ? theme.brandPrimarySubtle : theme.surfaceBgSubtle)
                    .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
                    .overlay(
                        RoundedRectangle(cornerRadius: CreoUITokens.radiusXs)
                            .stroke(isActive ? theme.brandPrimary : theme.surfaceBorderSubtle, lineWidth: 1)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(mode.label)
                .accessibilityValue(isActive ? "選択中" : "未選択")
                .accessibilityHint(mode == .off ? "在席表示をオフにします" : "接続中は緑のドットで表示されます")
            }
        }

        if store.currentDoor == .shared {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                Text("公開先")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
                FlowChipsView {
                    ForEach(store.snapshot.orgs, id: \.usrId) { org in
                        audienceChipButton(
                            label: "@\(org.handle)",
                            active: store.sharedGroups.contains(org.usrId)
                        ) {
                            store.toggleSharedGroup(org.usrId)
                        }
                    }
                    ForEach(store.snapshot.rooms, id: \.roomId) { room in
                        audienceChipButton(
                            label: "# \(room.name)",
                            active: store.sharedGroups.contains(room.roomId)
                        ) {
                            store.toggleSharedGroup(room.roomId)
                        }
                    }
                }
            }
        }

        HStack(spacing: CreoUITokens.spacingXs) {
            CreoTextField(
                "いま何してる？",
                text: Binding(
                    get: { store.statusDraft },
                    set: {
                        store.statusEdited = true
                        store.statusDraft = $0
                    }
                ),
                size: .s
            )

            CreoButton("更新", variant: .secondary, size: .s) {
                store.submitPresenceText()
            }
        }

        let exposure = store.presenceExposure
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: CreoUITokens.spacingXs) {
                PresenceDotView(
                    state: store.snapshot.myPresence == nil ? .offline : .connected,
                    visibility: store.snapshot.myPresence?.visibility
                )
                .accessibilityHidden(true)
                Text(exposure.visibilityLabel)
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textPrimary)
            }
            if let content = exposure.contentLabel {
                Text("表示中: \(content)")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
                    .padding(.leading, 26)
            }
            if let pageNote = exposure.publicPageLabel {
                Text(pageNote)
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
                    .padding(.leading, 26)
            }
            if exposure.hasPendingDraft {
                Text("未保存の変更あり（「更新」で反映）")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.brandPrimary)
                    .padding(.leading, 26)
            }
        }
        .padding(.horizontal, CreoUITokens.spacingS)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.surfaceSurface)
        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
        .overlay(
            RoundedRectangle(cornerRadius: CreoUITokens.radiusXs)
                .stroke(exposure.isPublic ? theme.brandPrimary : theme.surfaceBorderSubtle, lineWidth: 1)
        )

        VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
            HStack(spacing: CreoUITokens.spacingS) {
                CreoButton("利用規約", variant: .ghost, size: .s) {
                    store.openTermsInBrowser()
                }
                CreoButton("プライバシー", variant: .ghost, size: .s) {
                    store.openPrivacyPolicyInBrowser()
                }
                CreoButton("サポート", variant: .ghost, size: .s) {
                    store.openSupportInBrowser()
                }
            }
            HStack(spacing: CreoUITokens.spacingS) {
                CreoButton("ブロック管理", variant: .ghost, size: .s) {
                    store.showBlockedUsersSheet = true
                }
                Spacer(minLength: 0)
                CreoButton("アカウント削除", variant: .ghost, size: .s) {
                    store.deleteAccountError = nil
                    store.showDeleteAccount = true
                }
                .foregroundStyle(theme.semanticErrorText)
            }
        }
    }

    @ViewBuilder
    private func otherContent(_ entry: AppleHumanEntry) -> some View {
        let trimmedStatus = (entry.statusText ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let statusSummary = trimmedStatus.isEmpty
            ? (entry.liveness == .connected ? "在席中" : "切断猶予中")
            : trimmedStatus

        HStack(spacing: CreoUITokens.spacingS) {
            PresenceDotView(liveness: entry.liveness, visibility: entry.visibility)
            Text(statusSummary)
                .creoText(.bodyHelper)
                .foregroundStyle(theme.textPrimary)
            Spacer()
            if let app = entry.app, !app.isEmpty {
                CreoBadge(app, variant: .neutral, size: .s)
            }
        }
        .padding(.horizontal, CreoUITokens.spacingS)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.surfaceSurface)
        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
        .overlay(
            RoundedRectangle(cornerRadius: CreoUITokens.radiusXs)
                .stroke(theme.surfaceBorderSubtle, lineWidth: 1)
        )

        if let handle = store.humanIdentity(entry).handle {
            CreoButton(variant: .secondary, size: .m) {
                store.openFrontDoorInBrowser(handle: handle)
            } label: {
                Text("公開プロフィール（/@\(handle)）を開く")
                    .frame(maxWidth: .infinity)
            }
        }

        let targetLabel = store.humanIdentity(entry).primary
        HStack(spacing: CreoUITokens.spacingS) {
            CreoButton("通報", variant: .ghost, size: .s) {
                store.openReportUser(usrId: entry.id, label: targetLabel, afterDismissingProfile: true)
                dismiss()
            }
            Spacer(minLength: 0)
            CreoButton("ブロック", variant: .ghost, size: .s) {
                confirmBlockTarget = BlockCandidate(usrId: entry.id, label: targetLabel)
            }
            .foregroundStyle(theme.semanticErrorText)
        }
    }

    private func audienceChipButton(label: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(label)
                .font(.system(size: CreoUITokens.typographySizeXs, weight: active ? .semibold : .medium))
                .foregroundStyle(active ? theme.brandPrimary : theme.textSecondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(active ? theme.brandPrimarySubtle : theme.surfaceSurface)
                .overlay(
                    Capsule()
                        .stroke(active ? theme.brandPrimary : theme.surfaceBorder, lineWidth: 1)
                )
                .clipShape(Capsule())
        }
        .buttonStyle(.plain)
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

    private func closeSheet() {
        switch subject {
        case .me:
            store.showSelfProfile = false
        case .other:
            store.activeOtherProfile = nil
        }
        dismiss()
    }

    private var spatialControlHeight: CGFloat {
        #if os(visionOS)
        return 44
        #else
        return 34
        #endif
    }
}
