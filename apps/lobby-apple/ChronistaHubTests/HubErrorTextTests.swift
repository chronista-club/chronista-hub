import XCTest
@testable import ChronistaHub

final class HubErrorTextTests: XCTestCase {
    private func loc(_ key: String) -> String {
        Bundle.main.localizedString(forKey: key, value: key, table: nil)
    }

    // MARK: - 招待（Org / Room に @handle を招く）

    func testInviteConflictSaysAlreadyMemberOrInvited() {
        XCTAssertEqual(
            HubErrorText.describe("hub: conflict", context: .invite),
            loc("Already a member or invited.")
        )
    }

    func testInviteInvalidRequestPointsAtTheHandle() {
        XCTAssertEqual(
            HubErrorText.describe("hub: invalid request", context: .invite),
            loc("User not found. Please check the @handle.")
        )
    }

    func testInviteAcceptsSnakeCaseCodesToo() {
        XCTAssertEqual(
            HubErrorText.describe("hub: bad_request", context: .invite),
            loc("User not found. Please check the @handle.")
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: not_found", context: .invite),
            loc("The target group or invite could not be found.")
        )
    }

    func testInviteForbiddenAndNotFound() {
        XCTAssertEqual(
            HubErrorText.describe("hub: forbidden", context: .invite),
            loc("You don't have permission for this action.")
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: not found", context: .invite),
            loc("The target group or invite could not be found.")
        )
    }

    // MARK: - メンバー管理（取消・除名・参加）

    func testMembershipForbiddenAndNotFound() {
        XCTAssertEqual(
            HubErrorText.describe("hub: forbidden", context: .membership),
            loc("You don't have permission for this action.")
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: not found", context: .membership),
            loc("The target group or invite could not be found.")
        )
    }

    func testMembershipConflictDoesNotClaimAlreadyInvited() {
        // 取消・除名の conflict は「招待済み」ではない（例: 最後の owner の除名）。
        XCTAssertEqual(
            HubErrorText.describe("hub: conflict", context: .membership),
            loc("This action isn't available in the current state.")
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
            loc("You don't have permission for this action.")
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

    func testClientInternalErrorsAreLocalized() {
        XCTAssertEqual(
            HubErrorText.describe("not connected to the hub", context: .invite),
            loc("You're offline. Please reconnect and try again.")
        )
        XCTAssertEqual(
            HubErrorText.describe("transport: connection reset", context: .general),
            loc("Couldn't connect to the server. Please check your network and try again.")
        )
        XCTAssertEqual(
            HubErrorText.describe("connect timed out", context: .general),
            loc("The connection or request timed out. Please wait a moment and try again.")
        )
        XCTAssertEqual(
            HubErrorText.describe("authentication error: login required", context: .general),
            loc("Authentication failed or your session expired. Please sign in again.")
        )
        XCTAssertEqual(
            HubErrorText.describe("storage error: disk full", context: .general),
            loc("Couldn't save local data on this device. Please check available storage.")
        )
        XCTAssertEqual(
            HubErrorText.describe("invalid state: already logged in", context: .general),
            loc("You're already signed in.")
        )
        XCTAssertEqual(
            HubErrorText.describe("invalid url: bad scheme", context: .general),
            loc("Action canceled because the URL can't be opened.")
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.InvalidState(message: "already logged in")),
            loc("You're already signed in.")
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Storage(message: "keychain load failed: -25300")),
            loc("Couldn't save local data on this device. Please check available storage.")
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Auth(message: "authorization denied: access_denied")),
            loc("Sign-in wasn't permitted. Please try again.")
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Auth(message: "token endpoint transport: reset")),
            loc("Couldn't connect to the server. Please check your network and try again.")
        )
        XCTAssertEqual(
            HubErrorText.describe(AppleFfiError.Rpc(message: "hub: conflict"), context: .invite),
            loc("Already a member or invited.")
        )
        XCTAssertEqual(
            HubErrorText.describe(
                AppleFfiError.Storage(
                    message: "account deleted on server, but failed to clear local files: cursors.json"
                )
            ),
            String(
                format: loc("Your account was deleted on the server, but local files could not be cleared (%@)."),
                "cursors.json"
            )
        )

        // All AuthError::Display variants
        let authCases: [(String, String)] = [
            ("invalid OIDC config: bad issuer", loc("Invalid configuration.")),
            ("authorization denied: access_denied (user declined)", loc("Sign-in wasn't permitted. Please try again.")),
            ("state mismatch in authorization callback", loc("Couldn't verify the sign-in state. Please try again.")),
            ("authorization callback has no code", loc("Couldn't retrieve the authorization code. Please sign in again.")),
            ("callback does not match redirect_uri", loc("The sign-in callback URL didn't match. Please try again.")),
            ("token endpoint HTTP 400: invalid_grant", loc("Authentication failed or your session expired. Please sign in again.")),
            ("token endpoint transport: connection reset", loc("Couldn't connect to the server. Please check your network and try again.")),
            ("timed out waiting for the authorization callback", loc("The connection or request timed out. Please wait a moment and try again.")),
            ("login required", loc("Authentication failed or your session expired. Please sign in again.")),
            ("store: disk full", loc("Couldn't save local data on this device. Please check available storage.")),
        ]
        for (raw, expected) in authCases {
            XCTAssertEqual(HubErrorText.describe(raw, context: .general), expected, "AuthError: \(raw)")
        }

        // All LobbyError::Display variants
        let lobbyCases: [(String, String)] = [
            ("not connected to the hub", loc("You're offline. Please reconnect and try again.")),
            ("lobby engine is shut down", loc("This action isn't available in the current state.")),
            ("hub: forbidden", loc("You don't have permission for this action.")),
            ("transport: reset", loc("Couldn't connect to the server. Please check your network and try again.")),
            ("login required", loc("Authentication failed or your session expired. Please sign in again.")),
            ("store: write failed", loc("Couldn't save local data on this device. Please check available storage.")),
            ("access to room rm_1 was revoked", loc("You don't have access to this Channel.")),
            ("invalid input: empty body", loc("Please check your input.")),
            ("presence prefs write: store: disk full", loc("Couldn't save local data on this device. Please check available storage.")),
            ("presence prefs read: store: corrupt", loc("Couldn't save local data on this device. Please check available storage.")),
            ("presence restore: hub: forbidden", loc("Couldn't sync your presence status. Please try again later.")),
        ]
        for (raw, expected) in lobbyCases {
            XCTAssertEqual(HubErrorText.describe(raw, context: .general), expected, "LobbyError: \(raw)")
        }
    }

    func testCodeMatchingIgnoresCaseAndWhitespace() {
        XCTAssertEqual(
            HubErrorText.describe("  hub: Conflict \n", context: .invite),
            loc("Already a member or invited.")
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
