import CreoUI
import SwiftUI

public struct HubThemeOption: Identifiable, Equatable, Sendable {
    public let id: String
    public let label: String
    public let creoTheme: CreoTheme
    public let colorScheme: ColorScheme
}

public enum HubThemeCatalog {
    public static let defaultThemeId = "oldschool-dark"

    public static let options: [HubThemeOption] = [
        HubThemeOption(id: "oldschool-dark", label: "OldSchool Dark", creoTheme: .oldschoolDark, colorScheme: .dark),
        HubThemeOption(id: "oldschool-light", label: "OldSchool Light", creoTheme: .oldschoolLight, colorScheme: .light),
        HubThemeOption(id: "mint-dark", label: "Mint Dark", creoTheme: .mintDark, colorScheme: .dark),
        HubThemeOption(id: "mint-light", label: "Mint Light", creoTheme: .mintLight, colorScheme: .light),
        HubThemeOption(id: "sora-dark", label: "Sora Dark", creoTheme: .soraDark, colorScheme: .dark),
        HubThemeOption(id: "sora-light", label: "Sora Light", creoTheme: .soraLight, colorScheme: .light),
        HubThemeOption(id: "contrast-dark", label: "Contrast Dark", creoTheme: .contrastDark, colorScheme: .dark),
        HubThemeOption(id: "contrast-light", label: "Contrast Light", creoTheme: .contrastLight, colorScheme: .light)
    ]

    public static func option(for rawId: String) -> HubThemeOption {
        let normalized = normalizeAppleTheme(theme: rawId)
        return options.first(where: { $0.id == normalized }) ?? options[0]
    }

    public static func creoTheme(for rawId: String) -> CreoTheme {
        option(for: rawId).creoTheme
    }
}
