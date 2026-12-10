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

    func testUnrelatedStatePushPreservesInProgressSharedDoorDraftsWhilePruningRevokedGroups() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))
        let org1 = AppleOrganization(
            usrId: "usr_org_1",
            handle: "alpha",
            displayName: "Alpha",
            canonicalPath: "/@alpha",
            accountType: "organization",
            role: "owner"
        )
        let room1 = AppleRoom(
            roomId: "rm_1",
            name: "lobby",
            orgUser: "usr_org_1",
            createdBy: "usr_me",
            createdAt: "2026-12-10T00:00:00Z"
        )
        let room2 = AppleRoom(
            roomId: "rm_2",
            name: "dev",
            orgUser: "usr_org_1",
            createdBy: "usr_me",
            createdAt: "2026-12-10T00:00:00Z"
        )
        let initialPresence = AppleDesiredPresence(
            statusText: "集中作業中",
            app: "ChronistaHub",
            visibility: .shared,
            audience: AppleAudience(users: [], worlds: [], groups: ["usr_org_1"])
        )

        var state1 = store.hostState
        state1.auth = AppleAuthView(status: .loggedIn, error: nil)
        state1.snapshot.orgs = [org1]
        state1.snapshot.rooms = [room1, room2]
        state1.snapshot.myPresence = initialPresence
        store.applyHostState(state1)

        XCTAssertEqual(store.sharedGroups, ["usr_org_1"])
        XCTAssertNil(store.doorPickerMode)

        // Simulate user editing shared audience selection & doorPickerMode while server myPresence has not changed
        store.doorPickerMode = .shared
        store.sharedGroups = ["usr_org_1", "rm_1", "rm_2"]

        // Unrelated state push (e.g. connection status or roster heartbeat) with unchanged myPresence
        var unrelatedPush = state1
        unrelatedPush.snapshot.connection = .connected
        store.applyHostState(unrelatedPush)

        XCTAssertEqual(
            store.doorPickerMode,
            .shared,
            "unrelated state push with unchanged myPresence must not clear doorPickerMode"
        )
        XCTAssertEqual(
            store.sharedGroups,
            ["usr_org_1", "rm_1", "rm_2"],
            "unrelated state push with unchanged myPresence must not overwrite local sharedGroups selection"
        )

        // Even with unchanged myPresence, leaving rm_2 must still prune rm_2 from sharedGroups
        var membershipPrunedPush = unrelatedPush
        membershipPrunedPush.snapshot.rooms = [room1]
        store.applyHostState(membershipPrunedPush)
        XCTAssertEqual(store.sharedGroups, ["usr_org_1", "rm_1"])
        XCTAssertEqual(store.doorPickerMode, .shared)

        // Once server myPresence actually changes, doorPickerMode resets and server groups sync
        var updatedPresencePush = membershipPrunedPush
        updatedPresencePush.snapshot.myPresence = AppleDesiredPresence(
            statusText: "集中作業中",
            app: "ChronistaHub",
            visibility: .shared,
            audience: AppleAudience(users: [], worlds: [], groups: ["rm_1"])
        )
        store.applyHostState(updatedPresencePush)
        XCTAssertNil(store.doorPickerMode)
        XCTAssertEqual(store.sharedGroups, ["rm_1"])

        await store.shutdown()
    }
}
