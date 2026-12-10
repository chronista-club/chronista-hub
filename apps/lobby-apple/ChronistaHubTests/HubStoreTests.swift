import CreoUI
import XCTest
@testable import ChronistaHub

@MainActor
final class HubStoreTests: XCTestCase {
    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("chronista-hub-ios-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    func testAllEightCreoThemesMapAndFallbackToOldSchoolDark() {
        let allIds = allowedAppleThemes()
        XCTAssertEqual(allIds.count, 8)

        for id in [
            "oldschool-dark",
            "oldschool-light",
            "mint-dark",
            "mint-light",
            "sora-dark",
            "sora-light",
            "contrast-dark",
            "contrast-light"
        ] {
            let opt = HubThemeCatalog.option(for: id)
            XCTAssertEqual(opt.id, id)
            XCTAssertEqual(opt.creoTheme.id, id)
        }

        let fallback = HubThemeCatalog.option(for: "nonexistent-theme")
        XCTAssertEqual(fallback.id, "oldschool-dark")
        XCTAssertEqual(fallback.creoTheme, CreoTheme.oldschoolDark)
    }

    func testExternalUrlValidationRejectsDangerousSchemesOverUniFFI() {
        XCTAssertNoThrow(try checkAppleExternalUrl(url: "https://hub.chronista.club/settings"))
        XCTAssertNoThrow(try checkAppleExternalUrl(url: "http://127.0.0.1:32800/callback"))
        XCTAssertThrowsError(try checkAppleExternalUrl(url: "javascript:alert(1)"))
        XCTAssertThrowsError(try checkAppleExternalUrl(url: "http://evil.example.com/phish"))
        XCTAssertThrowsError(try checkAppleExternalUrl(url: "file:///etc/passwd"))
    }

    func testHubStoreInitializesPrunesStaleGroupsAndResetsDraftsOnLogout() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let cfg = defaultAppleHubConfig(dataDir: tempDir.path)
        XCTAssertEqual(cfg.unisonEndpoint, "hub.chronista.club:12879")
        XCTAssertEqual(cfg.oidcClientId, "KF9BRED9ZVWEI7YDqbncNQ0LhX9QoUYm")
        XCTAssertEqual(cfg.callbackPort, 32800)

        let store = try HubStore(config: cfg)
        XCTAssertEqual(store.hostState.auth.status, .loggedOut)
        XCTAssertEqual(store.currentCreoTheme, CreoTheme.oldschoolDark)

        // Connection status flat-tool Japanese copy check
        XCTAssertEqual(HubStore.connectionLabel(.connected), "接続中")
        XCTAssertEqual(HubStore.connectionLabel(.connecting), "接続しています…")
        XCTAssertEqual(HubStore.connectionLabel(.reconnecting(attempt: 3)), "再接続中 (3)")
        XCTAssertEqual(HubStore.connectionLabel(.disconnected), "未接続")

        // Populate drafts & stale sharedGroups while transitioning into loggedIn
        let validOrg = AppleOrganization(
            usrId: "usr_org_valid",
            handle: "studio",
            displayName: "Studio",
            canonicalPath: "/@studio",
            accountType: "organization",
            role: "owner"
        )
        let validRoom = AppleRoom(
            roomId: "rm_valid",
            name: "general",
            orgUser: "usr_org_valid",
            createdBy: "usr_me",
            createdAt: "2026-12-10T00:00:00Z"
        )

        store.sharedGroups = ["usr_org_valid", "rm_stale_removed", "rm_valid"]
        store.messageDraft = "draft text"

        var loggedInState = store.hostState
        loggedInState.auth = AppleAuthView(status: .loggedIn, error: nil)
        loggedInState.snapshot.orgs = [validOrg]
        loggedInState.snapshot.rooms = [validRoom]
        store.applyHostState(loggedInState)

        XCTAssertEqual(store.sharedGroups, ["usr_org_valid", "rm_valid"])
        XCTAssertEqual(store.messageDraft, "draft text")

        // RoomRevoked event closes detail sheet and sets notice
        store.showRoomDetail = true
        store.applyHostEvent(.roomRevoked(roomId: "rm_valid"))
        XCTAssertFalse(store.showRoomDetail)
        XCTAssertEqual(store.notice?.text, "Room (rm_valid) へのアクセスが終了しました。")

        // Transitioning back to loggedOut clears all drafts & sharedGroups
        var loggedOutState = loggedInState
        loggedOutState.auth = AppleAuthView(status: .loggedOut, error: nil)
        store.applyHostState(loggedOutState)

        XCTAssertEqual(store.sharedGroups, [])
        XCTAssertEqual(store.messageDraft, "")

        await store.shutdown()
    }
}
