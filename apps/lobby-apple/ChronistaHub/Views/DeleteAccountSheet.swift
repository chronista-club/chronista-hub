import CreoUI
import SwiftUI

/// Hub アカウントとユーザーデータの削除確認シート（Guideline 5.1.1(v) / STORE-1）。
/// 共通の Creo ID（Auth0）本体は削除せず、他の Chronista アプリはそのまま使えることを明示する。
struct DeleteAccountSheet: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme
    @Environment(\.dismiss) private var dismiss
    @State private var confirming = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Text("@handle・表示名・プロフィール・Persona・Publication・Activity・Field・Follow・招待・参加情報・個人 Machine・単独の独立 Channel・在席情報、およびこの端末に保存されているログイン情報・既読位置・在席設定を削除します。")
                    Text("他のメンバーと共有している Channel に残る過去の発言は「退会済みユーザー」として匿名化されます。1対1窓口も相手側の表示名と紐づけが匿名化されます。同じ Creo ID で再ログインしても、以前のデータや権限には戻りません。")
                    Text("あなたが owner の Organization は、他にメンバーがいれば最古の admin（いなければ最古の member）へ owner 権限を自動継承し、他にメンバーがいなければ Organization と配下の Channel・データも一緒に削除します。")
                        .foregroundStyle(theme.textSecondary)
                } header: {
                    Text("削除されるもの（Chronista Hub）")
                }

                Section {
                    Text("共通の Creo ID 本体は削除されないため、Creo Memories など他の Chronista アプリは引き続きそのまま利用できます。")
                    Text("Creo ID 自体の削除をご希望の場合は、お問い合わせ窓口から申請できます。")
                        .foregroundStyle(theme.textSecondary)
                    Button("お問い合わせ窓口を開く") {
                        store.openContactInBrowser()
                    }
                } header: {
                    Text("共通の Creo ID について")
                }

                Section {
                    Text("Apple でサインインをご利用の方は、iOS の「設定 → Apple Account → サインインとセキュリティ → Apple でサインイン」から連携を解除できます。")
                } header: {
                    Text("Sign in with Apple をお使いの方")
                }

                Section {
                    Button(role: .destructive) {
                        confirming = true
                    } label: {
                        HStack {
                            Spacer()
                            if store.isDeletingAccount {
                                ProgressView()
                                    .padding(.trailing, 6)
                            }
                            Text("アカウントと Hub データを削除")
                            Spacer()
                        }
                    }
                    .disabled(store.isDeletingAccount || store.isLoggingOut)
                } footer: {
                    if let error = store.deleteAccountError, !error.isEmpty {
                        Text(error)
                            .foregroundStyle(theme.semanticErrorText)
                    }
                }
            }
            .navigationTitle("アカウント削除")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("キャンセル") {
                        store.showDeleteAccount = false
                        dismiss()
                    }
                    .disabled(store.isDeletingAccount)
                }
            }
            .confirmationDialog(
                "Chronista Hub のアカウントとデータを削除しますか？",
                isPresented: $confirming,
                titleVisibility: .visible
            ) {
                Button("削除する", role: .destructive) {
                    store.deleteAccount()
                }
                Button("キャンセル", role: .cancel) {}
            } message: {
                Text("この操作は取り消せません。共通の Creo ID 本体は残ります。")
            }
            .interactiveDismissDisabled(store.isDeletingAccount)
            .onAppear {
                store.deleteAccountError = nil
            }
            .onChange(of: store.hostState.auth.status) { _, status in
                if status != .loggedIn {
                    store.showDeleteAccount = false
                    dismiss()
                }
            }
        }
        .hubTheme(store.currentThemeSelection)
    }
}
