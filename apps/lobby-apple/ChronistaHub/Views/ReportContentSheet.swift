import CreoUI
import SwiftUI

/// メッセージ・ユーザーの通報シート（STORE-2 / Guideline 1.2）。
struct ReportContentSheet: View {
    @ObservedObject var store: HubStore
    let target: ReportSheetTarget
    @Environment(\.creoTheme) private var theme
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if let item = store.notice {
                    noticeBanner(item)
                    Divider().overlay(theme.surfaceBorderSubtle)
                }
                Form {
                    Section("Target") {
                        switch target {
                        case .message(_, let msgId, let senderLabel, let excerpt, _):
                            Text("Message: \(senderLabel)")
                                .creoText(.bodyHelper)
                            if let excerpt, !excerpt.isEmpty {
                                Text(verbatim: excerpt)
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textSecondary)
                                    .lineLimit(3)
                            }
                            Text(verbatim: "ID: \(msgId)")
                                .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                                .foregroundStyle(theme.textTertiary)
                        case .user(_, let label):
                            Text("User: \(label)")
                                .creoText(.bodyHelper)
                        }
                    }

                    Section("Reason") {
                        Picker("Report Reason", selection: $store.reportReason) {
                            ForEach(AppleReportReason.allCases, id: \.self) { reason in
                                Text(verbatim: reason.label).tag(reason)
                            }
                        }
                    }

                    Section {
                        TextField("Add details if helpful", text: $store.reportDetailDraft, axis: .vertical)
                            .lineLimit(3...6)
                    } header: {
                        Text("Details (optional)")
                    } footer: {
                        if store.reportDetailDraft.count > 900 {
                            Text("\(store.reportDetailDraft.count) / 1000 characters")
                                .foregroundStyle(store.reportDetailDraft.count > 1000 ? theme.semanticErrorText : theme.textSecondary)
                        }
                    }

                    Section {
                        CreoButton(variant: .primary, size: .m) {
                            store.submitReport()
                        } label: {
                            HStack(spacing: 8) {
                                if store.isSubmittingReport {
                                    ProgressView()
                                        .tint(theme.textInverse)
                                }
                                Text("Submit Report")
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .disabled(store.isSubmittingReport)
                    }
                }
            }
            .navigationTitle("Report")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        store.reportTarget = nil
                        dismiss()
                    }
                    .disabled(store.isSubmittingReport)
                }
            }
        }
        .interactiveDismissDisabled(store.isSubmittingReport)
    }

    private func noticeBanner(_ item: HubNotice) -> some View {
        let isError = item.tone == .error
        return HStack(spacing: CreoUITokens.spacingS) {
            Text(verbatim: item.text)
                .creoText(.bodyHelper)
                .foregroundStyle(isError ? theme.semanticErrorText : theme.semanticInfoText)
            Spacer()
            CreoButton(String(localized: "Close"), variant: .ghost, size: .s) {
                store.notice = nil
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingXs)
        .background(isError ? theme.semanticErrorSubtle : theme.semanticInfoSubtle)
    }
}
