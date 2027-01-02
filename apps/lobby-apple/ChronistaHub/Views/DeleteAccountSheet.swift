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
                    Text("This deletes your @handle, display name, profile, Persona, Publications, Activity, Fields, Follows, invites, memberships, personal Machines, sole-member independent Channels, presence state, and locally stored sign-in credentials, read cursors, and presence preferences on this device.")
                    Text("Past messages in shared Channels are anonymized as \"Deleted user\". Direct message windows are also anonymized for the other participant. Signing back in with the same Creo ID will not restore previous data or permissions.")
                    Text("For Organizations you own, ownership automatically transfers to the oldest admin (or oldest member if no admin exists). If you are the only member, the Organization and its Channels and data are deleted together.")
                        .foregroundStyle(theme.textSecondary)
                } header: {
                    Text("What will be deleted (Chronista Hub)")
                }

                Section {
                    Text("Your shared Creo ID itself will not be deleted, so other Chronista apps such as Creo Memories will continue to work normally.")
                    Text("If you want to delete your Creo ID itself, you can request it through our contact page.")
                        .foregroundStyle(theme.textSecondary)
                    Button("Open Contact Page") {
                        store.openContactInBrowser()
                    }
                } header: {
                    Text("About your shared Creo ID")
                }

                Section {
                    Text("If you use Sign in with Apple, you can revoke access under iOS Settings → Apple Account → Sign-In & Security → Sign in with Apple.")
                } header: {
                    Text("Sign in with Apple")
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
                            Text("Delete Account & Hub Data")
                            Spacer()
                        }
                    }
                    .disabled(store.isDeletingAccount || store.isLoggingOut)
                } footer: {
                    if let error = store.deleteAccountError, !error.isEmpty {
                        Text(verbatim: error)
                            .foregroundStyle(theme.semanticErrorText)
                    }
                }
            }
            .navigationTitle("Delete Account")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        store.showDeleteAccount = false
                        dismiss()
                    }
                    .disabled(store.isDeletingAccount)
                }
            }
            .confirmationDialog(
                "Delete your Chronista Hub account and data?",
                isPresented: $confirming,
                titleVisibility: .visible
            ) {
                Button("Delete", role: .destructive) {
                    store.deleteAccount()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This action cannot be undone. Your shared Creo ID itself will remain.")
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
