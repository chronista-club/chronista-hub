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
                    Section("通報対象") {
                        switch target {
                        case .message(_, let msgId, let senderLabel, let excerpt, _):
                            Text("メッセージ: \(senderLabel)")
                                .creoText(.bodyHelper)
                            if let excerpt, !excerpt.isEmpty {
                                Text(excerpt)
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textSecondary)
                                    .lineLimit(3)
                            }
                            Text("ID: \(msgId)")
                                .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                                .foregroundStyle(theme.textTertiary)
                        case .user(_, let label):
                            Text("ユーザー: \(label)")
                                .creoText(.bodyHelper)
                        }
                    }

                    Section("理由") {
                        Picker("通報の理由", selection: $store.reportReason) {
                            ForEach(AppleReportReason.allCases, id: \.self) { reason in
                                Text(reason.label).tag(reason)
                            }
                        }
                    }

                    Section {
                        TextField("補足があれば入力してください", text: $store.reportDetailDraft, axis: .vertical)
                            .lineLimit(3...6)
                    } header: {
                        Text("詳細（任意）")
                    } footer: {
                        if store.reportDetailDraft.count > 900 {
                            Text("\(store.reportDetailDraft.count) / 1000 文字")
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
                                Text("通報を送信")
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .disabled(store.isSubmittingReport)
                    }
                }
            }
            .navigationTitle("通報")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("キャンセル") {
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
}
