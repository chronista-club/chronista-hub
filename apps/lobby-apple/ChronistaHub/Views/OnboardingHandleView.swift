import CreoUI
import SwiftUI

/// Step 2（初回ログイン直後・`me.handle == nil` 時のみ表示）:
/// 必須の `@handle` 登録と任意表示名設定を専用全画面で完了させてからロビーへ入る。
struct OnboardingHandleView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    private var normalizedDraft: String {
        HubStore.normalizeHandleDraft(store.handleDraft)
    }

    private var isValidDraft: Bool {
        HubStore.isValidCanonicalHandle(normalizedDraft)
    }

    private var previewHandle: String {
        normalizedDraft.isEmpty ? store.suggestedHandle : normalizedDraft
    }

    private var statusText: String {
        if normalizedDraft.isEmpty { return "未入力" }
        return isValidDraft ? "形式 OK" : "形式エラー"
    }

    private var statusColor: Color {
        if normalizedDraft.isEmpty { return theme.textTertiary }
        return isValidDraft ? theme.semanticSuccess : theme.semanticWarning
    }

    var body: some View {
        GeometryReader { geo in
            ScrollView {
                VStack(alignment: .leading, spacing: CreoUITokens.spacingL) {
                    VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                        Text("Step 2 / 2 · プロフィール設定")
                            .font(.system(size: CreoUITokens.typographySizeXs, weight: .semibold))
                            .foregroundStyle(theme.brandPrimary)
                            .padding(.horizontal, 11)
                            .padding(.vertical, 5)
                            .background(theme.brandPrimarySubtle)
                            .clipShape(Capsule())
                            .overlay(
                                Capsule()
                                    .stroke(theme.surfaceBorderSubtle, lineWidth: 1)
                            )

                        Text("あなたの @handle を決めましょう")
                            .font(.system(size: 22, weight: .bold))
                            .foregroundStyle(theme.textPrimary)

                        Text("Chronista Hub での住所になります。あとから設定で変更できます。")
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.textSecondary)
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        Text("@handle（必須）")
                            .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                            .foregroundStyle(theme.textPrimary)

                        HStack(spacing: 6) {
                            Text("@")
                                .font(.system(size: 16, weight: .semibold))
                                .foregroundStyle(theme.brandPrimary)
                                .accessibilityHidden(true)

                            handleTextField
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 10)
                        .background(theme.surfaceSurface)
                        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusM))
                        .overlay(
                            RoundedRectangle(cornerRadius: CreoUITokens.radiusM)
                                .stroke(theme.surfaceBorder, lineWidth: 1.5)
                        )

                        suggestionChips

                        HStack(spacing: 8) {
                            Text("hub.chronista.club/@\(previewHandle)")
                                .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                                .foregroundStyle(theme.textSecondary)
                                .lineLimit(1)
                                .truncationMode(.tail)
                            Spacer(minLength: 4)
                            Text(statusText)
                                .font(.system(size: CreoUITokens.typographySizeXs, weight: .semibold))
                                .foregroundStyle(statusColor)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 9)
                        .background(theme.surfaceBgSubtle)
                        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
                        .overlay(
                            RoundedRectangle(cornerRadius: CreoUITokens.radiusS)
                                .stroke(theme.surfaceBorderSubtle, lineWidth: 1)
                        )

                        Text("半角の英小文字・数字・ハイフン（先頭は英数字・最大 31 文字）")
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textTertiary)
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        Text("表示名（任意）")
                            .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                            .foregroundStyle(theme.textPrimary)

                        CreoTextField("例: Mako", text: $store.onboardingDisplayNameDraft, size: .m)

                        Text("People 一覧やチャットで表示される呼び名です")
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textTertiary)
                    }

                    if store.needsTermsAgreement {
                        VStack(alignment: .leading, spacing: 6) {
                            Toggle(isOn: $store.termsAcceptedDraft) {
                                Text("利用規約（不適切投稿・嫌がらせの禁止方針を含む）に同意する")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textPrimary)
                            }
                            .toggleStyle(.switch)

                            Button {
                                store.openTermsInBrowser()
                            } label: {
                                Text("利用規約を読む（hub.anycreative.tech/terms） ↗")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.brandPrimary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap, alignment: .leading)
                            }
                            .buttonStyle(.plain)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 10)
                        .background(theme.surfaceSurface)
                        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusM))
                        .overlay(
                            RoundedRectangle(cornerRadius: CreoUITokens.radiusM)
                                .stroke(theme.surfaceBorderSubtle, lineWidth: 1)
                        )
                    }

                    Spacer(minLength: CreoUITokens.spacingM)

                    VStack(spacing: 12) {
                        CreoButton(variant: .primary, size: .l) {
                            store.claimInitialHandle()
                        } label: {
                            HStack(spacing: 8) {
                                if store.isClaimingHandle {
                                    ProgressView()
                                        .tint(theme.textInverse)
                                }
                                Text("この @handle で Hub をはじめる")
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .disabled(!isValidDraft || (store.needsTermsAgreement && !store.termsAcceptedDraft) || store.isClaimingHandle || store.isLoggingOut)

                        Button {
                            store.logout()
                        } label: {
                            Text("別のアカウントでやり直す")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textTertiary)
                                .frame(minHeight: CreoUITokens.layoutTargetTap)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .disabled(store.isLoggingOut)

                        HStack(spacing: 10) {
                            Button {
                                store.openTermsInBrowser()
                            } label: {
                                Text("利用規約")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            Text("·")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textTertiary)
                                .accessibilityHidden(true)

                            Button {
                                store.openPrivacyPolicyInBrowser()
                            } label: {
                                Text("プライバシー")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            Text("·")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textTertiary)
                                .accessibilityHidden(true)

                            Button {
                                store.openSupportInBrowser()
                            } label: {
                                Text("サポート")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            Text("·")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textTertiary)
                                .accessibilityHidden(true)

                            Button {
                                store.deleteAccountError = nil
                                store.showDeleteAccount = true
                            } label: {
                                Text("アカウント削除")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.semanticErrorText)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                .frame(maxWidth: 420, alignment: .leading)
                .padding(.horizontal, CreoUITokens.spacingL)
                .padding(.vertical, CreoUITokens.spacingL)
                .frame(maxWidth: .infinity, minHeight: geo.size.height)
            }
        }
        .background(theme.surfaceBgBase)
        .sheet(isPresented: $store.showDeleteAccount) {
            DeleteAccountSheet(store: store)
        }
    }

    private var handleTextField: some View {
        let base = TextField(store.suggestedHandle, text: $store.handleDraft)
            .font(.system(size: 16, weight: .medium))
            .foregroundStyle(theme.textPrimary)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
        #if os(iOS)
        return base.keyboardType(.asciiCapable)
        #else
        return base
        #endif
    }

    private var suggestionChips: some View {
        FlowChipsView {
            Button {
                store.applySuggestedHandle()
            } label: {
                Text("@\(store.suggestedHandle) を使う")
                    .font(.system(size: CreoUITokens.typographySizeXs, weight: .semibold))
                    .foregroundStyle(theme.brandPrimary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(theme.brandPrimarySubtle)
                    .clipShape(Capsule())
                    .overlay(
                        Capsule()
                            .stroke(theme.brandPrimary.opacity(0.45), lineWidth: 1)
                    )
            }
            .buttonStyle(.plain)

            Button {
                store.rerollSuggestedHandle()
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "arrow.triangle.2.circlepath")
                        .font(.system(size: 11, weight: .semibold))
                    Text("別の候補")
                }
                .font(.system(size: CreoUITokens.typographySizeXs, weight: .medium))
                .foregroundStyle(theme.textSecondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(theme.surfaceSurface)
                .clipShape(Capsule())
                .overlay(
                    Capsule()
                        .stroke(theme.surfaceBorder, lineWidth: 1)
                )
            }
            .buttonStyle(.plain)
        }
    }
}
