import CreoUI
import SwiftUI

/// ブロック中のユーザー一覧・解除シート（STORE-2 / Guideline 1.2）。
struct BlockedUsersSheet: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if let item = store.notice {
                    noticeBanner(item)
                    Divider().overlay(theme.surfaceBorderSubtle)
                }
                List {
                    if store.snapshot.blockedUsers.isEmpty {
                        Text("ブロック中のユーザーはいません")
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.textSecondary)
                    } else {
                        ForEach(store.snapshot.blockedUsers, id: \.usrId) { blocked in
                            HStack(spacing: CreoUITokens.spacingS) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(displayLabel(blocked))
                                        .creoText(.bodyHelper)
                                        .foregroundStyle(theme.textPrimary)
                                    if let handle = blocked.handle, !handle.isEmpty {
                                        Text("@\(handle)")
                                            .creoText(.bodyCaption)
                                            .foregroundStyle(theme.textSecondary)
                                    }
                                }
                                Spacer()
                                CreoButton("ブロック解除", variant: .secondary, size: .s) {
                                    store.unblockUser(usrId: blocked.usrId)
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle("ブロック管理")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("閉じる") {
                        store.showBlockedUsersSheet = false
                        dismiss()
                    }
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
            CreoButton("閉じる", variant: .ghost, size: .s) {
                store.notice = nil
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingXs)
        .background(isError ? theme.semanticErrorSubtle : theme.semanticInfoSubtle)
    }

    private func displayLabel(_ blocked: AppleBlockedUser) -> String {
        if let name = blocked.displayName, !name.isEmpty {
            return name
        }
        if let handle = blocked.handle, !handle.isEmpty {
            return "@\(handle)"
        }
        return blocked.usrId
    }
}
