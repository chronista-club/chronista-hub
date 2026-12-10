import CreoUI
import SwiftUI

struct LoginView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    var body: some View {
        VStack {
            Spacer()
            CreoCard(variant: .elevated, padding: .l) {
                VStack(alignment: .leading, spacing: CreoUITokens.spacingM) {
                    Text("Hub に接続")
                        .creoText(.titleSection)
                        .foregroundStyle(theme.textPrimary)

                    Text("Creo ID でサインインします。")
                        .creoText(.body)
                        .foregroundStyle(theme.textSecondary)

                    HStack(spacing: CreoUITokens.spacingS) {
                        CreoBadge("Hub", variant: .brand, size: .s)
                        Text(store.hostState.hub.unisonEndpoint)
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                            .lineLimit(1)
                    }
                    .padding(.vertical, CreoUITokens.spacingXs)

                    if let authError = store.hostState.auth.error, !authError.isEmpty {
                        Text(authError)
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.semanticErrorText)
                            .padding(CreoUITokens.spacingS)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(theme.semanticErrorSubtle)
                            .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
                    }

                    if store.hostState.auth.status == .loggingIn {
                        VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                            HStack(spacing: CreoUITokens.spacingS) {
                                ProgressView()
                                    .tint(theme.brandPrimary)
                                Text("ブラウザで Creo ID の認証完了を待っています…")
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textSecondary)
                            }
                            CreoButton("キャンセル", variant: .secondary, size: .m) {
                                store.cancelLogin()
                            }
                        }
                    } else {
                        CreoButton("Creo ID でログイン", variant: .primary, size: .l) {
                            store.startLogin()
                        }
                    }
                }
                .frame(maxWidth: 440, alignment: .leading)
            }
            .padding(CreoUITokens.spacingL)
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
