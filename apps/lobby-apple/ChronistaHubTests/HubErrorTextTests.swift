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
            HubErrorText.describe("not connected to the hub", context: .invite),
            "not connected to the hub"
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: database unavailable", context: .invite),
            "hub: database unavailable"
        )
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
