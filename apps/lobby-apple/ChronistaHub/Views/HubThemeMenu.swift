import CreoUI
import SwiftUI

/// downEdge 右端のテーマ切替。`[palette] スタイル · モード` をタップすると
/// 「外観モード (システム / ライト / ダーク)」と「テーマ (6 スタイル)」のメニューが開く。
///
/// 各セクションは inline `Picker` にして、チェックマークと VoiceOver の「選択済み」を OS 標準で出す。
struct HubThemeMenu: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    var body: some View {
        let selection = store.currentThemeSelection
        CreoMenu {
            HStack(spacing: CreoUITokens.spacingXs) {
                CreoIcon(.palette, size: CreoUITokens.typographyIconXs)
                Text(verbatim: selection.label)
                    .creoText(.bodyCaption)
                    .lineLimit(1)
            }
            .foregroundStyle(theme.textSecondary)
            .padding(.horizontal, CreoUITokens.spacingXs)
            .frame(minWidth: CreoUITokens.layoutTargetTap, minHeight: CreoUITokens.layoutTargetTap)
            .contentShape(Rectangle())
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Theme")
            .accessibilityValue(selection.label)
            .accessibilityHint("Switch appearance mode and style")
        } content: {
            Picker("Appearance", selection: Binding(
                get: { store.currentThemeSelection.mode },
                set: { store.setThemeMode($0) }
            )) {
                ForEach(HubThemeMode.allCases) { mode in
                    Text(verbatim: mode.label).tag(mode)
                }
            }
            .pickerStyle(.inline)

            Picker("Theme", selection: Binding(
                get: { store.currentThemeSelection.family },
                set: { store.setThemeFamily($0) }
            )) {
                ForEach(HubThemeFamily.allCases) { family in
                    Text(verbatim: family.label).tag(family)
                }
            }
            .pickerStyle(.inline)
        }
    }
}
