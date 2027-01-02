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
                        Text("Terms of Service")
                            .font(.system(size: 22, weight: .bold))
                            .foregroundStyle(theme.textPrimary)

                        Text("To keep Chronista Hub safe, please agree to the Terms of Service and our zero-tolerance policy against abusive content.")
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.textSecondary)
                    }

                    CreoCard(variant: .default, padding: .m) {
                        VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                            Text("Zero-Tolerance Policy")
                                .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                                .foregroundStyle(theme.textPrimary)
                            Text("Inappropriate posts, harassment, hate speech, illegal content, and spam are strictly prohibited. Reported content is reviewed within 24 hours and may be removed or result in account suspension.")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textSecondary)
                            Button {
                                store.openTermsInBrowser()
                            } label: {
                                Text("Read full Terms (hub.anycreative.tech/terms) ↗")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.brandPrimary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap, alignment: .leading)
                            }
                            .buttonStyle(.plain)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }

                    Toggle(isOn: $store.termsAcceptedDraft) {
                        Text("I agree to the Terms of Service (including the zero-tolerance policy)")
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
                                Text("Agree & Continue")
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .disabled(!store.termsAcceptedDraft || store.isAcceptingTerms || store.isLoggingOut)

                        HStack(spacing: 12) {
                            Button {
                                store.logout()
                            } label: {
                                Text("Sign Out")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(store.isLoggingOut)

                            Text(verbatim: "·")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textTertiary)
                                .accessibilityHidden(true)

                            Button {
                                store.deleteAccountError = nil
                                store.showDeleteAccount = true
                            } label: {
                                Text("Delete Account")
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
