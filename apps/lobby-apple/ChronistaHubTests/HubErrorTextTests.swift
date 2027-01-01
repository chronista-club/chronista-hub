import XCTest
@testable import ChronistaHub

final class HubErrorTextTests: XCTestCase {
    // MARK: - 招待（Org / Room に @handle を招く）

    func testInviteConflictSaysAlreadyMemberOrInvited() {
        XCTAssertEqual(
            HubErrorText.describe("hub: conflict", context: .invite),
            "すでにメンバー、または招待済みです"
        )
    }

    func testInviteInvalidRequestPointsAtTheHandle() {
        XCTAssertEqual(
            HubErrorText.describe("hub: invalid request", context: .invite),
            "指定したユーザーが見つかりません（@handle を確認してください）"
        )
    }

    func testInviteAcceptsSnakeCaseCodesToo() {
        XCTAssertEqual(
            HubErrorText.describe("hub: bad_request", context: .invite),
            "指定したユーザーが見つかりません（@handle を確認してください）"
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: not_found", context: .invite),
            "対象のグループまたは招待が見つかりません"
        )
    }

    func testInviteForbiddenAndNotFound() {
        XCTAssertEqual(
            HubErrorText.describe("hub: forbidden", context: .invite),
            "この操作を行う権限がありません"
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: not found", context: .invite),
            "対象のグループまたは招待が見つかりません"
        )
    }

    // MARK: - メンバー管理（取消・除名・参加）

    func testMembershipForbiddenAndNotFound() {
        XCTAssertEqual(
            HubErrorText.describe("hub: forbidden", context: .membership),
            "この操作を行う権限がありません"
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: not found", context: .membership),
            "対象のグループまたは招待が見つかりません"
        )
    }

    func testMembershipConflictDoesNotClaimAlreadyInvited() {
        // 取消・除名の conflict は「招待済み」ではない（例: 最後の owner の除名）。
        XCTAssertEqual(
            HubErrorText.describe("hub: conflict", context: .membership),
            "現在の状態ではこの操作を行えません"
        )
    }

    // MARK: - 文脈外・未知のエラー

    func testGeneralConflictKeepsTheRawMessage() {
        // Org 作成の conflict（handle 重複）に「招待済み」と出さない。
        XCTAssertEqual(HubErrorText.describe("hub: conflict", context: .general), "hub: conflict")
    }

    func testGeneralForbiddenIsStillReadable() {
        XCTAssertEqual(
            HubErrorText.describe("hub: forbidden", context: .general),
            "この操作を行う権限がありません"
        )
    }

    func testUnknownMessagesPassThrough() {
        XCTAssertEqual(
            HubErrorText.describe("hub: database unavailable", context: .invite),
            "hub: database unavailable"
        )
        XCTAssertEqual(
            HubErrorText.describe("unexpected custom detail", context: .general),
            "unexpected custom detail"
        )
    }

    func testClientInternalErrorsAreLocalizedToJapanese() {
        XCTAssertEqual(
            HubErrorText.describe("not connected to the hub", context: .invite),
            "現在オフラインです。再接続してからもう一度お試しください。"
        )
        XCTAssertEqual(
            HubErrorText.describe("transport: connection reset", context: .general),
            "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。"
        )
        XCTAssertEqual(
            HubErrorText.describe("connect timed out", context: .general),
            "接続または応答がタイムアウトしました。少し待ってからもう一度お試しください。"
        )
        XCTAssertEqual(
            HubErrorText.describe("authentication error: login required", context: .general),
            "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"
        )
        XCTAssertEqual(
            HubErrorText.describe("storage error: disk full", context: .general),
            "端末内のデータ保存に失敗しました。空き容量を確認してください。"
        )
        XCTAssertEqual(
            HubErrorText.describe("invalid state: already logged in", context: .general),
            "すでにログインしています。"
        )
        XCTAssertEqual(
            HubErrorText.describe("invalid url: bad scheme", context: .general),
            "開けない URL のため操作を中止しました。"
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.InvalidState(message: "already logged in")),
            "すでにログインしています。"
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Storage(message: "keychain load failed: -25300")),
            "端末内のデータ保存に失敗しました。空き容量を確認してください。"
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Auth(message: "authorization denied: access_denied")),
            "ログインが許可されませんでした。もう一度お試しください。"
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Auth(message: "token endpoint transport: reset")),
            "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。"
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Rpc(message: "hub: conflict"), context: .invite),
            "すでにメンバー、または招待済みです"
        )
        XCTAssertEqual(
            HubErrorText.describe(
                AppleFfiError.Storage(
                    message: "account deleted on server, but failed to clear local files: cursors.json"
                )
            ),
            "サーバー上のアカウント削除は完了しましたが、端末内ファイルの消去に失敗しました（cursors.json）。"
        )

        // All AuthError::Display variants
        let authCases: [(String, String)] = [
            ("invalid OIDC config: bad issuer", "設定内容に誤りがあります。"),
            ("authorization denied: access_denied (user declined)", "ログインが許可されませんでした。もう一度お試しください。"),
            ("state mismatch in authorization callback", "ログインの有効確認に失敗しました。もう一度お試しください。"),
            ("authorization callback has no code", "認証コードを取得できませんでした。もう一度ログインしてください。"),
            ("callback does not match redirect_uri", "ログインのコールバック先が一致しませんでした。もう一度お試しください。"),
            ("token endpoint HTTP 400: invalid_grant", "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"),
            ("token endpoint transport: connection reset", "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。"),
            ("timed out waiting for the authorization callback", "接続または応答がタイムアウトしました。少し待ってからもう一度お試しください。"),
            ("login required", "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"),
            ("store: disk full", "端末内のデータ保存に失敗しました。空き容量を確認してください。"),
        ]
        for (raw, expected) in authCases {
            XCTAssertEqual(HubErrorText.describe(raw, context: .general), expected, "AuthError: \(raw)")
        }

        // All LobbyError::Display variants
        let lobbyCases: [(String, String)] = [
            ("not connected to the hub", "現在オフラインです。再接続してからもう一度お試しください。"),
            ("lobby engine is shut down", "現在の状態ではこの操作を行えません。"),
            ("hub: forbidden", "この操作を行う権限がありません"),
            ("transport: reset", "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。"),
            ("login required", "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"),
            ("store: write failed", "端末内のデータ保存に失敗しました。空き容量を確認してください。"),
            ("access to room rm_1 was revoked", "この Channel へのアクセス権がありません。"),
            ("invalid input: empty body", "入力内容を確認してください。"),
            ("presence prefs write: store: disk full", "端末内のデータ保存に失敗しました。空き容量を確認してください。"),
            ("presence prefs read: store: corrupt", "端末内のデータ保存に失敗しました。空き容量を確認してください。"),
            ("presence restore: hub: forbidden", "在席状態の同期に失敗しました。しばらくしてからもう一度お試しください。"),
        ]
        for (raw, expected) in lobbyCases {
            XCTAssertEqual(HubErrorText.describe(raw, context: .general), expected, "LobbyError: \(raw)")
        }
    }

    func testCodeMatchingIgnoresCaseAndWhitespace() {
        XCTAssertEqual(
            HubErrorText.describe("  hub: Conflict \n", context: .invite),
            "すでにメンバー、または招待済みです"
        )
    }

    // MARK: - Org 管理の権限

    func testOnlyOwnerAndAdminCanManage() {
        XCTAssertTrue(HubOrgRoles.canManage("owner"))
        XCTAssertTrue(HubOrgRoles.canManage("admin"))
        XCTAssertFalse(HubOrgRoles.canManage("member"))
        XCTAssertFalse(HubOrgRoles.canManage(nil))
        XCTAssertFalse(HubOrgRoles.canManage(""))
    }
}
