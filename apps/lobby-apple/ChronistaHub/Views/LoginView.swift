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
                        Text(verbatim: HubErrorText.describe(authError, context: .general))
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

            Text(verbatim: "Chronista Hub")
                .font(.system(size: 26, weight: .bold))
                .foregroundStyle(theme.textPrimary)
                .multilineTextAlignment(.center)

            Text("A quiet index of people, machines, and places.")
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
                    description: "Quietly sense who's around right now"
                )
                pillarRow(
                    systemImage: "cpu",
                    title: "Machines",
                    description: "Connect with your machines and AI agents"
                )
                pillarRow(
                    systemImage: "bubble.left",
                    title: "Channels",
                    description: "Talk and coordinate with your team and friends"
                )
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func pillarRow(systemImage: String, title: String, description: LocalizedStringKey) -> some View {
        HStack(spacing: 12) {
            Image(systemName: systemImage)
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(theme.brandPrimary)
                .frame(width: 34, height: 34)
                .background(theme.surfaceBgSubtle)
                .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: title)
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
                Text("Get started with Creo ID")
                    .font(.system(size: CreoUITokens.typographySizeS, weight: .semibold))
                    .foregroundStyle(theme.textPrimary)
            }

            Text("One shared account for Chronista. Sign in with Google, Apple, or Discord (new users are registered automatically).")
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
                    Text("Waiting for Creo ID sign-in in your browser…")
                        .creoText(.bodyHelper)
                        .foregroundStyle(theme.textSecondary)
                }
                CreoButton(variant: .secondary, size: .m) {
                    store.cancelLogin()
                } label: {
                    Text("Cancel")
                        .frame(maxWidth: .infinity)
                }
            }
        } else {
            VStack(spacing: 8) {
                CreoButton(variant: .primary, size: .l) {
                    store.startLogin()
                } label: {
                    Text("Continue with Creo ID")
                        .frame(maxWidth: .infinity)
                }

                Text("You'll choose your @handle after signing in")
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
                Text("Terms")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Text(verbatim: "·")
                .creoText(.bodyCaption)
                .foregroundStyle(theme.textTertiary)
                .accessibilityHidden(true)

            Button {
                store.openPrivacyPolicyInBrowser()
            } label: {
                Text("Privacy")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Text(verbatim: "·")
                .creoText(.bodyCaption)
                .foregroundStyle(theme.textTertiary)
                .accessibilityHidden(true)

            Button {
                store.openSupportInBrowser()
            } label: {
                Text("Support")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
                    .frame(minHeight: CreoUITokens.layoutTargetTap)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }
}
