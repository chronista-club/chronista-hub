import CreoUI
import SwiftUI

/// 既存ユーザー（`@handle` 取得済み）が未同意の利用規約に同意するためのゲート画面（STORE-2 / Guideline 1.2）。
struct TermsAgreementView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    var body: some View {
        GeometryReader { geo in
            ScrollView {
                VStack(alignment: .leading, spacing: CreoUITokens.spacingL) {
                    VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                        Text("利用規約への同意")
                            .font(.system(size: 22, weight: .bold))
                            .foregroundStyle(theme.textPrimary)

                        Text("Chronista Hub を安心してご利用いただくため、利用規約および不適切投稿の禁止方針への同意が必要です。")
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.textSecondary)
                    }

                    CreoCard(variant: .default, padding: .m) {
                        VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                            Text("ゼロトレランス方針")
                                .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                                .foregroundStyle(theme.textPrimary)
                            Text("不適切な投稿、嫌がらせ、差別的表現、違法コンテンツ、スパム行為は禁止です。通報されたコンテンツは 24 時間以内に確認し、必要に応じて削除・利用停止を行います。")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textSecondary)
                            Button {
                                store.openTermsInBrowser()
                            } label: {
                                Text("利用規約全文を読む（hub.anycreative.tech/terms） ↗")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.brandPrimary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap, alignment: .leading)
                            }
                            .buttonStyle(.plain)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }

                    Toggle(isOn: $store.termsAcceptedDraft) {
                        Text("利用規約（不適切投稿の禁止方針を含む）に同意する")
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.textPrimary)
                    }
                    .toggleStyle(.switch)

                    Spacer(minLength: CreoUITokens.spacingM)

                    VStack(spacing: 12) {
                        CreoButton(variant: .primary, size: .l) {
                            store.acceptTerms()
                        } label: {
                            HStack(spacing: 8) {
                                if store.isAcceptingTerms {
                                    ProgressView()
                                        .tint(theme.textInverse)
                                }
                                Text("同意してはじめる")
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .disabled(!store.termsAcceptedDraft || store.isAcceptingTerms || store.isLoggingOut)

                        HStack(spacing: 12) {
                            Button {
                                store.logout()
                            } label: {
                                Text("ログアウト")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(store.isLoggingOut)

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
}
