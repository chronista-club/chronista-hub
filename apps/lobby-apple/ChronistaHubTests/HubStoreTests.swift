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

        // Clean human-readable AppleFfiError message extraction
        XCTAssertEqual(
            HubStore.errorMessage(for: AppleFfiError.Rpc(message: "hub: handle already set")),
            "hub: handle already set"
        )
        XCTAssertEqual(
            HubStore.errorMessage(for: AppleFfiError.Auth(message: "state mismatch")),
            "state mismatch"
        )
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
        loggedInState.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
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
        loggedOutState.auth = AppleAuthView(status: .loggedOut, attemptId: 1, error: nil)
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
        state1.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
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

        // Stale activeOrgManage and roomOrgDraft reset if org membership disappears
        store.activeOrgManage = "alpha"
        store.roomOrgDraft = "alpha"
        var noOrgsPush = updatedPresencePush
        noOrgsPush.snapshot.orgs = []
        store.applyHostState(noOrgsPush)
        XCTAssertNil(store.activeOrgManage)
        XCTAssertEqual(store.roomOrgDraft, "")

        await store.shutdown()
    }

    func testStartCancelStartLoginDoesNotClobberSecondAttempt() async throws {
        @MainActor
        final class MockWebAuthSession: WebAuthSessionControlling {
            let url: URL
            private(set) var startCount = 0
            private(set) var isCanceled = false

            init(url: URL) {
                self.url = url
            }

            func start() -> Bool {
                startCount += 1
                return true
            }

            func cancel() {
                isCanceled = true
            }
        }

        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        var cfg = defaultAppleHubConfig(dataDir: tempDir.path)
        cfg.callbackPort = 0

        var createdSessions: [MockWebAuthSession] = []
        let store = try HubStore(config: cfg) { url, _, _ in
            let mock = MockWebAuthSession(url: url)
            createdSessions.append(mock)
            return mock
        }

        // Case A: Attempt 1 yields into controller.startLogin() before cancelLogin() -> startLogin()
        store.startLogin()
        await Task.yield()
        store.cancelLogin()
        store.startLogin()

        // Wait up to 3 seconds for Attempt 2 to reach .loggingIn with an active non-canceled session
        let deadline = Date().addingTimeInterval(3.0)
        while Date() < deadline {
            if store.hostState.auth.status == .loggingIn,
               let latest = createdSessions.last,
               latest.startCount == 1,
               !latest.isCanceled {
                break
            }
            try await Task.sleep(nanoseconds: 25_000_000)
        }

        // Give any stale continuations extra time to settle and confirm Attempt 2 stays active
        try await Task.sleep(nanoseconds: 80_000_000)

        XCTAssertEqual(store.hostState.auth.status, .loggingIn)
        let attempt2Id = store.hostState.auth.attemptId
        XCTAssertGreaterThanOrEqual(attempt2Id, 1)
        let activeSession = try XCTUnwrap(createdSessions.last)
        XCTAssertEqual(activeSession.startCount, 1)
        XCTAssertFalse(activeSession.isCanceled, "Attempt 1 continuation must never cancel Attempt 2 session")

        // If Attempt 2 has attemptId >= 2, inject a delayed State(LoggedOut, attemptId: 1, error: "old error")
        // (and if attemptId == 1 because Attempt 1 canceled before reaching Rust, inject attemptId: 0)
        // and verify Attempt 2's sheet is NEVER dismissed by an older attemptId!
        var delayedOldState = store.hostState
        delayedOldState.auth = AppleAuthView(
            status: .loggedOut,
            attemptId: attempt2Id - 1,
            error: "old error from prior attempt"
        )
        store.applyHostState(delayedOldState)
        XCTAssertFalse(
            activeSession.isCanceled,
            "stale State(LoggedOut) with older attemptId must never dismiss active newer webAuthSession"
        )

        // Restore live Attempt 2 .loggingIn view and verify unexpected custom-scheme handleOpenURL
        // during default loopback login is ignored cleanly without canceling activeSession or setting an error
        var liveLoggingIn = delayedOldState
        liveLoggingIn.auth = AppleAuthView(status: .loggingIn, attemptId: attempt2Id, error: nil)
        store.applyHostState(liveLoggingIn)
        store.notice = nil
        store.handleOpenURL(try XCTUnwrap(URL(string: "tech.anycreative.hub://callback?code=x&state=y")))
        try await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertFalse(
            activeSession.isCanceled,
            "handleOpenURL must be ignored during loopback login without canceling loopback webAuthSession"
        )
        XCTAssertNil(store.notice, "ignored custom-scheme URL in loopback mode must not surface spurious error")

        // Verify Attempt 2's Rust LoopbackCallback listener is genuinely bound and accepting HTTP callbacks
        let comps = try XCTUnwrap(URLComponents(url: activeSession.url, resolvingAgainstBaseURL: false))
        let redirectURI = try XCTUnwrap(comps.queryItems?.first(where: { $0.name == "redirect_uri" })?.value)
        let probeURL = try XCTUnwrap(URL(string: "\(redirectURI)?error=access_denied"))
        let (_, response) = try await URLSession.shared.data(from: probeURL)
        let httpResp = try XCTUnwrap(response as? HTTPURLResponse)
        XCTAssertEqual(httpResp.statusCode, 200, "Attempt 2 LoopbackCallback listener must remain alive")

        // Wait for OAuth denial callback to auto-dismiss Attempt 2's session and return to .loggedOut
        let dismissDeadline = Date().addingTimeInterval(3.0)
        while Date() < dismissDeadline {
            if store.hostState.auth.status == .loggedOut && activeSession.isCanceled {
                break
            }
            try await Task.sleep(nanoseconds: 25_000_000)
        }
        XCTAssertEqual(store.hostState.auth.status, .loggedOut)
        XCTAssertNotNil(store.hostState.auth.error)
        XCTAssertTrue(activeSession.isCanceled, "OAuth error must auto-dismiss active webAuthSession")

        await store.shutdown()
    }

    func testCustomRedirectModeIgnoresStrayNonMatchingOpenURLWithoutDismissingSheet() async throws {
        @MainActor
        final class MockWebAuthSession: WebAuthSessionControlling {
            let url: URL
            private(set) var isCanceled = false

            init(url: URL) { self.url = url }
            func start() -> Bool { true }
            func cancel() { isCanceled = true }
        }

        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        var cfg = defaultAppleHubConfig(dataDir: tempDir.path)
        cfg.customRedirectUri = "tech.anycreative.hub://callback"

        var createdSession: MockWebAuthSession?
        let store = try HubStore(config: cfg) { url, _, _ in
            let mock = MockWebAuthSession(url: url)
            createdSession = mock
            return mock
        }

        store.startLogin()
        let deadline = Date().addingTimeInterval(3.0)
        while Date() < deadline {
            if store.hostState.auth.status == .loggingIn && createdSession != nil {
                break
            }
            try await Task.sleep(nanoseconds: 25_000_000)
        }

        let session = try XCTUnwrap(createdSession)
        XCTAssertEqual(store.hostState.auth.status, .loggingIn)
        XCTAssertFalse(session.isCanceled)

        // Stray deep link with non-matching host/path must NOT dismiss the active custom-redirect sheet
        store.handleOpenURL(try XCTUnwrap(URL(string: "tech.anycreative.hub://other?code=x&state=y")))
        try await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertFalse(
            session.isCanceled,
            "stray non-matching custom-scheme URL must not dismiss active webAuthSession"
        )
        XCTAssertEqual(store.hostState.auth.status, .loggingIn)
        XCTAssertNil(store.notice)

        // Matching endpoint (`tech.anycreative.hub://callback?error=access_denied`) dismisses sheet & finishes attempt
        store.handleOpenURL(try XCTUnwrap(URL(string: "tech.anycreative.hub://callback?error=access_denied")))
        let finishDeadline = Date().addingTimeInterval(3.0)
        while Date() < finishDeadline {
            if store.hostState.auth.status == .loggedOut && session.isCanceled {
                break
            }
            try await Task.sleep(nanoseconds: 25_000_000)
        }
        XCTAssertTrue(session.isCanceled)
        XCTAssertEqual(store.hostState.auth.status, .loggedOut)

        await store.shutdown()
    }
}
