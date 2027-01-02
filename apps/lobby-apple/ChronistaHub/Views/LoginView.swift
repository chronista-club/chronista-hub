import CreoUI
import SwiftUI

struct LoginView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    var body: some View {
        GeometryReader { geo in
            ScrollView {
                VStack(spacing: CreoUITokens.spacingL) {
                    Spacer(minLength: CreoUITokens.spacingM)

                    heroSection

                    pillarsCard

                    creoIdInfoBox

                    if store.showsEndpointOnLogin {
                        endpointBadge
                    }

                    if let authError = store.hostState.auth.error, !authError.isEmpty {
                        Text(HubErrorText.describe(authError, context: .general))
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.semanticErrorText)
                            .padding(CreoUITokens.spacingS)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(theme.semanticErrorSubtle)
                            .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
                    }

                    Spacer(minLength: CreoUITokens.spacingM)

                    actionArea
                }
                .frame(maxWidth: 420)
                .padding(.horizontal, CreoUITokens.spacingL)
                .padding(.vertical, CreoUITokens.spacingL)
                .frame(maxWidth: .infinity, minHeight: geo.size.height)
            }
        }
        .background(theme.surfaceBgBase)
    }

    private var heroSection: some View {
        VStack(spacing: 12) {
            HubBrandIconView(size: 64)
                .accessibilityHidden(true)

            Text("Chronista Hub")
                .font(.system(size: 26, weight: .bold))
                .foregroundStyle(theme.textPrimary)
                .multilineTextAlignment(.center)

            Text("人とマシンと場の、息遣いのインデックス。")
                .creoText(.bodyHelper)
                .foregroundStyle(theme.textSecondary)
                .multilineTextAlignment(.center)
        }
    }

    private var pillarsCard: some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: 14) {
                pillarRow(
                    systemImage: "person.2",
                    title: "People",
                    description: "仲間の「いま」を静かに感じる"
                )
                pillarRow(
                    systemImage: "cpu",
                    title: "Machines",
                    description: "自分のマシンや AI エージェントとつながる"
                )
                pillarRow(
                    systemImage: "bubble.left",
                    title: "Channels",
                    description: "チームや仲間と会話・呼びかけをする"
                )
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func pillarRow(systemImage: String, title: String, description: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: systemImage)
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(theme.brandPrimary)
                .frame(width: 34, height: 34)
                .background(theme.surfaceBgSubtle)
                .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                    .foregroundStyle(theme.textPrimary)
                Text(description)
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
            }
        }
    }

    private var creoIdInfoBox: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Circle()
                    .fill(theme.brandPrimary)
                    .frame(width: 7, height: 7)
                    .accessibilityHidden(true)
                Text("Creo ID ではじめます")
                    .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                    .foregroundStyle(theme.textPrimary)
            }

            Text("Chronista の共通アカウントです。Google・Apple・Discord などのアカウントでそのまま始められます（このアプリから初めて使う方も自動で登録されます）。")
                .creoText(.bodyCaption)
                .foregroundStyle(theme.textSecondary)
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.brandPrimarySubtle.opacity(0.65))
        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusM))
        .overlay(
            RoundedRectangle(cornerRadius: CreoUITokens.radiusM)
                .stroke(theme.surfaceBorderSubtle, lineWidth: 1)
        )
    }

    private var endpointBadge: some View {
        HStack(spacing: CreoUITokens.spacingS) {
            CreoBadge("Hub", variant: .brand, size: .s)
            Text(store.hostState.hub.unisonEndpoint)
                .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                .foregroundStyle(theme.textSecondary)
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private var actionArea: some View {
        if store.hostState.auth.status == .loggingIn {
            VStack(spacing: CreoUITokens.spacingS) {
                HStack(spacing: CreoUITokens.spacingS) {
                    ProgressView()
                        .tint(theme.brandPrimary)
                    Text("ブラウザで Creo ID の認証完了を待っています…")
                        .creoText(.bodyHelper)
                        .foregroundStyle(theme.textSecondary)
                }
                CreoButton(variant: .secondary, size: .m) {
                    store.cancelLogin()
                } label: {
                    Text("キャンセル")
                        .frame(maxWidth: .infinity)
                }
            }
        } else {
            VStack(spacing: 8) {
                CreoButton(variant: .primary, size: .l) {
                    store.startLogin()
                } label: {
                    Text("Creo ID で続ける")
                        .frame(maxWidth: .infinity)
                }

                Text("ログイン後に @handle を決めて利用を始めます")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
                    .multilineTextAlignment(.center)

                legalLinksFooter
            }
        }
    }

    private var legalLinksFooter: some View {
        HStack(spacing: 12) {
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
        }
    }
}
