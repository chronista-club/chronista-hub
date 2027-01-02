import XCTest
@testable import ChronistaHub

final class LocalizationTests: XCTestCase {
    private func bundle(_ language: String) throws -> Bundle {
        let url = try XCTUnwrap(
            Bundle.main.url(forResource: language, withExtension: "lproj"),
            "\(language).lproj must exist inside the compiled app bundle"
        )
        return try XCTUnwrap(Bundle(url: url))
    }

    private func ja(_ key: String) throws -> String {
        try bundle("ja").localizedString(forKey: key, value: "<<missing>>", table: nil)
    }

    private func inProcess(_ key: String) -> String {
        Bundle.main.localizedString(forKey: key, value: key, table: nil)
    }

    func testDevelopmentLanguageIsEnglishAndJapaneseBundleExists() throws {
        XCTAssertEqual(Bundle.main.developmentLocalization, "en")
        XCTAssertTrue(Bundle.main.localizations.contains("en"), "\(Bundle.main.localizations)")
        XCTAssertTrue(Bundle.main.localizations.contains("ja"), "\(Bundle.main.localizations)")
        _ = try bundle("ja")
    }

    func testCoreScreensHaveJapaneseTranslations() throws {
        let expected: [String: String] = [
            // Startup recovery
            "Couldn't launch Chronista Hub": "Chronista Hub を起動できませんでした",
            "Retry": "再試行",
            "Open Support": "サポートを開く",
            // Login / Onboarding / Terms
            "Continue with Creo ID": "Creo ID で続ける",
            "Choose your @handle": "あなたの @handle を決めましょう",
            "Start with this @handle": "この @handle で Hub をはじめる",
            "Terms of Service": "利用規約への同意",
            "Agree & Continue": "同意してはじめる",
            // Delete account / Moderation
            "Delete Account & Hub Data": "アカウントと Hub データを削除",
            "Delete your Chronista Hub account and data?": "Chronista Hub のアカウントとデータを削除しますか？",
            "Report": "通報",
            "Block": "ブロック",
            "Blocked Users": "ブロック管理",
            "Unblock": "ブロック解除",
            // Chat / Room detail / Sidebar / Machine detail
            "Delete this message?": "このメッセージを削除しますか？",
            "Delete this Channel and all messages and leave?": "この Channel と全メッセージを削除して退出しますか？",
            "Leave this Channel?": "この Channel から退出しますか？",
            "Send": "送信",
            "No one is online": "オンラインのユーザーはいません",
            "No active Machines": "稼働中の Machine はありません",
            "No joined Channels": "参加中の Channel はありません",
            "Agent Addresses": "Agent 宛先・呼び出し",
            // Presence / Field visibility / Theme / Display names
            "Presence off": "在席表示オフ",
            "Private": "自分のみ",
            "Shared": "指定公開",
            "Public": "全体公開",
            "field.visibility.private": "非公開",
            "field.visibility.shared": "限定公開",
            "field.visibility.public": "公開",
            "LIVE": "LIVE",
            "Owner": "オーナー",
            "Admin": "管理者",
            "Member": "メンバー",
            "Connected": "接続中",
            "Grace period": "切断猶予中",
            "Disconnected": "未接続",
            "System": "システム",
            "Light": "ライト",
            "Dark": "ダーク",
            "Deleted user": "退会済みユーザー",
            // Error text + format specifiers
            "You don't have permission for this action.": "この操作を行う権限がありません",
            "Already a member or invited.": "すでにメンバー、または招待済みです",
            "Your account was deleted on the server, but local files could not be cleared (%@).":
                "サーバー上のアカウント削除は完了しましたが、端末内ファイルの消去に失敗しました（%@）。",
            "Couldn't connect to the server. Please check your network and try again.":
                "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。",
            "You're already signed in.": "すでにログインしています。",
        ]
        for (key, expectedJa) in expected {
            XCTAssertEqual(try ja(key), expectedJa, "key: \(key)")
        }
    }

    func testPluralStringsResolveInEnglishAndJapanese() throws {
        XCTAssertEqual(try ja("%u people"), "%u 人")
        XCTAssertEqual(try ja("%lld lanes"), "%lld lanes")
        XCTAssertEqual(try ja("%lld lanes active (details unavailable)"), "%lld lanes 稼働中（詳細リスト未通知）")
        XCTAssertEqual(try ja("Endpoints (%lld)"), "エンドポイント (%lld)")

        let url = try XCTUnwrap(
            Bundle.main.url(forResource: "Localizable", withExtension: "stringsdict", subdirectory: "en.lproj")
        )
        let dict = try XCTUnwrap(NSDictionary(contentsOf: url) as? [String: Any])
        let expectedPlurals: [(String, String, String)] = [
            ("%u people", "%u person", "%u people"),
            ("%lld lanes", "%lld lane", "%lld lanes"),
            (
                "%lld lanes active (details unavailable)",
                "%lld lane active (details unavailable)",
                "%lld lanes active (details unavailable)"
            ),
            ("Active Lanes (%lld)", "Active Lane (%lld)", "Active Lanes (%lld)"),
            ("Joined Channels (%lld)", "Joined Channel (%lld)", "Joined Channels (%lld)"),
            ("Endpoints (%lld)", "Endpoint (%lld)", "Endpoints (%lld)"),
        ]
        for (key, one, other) in expectedPlurals {
            let rule = try XCTUnwrap((dict[key] as? [String: Any])?["value"] as? [String: String], "key: \(key)")
            XCTAssertEqual(rule["one"], one, "key: \(key)")
            XCTAssertEqual(rule["other"], other, "key: \(key)")
        }
    }

    func testFieldVisibilityKeysStayDistinctFromPresenceInJapanese() throws {
        let en = try bundle("en")
        let ja = try bundle("ja")
        XCTAssertEqual(en.localizedString(forKey: "field.visibility.private", value: "<<missing>>", table: nil), "Private")
        XCTAssertEqual(en.localizedString(forKey: "field.visibility.shared", value: "<<missing>>", table: nil), "Shared")
        XCTAssertEqual(en.localizedString(forKey: "field.visibility.public", value: "<<missing>>", table: nil), "Public")
        XCTAssertNotEqual(
            ja.localizedString(forKey: "field.visibility.private", value: "<<missing>>", table: nil),
            ja.localizedString(forKey: "Private", value: "<<missing>>", table: nil)
        )
        XCTAssertNotEqual(
            ja.localizedString(forKey: "field.visibility.shared", value: "<<missing>>", table: nil),
            ja.localizedString(forKey: "Shared", value: "<<missing>>", table: nil)
        )
        XCTAssertNotEqual(
            ja.localizedString(forKey: "field.visibility.public", value: "<<missing>>", table: nil),
            ja.localizedString(forKey: "Public", value: "<<missing>>", table: nil)
        )
    }

    @MainActor
    func testRuntimeHelpersMatchBundleLocalization() {
        XCTAssertEqual(DoorMode.off.label, inProcess("Off"))
        XCTAssertEqual(DoorMode.private.label, inProcess("Private"))
        XCTAssertEqual(DoorMode.shared.label, inProcess("Shared"))
        XCTAssertEqual(DoorMode.public.label, inProcess("Public"))

        XCTAssertEqual(HubThemeMode.system.label, inProcess("System"))
        XCTAssertEqual(HubThemeMode.light.label, inProcess("Light"))
        XCTAssertEqual(HubThemeMode.dark.label, inProcess("Dark"))

        XCTAssertEqual(AppleReportReason.spam.label, inProcess("Spam / Promotion"))
        XCTAssertEqual(AppleReportReason.harassment.label, inProcess("Harassment / Threats"))

        XCTAssertEqual(
            PresenceDotView(state: .connected, visibility: .shared).accessibilityText,
            String(format: inProcess("%@, %@"), inProcess("Shared"), inProcess("Connected"))
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: conflict", context: .invite),
            inProcess("Already a member or invited.")
        )
        XCTAssertEqual(
            HubErrorText.describe(
                AppleFfiError.Storage(
                    message: "account deleted on server, but failed to clear local files: cursors.json"
                )
            ),
            String(
                format: inProcess("Your account was deleted on the server, but local files could not be cleared (%@)."),
                "cursors.json"
            )
        )
    }
}
