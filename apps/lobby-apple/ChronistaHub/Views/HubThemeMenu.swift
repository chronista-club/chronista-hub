import CreoUI
import SwiftUI

/// downEdge 右端のテーマ切替。`[palette] スタイル · モード` をタップすると
/// 「外観モード (システム / ライト / ダーク)」と「テーマ (6 スタイル)」のメニューが開く。
struct HubThemeMenu: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    var body: some View {
        let selection = store.currentThemeSelection
        CreoMenu {
            HStack(spacing: CreoUITokens.spacingXs) {
                CreoIcon(.palette, size: CreoUITokens.typographyIconXs)
                Text(selection.label)
                    .creoText(.bodyCaption)
                    .lineLimit(1)
            }
            .foregroundStyle(theme.textSecondary)
            .padding(.horizontal, CreoUITokens.spacingXs)
            .frame(minWidth: CreoUITokens.layoutTargetTap, minHeight: CreoUITokens.layoutTargetTap)
            .contentShape(Rectangle())
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("テーマ")
            .accessibilityValue(selection.label)
            .accessibilityHint("外観モードとスタイルを切り替えます")
        } content: {
            Section("外観モード") {
                ForEach(HubThemeMode.allCases) { mode in
                    Button {
                        store.setThemeMode(mode)
                    } label: {
                        if mode == selection.mode {
                            Label(mode.label, systemImage: "checkmark")
                        } else {
                            Text(mode.label)
                        }
                    }
                }
            }
            Section("テーマ") {
                ForEach(HubThemeFamily.allCases) { family in
                    Button {
                        store.setThemeFamily(family)
                    } label: {
                        if family == selection.family {
                            Label(family.label, systemImage: "checkmark")
                        } else {
                            Text(family.label)
                        }
                    }
                }
            }
        }
    }
}
