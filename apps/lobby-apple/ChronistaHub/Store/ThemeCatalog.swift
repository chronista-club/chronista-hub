import CreoUI
import SwiftUI

/// Creo UI のスタイル (family)。並びと表示名は `creo-ui@0.38.0` の `theme-store.ts` 準拠で、Hub 既定の `oldschool` を先頭に置く。
public enum HubThemeFamily: String, CaseIterable, Identifiable, Sendable {
    case oldschool
    case mint
    case sora
    case contrast
    case tale
    case ichimi

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .oldschool: return "Old School"
        case .mint: return "Creo"
        case .sora: return "Sora"
        case .contrast: return "Contrast"
        case .tale: return "Tale"
        case .ichimi: return "Ichimi"
        }
    }

    public var creoFamily: CreoThemeFamily {
        switch self {
        case .oldschool: return .oldschool
        case .mint: return .mint
        case .sora: return .sora
        case .contrast: return .contrast
        case .tale: return .tale
        case .ichimi: return .ichimi
        }
    }
}

/// 外観モード。`system` は OS の外観 (ライト / ダーク) に追従する。
public enum HubThemeMode: String, CaseIterable, Identifiable, Sendable {
    case system
    case light
    case dark

    public var id: String { rawValue }

    /// メニューの文言
    public var label: String {
        switch self {
        case .system: return "システム"
        case .light: return "ライト"
        case .dark: return "ダーク"
        }
    }

    /// downEdge のトリガーに出す短い表記 (`Old School · System`)
    public var name: String {
        switch self {
        case .system: return "System"
        case .light: return "Light"
        case .dark: return "Dark"
        }
    }

    /// `system` は `nil` (OS に任せる)、それ以外は固定。
    public var preferredColorScheme: ColorScheme? {
        switch self {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }
}

/// 保存値 `{family}-{mode}` の 2 軸。
public struct HubThemeSelection: Identifiable, Equatable, Sendable {
    public let family: HubThemeFamily
    public let mode: HubThemeMode

    public init(family: HubThemeFamily, mode: HubThemeMode) {
        self.family = family
        self.mode = mode
    }

    /// 永続化 / UniFFI に渡す文字列 (`oldschool-dark` / `tale-system` ...)
    public var id: String { "\(family.rawValue)-\(mode.rawValue)" }

    /// downEdge のトリガー表記
    public var label: String { "\(family.label) · \(mode.name)" }

    public var preferredColorScheme: ColorScheme? { mode.preferredColorScheme }

    /// `light` / `dark` の固定テーマ。`system` では使わない (`resolvedCreoTheme(colorScheme:)` を使う) が、
    /// 念のため Hub 既定に合わせて dark を返す。
    public var fixedCreoTheme: CreoTheme {
        mode == .light ? family.creoFamily.light : family.creoFamily.dark
    }

    public func resolvedCreoTheme(colorScheme: ColorScheme) -> CreoTheme {
        switch mode {
        case .system: return colorScheme == .light ? family.creoFamily.light : family.creoFamily.dark
        case .light, .dark: return fixedCreoTheme
        }
    }

    public func with(family: HubThemeFamily) -> HubThemeSelection {
        HubThemeSelection(family: family, mode: mode)
    }

    public func with(mode: HubThemeMode) -> HubThemeSelection {
        HubThemeSelection(family: family, mode: mode)
    }
}

public enum HubThemeCatalog {
    public static let defaultThemeId = "oldschool-dark"
    public static let defaultSelection = HubThemeSelection(family: .oldschool, mode: .dark)

    /// 未知の値は Rust 側 (`normalize_apple_theme`) の許可リストで既定へ倒してから分解する。
    public static func selection(for rawId: String) -> HubThemeSelection {
        let normalized = normalizeAppleTheme(theme: rawId)
        guard let cut = normalized.lastIndex(of: "-"),
              let family = HubThemeFamily(rawValue: String(normalized[..<cut])),
              let mode = HubThemeMode(rawValue: String(normalized[normalized.index(after: cut)...]))
        else {
            return defaultSelection
        }
        return HubThemeSelection(family: family, mode: mode)
    }

    public static func resolvedCreoTheme(for rawId: String, colorScheme: ColorScheme) -> CreoTheme {
        selection(for: rawId).resolvedCreoTheme(colorScheme: colorScheme)
    }
}

/// Hub のテーマ適用を 1 か所にまとめる (App ルートと `.sheet` の両方で使う)。
///
/// - `system`: `preferredColorScheme(nil)` で OS に任せ、`colorScheme` から family の light / dark を選ぶ
///   (CreoUI の `.creoTheme(_ family:)` と同じ解決) — OS の外観切替にリアルタイム追従する。
/// - `light` / `dark`: 固定テーマ + 固定の color scheme。
///
/// mode で `if` / `switch` 分岐すると子ビューの identity が変わって `@State` (下書き・スクロール位置) が
/// 消えるため、分岐せず environment の値だけを差し替える。
struct HubThemeModifier: ViewModifier {
    @Environment(\.colorScheme) private var colorScheme
    let selection: HubThemeSelection

    func body(content: Content) -> some View {
        content
            .environment(\.creoTheme, selection.resolvedCreoTheme(colorScheme: colorScheme))
            .preferredColorScheme(selection.preferredColorScheme)
    }
}

extension View {
    func hubTheme(_ selection: HubThemeSelection) -> some View {
        modifier(HubThemeModifier(selection: selection))
    }
}
