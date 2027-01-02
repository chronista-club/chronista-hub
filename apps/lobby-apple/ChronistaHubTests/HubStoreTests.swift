// Action: mem_1CiW4meQG11hKzDyVMjumu
import CreoUI
import XCTest
@testable import ChronistaHub

@MainActor
final class HubStoreTests: XCTestCase {
    private func loc(_ key: String) -> String {
        Bundle.main.localizedString(forKey: key, value: key, table: nil)
    }

    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("chronista-hub-ios-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    func testEighteenFamilyModeThemesMatchTheFfiAllowListAndFallBackToOldSchoolDark() {
        let allIds = allowedAppleThemes()
        XCTAssertEqual(allIds.count, 18)

        var expected: [String] = []
        for family in ["oldschool", "mint", "sora", "contrast", "tale", "ichimi"] {
            for mode in ["dark", "light", "system"] {
                expected.append("\(family)-\(mode)")
            }
        }
        XCTAssertEqual(Set(allIds), Set(expected))

        for id in expected {
            let selection = HubThemeCatalog.selection(for: id)
            XCTAssertEqual(selection.id, id)
        }

        let fallback = HubThemeCatalog.selection(for: "nonexistent-theme")
        XCTAssertEqual(fallback.id, "oldschool-dark")
        XCTAssertEqual(fallback, HubThemeSelection(family: .oldschool, mode: .dark))
        XCTAssertEqual(HubThemeCatalog.selection(for: "ichimi-auto").id, HubThemeCatalog.defaultThemeId)
    }

    func testThemeFamiliesFollowCreoUiOrderAndNames() {
        XCTAssertEqual(HubThemeFamily.allCases.map(\.rawValue),
                       ["oldschool", "mint", "sora", "contrast", "tale", "ichimi"])
        XCTAssertEqual(HubThemeFamily.allCases.map(\.label),
                       ["Old School", "Creo", "Sora", "Contrast", "Tale", "Ichimi"])
        for family in HubThemeFamily.allCases {
            XCTAssertEqual(family.creoFamily.rawValue, family.rawValue)
        }
        XCTAssertEqual(HubThemeMode.allCases, [.system, .light, .dark])
        XCTAssertEqual(HubThemeMode.allCases.map(\.label), ["System", "Light", "Dark"].map(loc))
    }

    func testSystemModeFollowsColorSchemeAndFixedModesPinIt() {
        let system = HubThemeCatalog.selection(for: "tale-system")
        XCTAssertEqual(system.label, "Tale · \(loc("System"))")
        XCTAssertNil(system.preferredColorScheme, "system must not force a color scheme")
        XCTAssertEqual(HubThemeCatalog.resolvedCreoTheme(for: "tale-system", colorScheme: .light), .taleLight)
        XCTAssertEqual(HubThemeCatalog.resolvedCreoTheme(for: "tale-system", colorScheme: .dark), .taleDark)

        let light = HubThemeCatalog.selection(for: "sora-light")
        XCTAssertEqual(light.preferredColorScheme, .light)
        XCTAssertEqual(light.fixedCreoTheme, .soraLight)
        XCTAssertEqual(HubThemeCatalog.resolvedCreoTheme(for: "sora-light", colorScheme: .dark), .soraLight)

        let dark = HubThemeCatalog.selection(for: "ichimi-dark")
        XCTAssertEqual(dark.preferredColorScheme, .dark)
        XCTAssertEqual(dark.fixedCreoTheme, .ichimiDark)
        XCTAssertEqual(dark.label, "Ichimi · \(loc("Dark"))")
    }

    func testSelectionKeepsTheOtherAxisWhenChangingOne() {
        let base = HubThemeSelection(family: .sora, mode: .light)
        XCTAssertEqual(base.with(mode: .system).id, "sora-system")
        XCTAssertEqual(base.with(family: .tale).id, "tale-light")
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
        XCTAssertEqual(cfg.oidcClientId, "mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7")
        XCTAssertEqual(cfg.customRedirectUri, "tech.anycreative.hub://callback")
        XCTAssertEqual(cfg.callbackPort, 32800)

        let store = try HubStore(config: cfg)
        XCTAssertEqual(store.hostState.auth.status, .loggedOut)
        XCTAssertEqual(store.currentThemeSelection, HubThemeSelection(family: .oldschool, mode: .dark))

        // Connection status flat-tool localized copy check
        XCTAssertEqual(HubStore.connectionLabel(.connected), loc("Connected"))
        XCTAssertEqual(HubStore.connectionLabel(.connecting), loc("Connecting…"))
        XCTAssertEqual(
            HubStore.connectionLabel(.reconnecting(attempt: 3)),
            String(format: loc("Reconnecting (%u)"), UInt32(3))
        )
        XCTAssertEqual(HubStore.connectionLabel(.disconnected), loc("Disconnected"))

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
            createdAt: "2026-12-10T00:00:00Z",
            kind: "standard"
        )

        store.sharedGroups = ["usr_org_valid", "rm_stale_removed", "rm_valid"]
        store.messageDraft = "draft text"
        store.showNewField = true
        store.fieldTitleDraft = "Midnight Burst"
        store.fieldSlugDraft = "〜party2027"
        store.fieldOwnerDraft = "studio"
        store.fieldVisibilityDraft = .public
        store.fieldRoomDraft = "rm_valid"

        var loggedInState = store.hostState
        loggedInState.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        loggedInState.snapshot.orgs = [validOrg]
        loggedInState.snapshot.rooms = [validRoom]
        store.applyHostState(loggedInState)

        XCTAssertEqual(store.sharedGroups, ["usr_org_valid", "rm_valid"])
        XCTAssertEqual(store.messageDraft, "draft text")
        XCTAssertTrue(store.showNewField)

        // RoomRevoked event closes detail sheet and sets notice
        store.showRoomDetail = true
        store.applyHostEvent(.roomRevoked(roomId: "rm_valid"))
        XCTAssertFalse(store.showRoomDetail)
        XCTAssertEqual(store.notice?.text, String(format: loc("Access to Channel (%@) ended."), "rm_valid"))

        // Transitioning back to loggedOut clears all drafts & sharedGroups
        var loggedOutState = loggedInState
        loggedOutState.auth = AppleAuthView(status: .loggedOut, attemptId: 1, error: nil)
        store.applyHostState(loggedOutState)

        XCTAssertEqual(store.sharedGroups, [])
        XCTAssertEqual(store.messageDraft, "")
        XCTAssertFalse(store.showNewField)
        XCTAssertEqual(store.fieldTitleDraft, "")
        XCTAssertEqual(store.fieldSlugDraft, "")
        XCTAssertEqual(store.fieldOwnerDraft, "")
        XCTAssertEqual(store.fieldVisibilityDraft, .private)
        XCTAssertEqual(store.fieldRoomDraft, "")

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
            createdAt: "2026-12-10T00:00:00Z",
            kind: "standard"
        )
        let room2 = AppleRoom(
            roomId: "rm_2",
            name: "dev",
            orgUser: "usr_org_1",
            createdBy: "usr_me",
            createdAt: "2026-12-10T00:00:00Z",
            kind: "standard"
        )
        let initialPresence = AppleDesiredPresence(
            statusText: "集中作業中",
            app: "ChronistaHub",
            visibility: .shared,
            audience: AppleAudience(users: [], machines: [], groups: ["usr_org_1"])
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
            audience: AppleAudience(users: [], machines: [], groups: ["rm_1"])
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
        cfg.customRedirectUri = nil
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

        // Restore live Attempt 2 .loggingIn view
        var liveLoggingIn = delayedOldState
        liveLoggingIn.auth = AppleAuthView(status: .loggingIn, attemptId: attempt2Id, error: nil)
        store.applyHostState(liveLoggingIn)
        store.notice = nil

        // Verify Attempt 2's Rust LoopbackCallback listener ignores stale/missing state with 400
        // and stays alive until a matching state callback arrives.
        let comps = try XCTUnwrap(URLComponents(url: activeSession.url, resolvingAgainstBaseURL: false))
        let redirectURI = try XCTUnwrap(comps.queryItems?.first(where: { $0.name == "redirect_uri" })?.value)
        let stateValue = try XCTUnwrap(comps.queryItems?.first(where: { $0.name == "state" })?.value)
        let staleURL = try XCTUnwrap(URL(string: "\(redirectURI)?error=access_denied&state=wrong-state"))
        let (_, staleResp) = try await URLSession.shared.data(from: staleURL)
        XCTAssertEqual((staleResp as? HTTPURLResponse)?.statusCode, 400, "wrong state must return 400 without closing listener")
        XCTAssertFalse(activeSession.isCanceled, "wrong state must not dismiss active webAuthSession")

        let probeURL = try XCTUnwrap(URL(string: "\(redirectURI)?error=access_denied&state=\(stateValue)"))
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

    func testCustomRedirectWebAuthCompletionValidatesEndpointAndIsAtMostOnce() async throws {
        @MainActor
        final class MockWebAuthSession: WebAuthSessionControlling {
            let url: URL
            let completion: @Sendable (URL?, (any Error)?) -> Void
            private(set) var isCanceled = false

            init(url: URL, completion: @escaping @Sendable (URL?, (any Error)?) -> Void) {
                self.url = url
                self.completion = completion
            }
            func start() -> Bool { true }
            func cancel() { isCanceled = true }
        }

        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let cfg = defaultAppleHubConfig(dataDir: tempDir.path)
        XCTAssertEqual(cfg.customRedirectUri, "tech.anycreative.hub://callback")

        var createdSession: MockWebAuthSession?
        let store = try HubStore(config: cfg) { url, _, completion in
            let mock = MockWebAuthSession(url: url, completion: completion)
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

        // Non-matching callback endpoint or stale state must be ignored without closing active login
        session.completion(try XCTUnwrap(URL(string: "tech.anycreative.hub://other?code=x&state=y")), nil)
        try await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertEqual(store.hostState.auth.status, .loggingIn)
        XCTAssertNil(store.notice)

        let authComps = try XCTUnwrap(URLComponents(url: session.url, resolvingAgainstBaseURL: false))
        let stateValue = try XCTUnwrap(authComps.queryItems?.first(where: { $0.name == "state" })?.value)
        session.completion(try XCTUnwrap(URL(string: "tech.anycreative.hub://callback?error=access_denied&state=wrong")), nil)
        try await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertEqual(store.hostState.auth.status, .loggingIn, "stale state must not abort active custom-scheme login")
        store.notice = nil

        // Matching callback URL completes attempt once; a duplicate invocation is ignored cleanly without error notice
        let validDenyURL = try XCTUnwrap(URL(string: "tech.anycreative.hub://callback?error=access_denied&state=\(stateValue)"))
        session.completion(validDenyURL, nil)
        session.completion(validDenyURL, nil)
        let finishDeadline = Date().addingTimeInterval(3.0)
        while Date() < finishDeadline {
            if store.hostState.auth.status == .loggedOut {
                break
            }
            try await Task.sleep(nanoseconds: 25_000_000)
        }
        XCTAssertEqual(store.hostState.auth.status, .loggedOut)
        XCTAssertEqual(
            store.notice?.text,
            loc("Sign-in wasn't permitted. Please try again."),
            "first callback surfaces clean localized OAuth denial once; duplicate callback is ignored without 'no active login flow'"
        )

        await store.shutdown()
    }

    func testFieldSlugNormalizationAndManagementAuthorization() async throws {
        XCTAssertEqual(HubStore.normalizeFieldSlug("party2027"), "party2027")
        XCTAssertEqual(HubStore.normalizeFieldSlug("  ~Party-2027  "), "party-2027")
        XCTAssertEqual(HubStore.normalizeFieldSlug("〜Studio"), "studio")
        XCTAssertEqual(HubStore.normalizeFieldSlug("～Live-Stage"), "live-stage")
        XCTAssertEqual(HubStore.normalizeFieldSlug("@anycreative〜Party2027"), "party2027")
        XCTAssertEqual(HubStore.normalizeFieldSlug("@mako~"), "")

        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))

        var state = store.hostState
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_me",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_me",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        state.snapshot.orgs = [
            AppleOrganization(
                usrId: "usr_org_owner",
                handle: "anycreative",
                displayName: "Anycreative",
                canonicalPath: "/@anycreative",
                accountType: "organization",
                role: "owner"
            ),
            AppleOrganization(
                usrId: "usr_org_admin",
                handle: "studio-admin",
                displayName: nil,
                canonicalPath: "/@studio-admin",
                accountType: "organization",
                role: "admin"
            ),
            AppleOrganization(
                usrId: "usr_org_member",
                handle: "club-crew",
                displayName: nil,
                canonicalPath: "/@club-crew",
                accountType: "organization",
                role: "member"
            )
        ]
        store.applyHostState(state)

        func makeField(ownerUser: String, ownerHandle: String) -> AppleFieldRecord {
            AppleFieldRecord(
                fieldId: "fld_1",
                ownerUser: ownerUser,
                ownerHandle: ownerHandle,
                slug: "party2027",
                canonicalAddress: "@\(ownerHandle)~party2027",
                title: "Party 2027",
                description: nil,
                visibility: .public,
                roomId: nil,
                liveness: .offline,
                graceUntil: nil,
                occupancy: nil,
                performer: nil,
                createdBy: "usr_me",
                createdAt: "t",
                updatedAt: "t",
                audience: nil,
                performerUsers: nil
            )
        }

        XCTAssertTrue(store.canManageField(makeField(ownerUser: "usr_me", ownerHandle: "mako")))
        XCTAssertTrue(store.canManageField(makeField(ownerUser: "usr_org_owner", ownerHandle: "anycreative")))
        XCTAssertTrue(store.canManageField(makeField(ownerUser: "usr_org_admin", ownerHandle: "studio-admin")))
        XCTAssertFalse(store.canManageField(makeField(ownerUser: "usr_org_member", ownerHandle: "club-crew")))
        XCTAssertFalse(store.canManageField(makeField(ownerUser: "usr_other", ownerHandle: "other")))

        // Eligible Field Channels filtering & reset on owner switch + unmatched live fields count
        state.snapshot.rooms = [
            AppleRoom(
                roomId: "rm_personal_mine",
                name: "personal-studio",
                orgUser: nil,
                createdBy: "usr_me",
                createdAt: "t",
                kind: "standard"
            ),
            AppleRoom(
                roomId: "rm_personal_other",
                name: "other-studio",
                orgUser: nil,
                createdBy: "usr_other",
                createdAt: "t",
                kind: "standard"
            ),
            AppleRoom(
                roomId: "rm_direct",
                name: "dm",
                orgUser: nil,
                createdBy: "usr_me",
                createdAt: "t",
                kind: "direct"
            ),
            AppleRoom(
                roomId: "rm_org_anycreative",
                name: "center",
                orgUser: "usr_org_owner",
                createdBy: "usr_other",
                createdAt: "t",
                kind: "standard"
            ),
            AppleRoom(
                roomId: "rm_org_direct",
                name: "org-dm",
                orgUser: "usr_org_owner",
                createdBy: "usr_me",
                createdAt: "t",
                kind: "direct"
            )
        ]
        state.snapshot.fieldRecords = [
            makeField(ownerUser: "usr_org_owner", ownerHandle: "anycreative")
        ]
        state.snapshot.fields = [
            AppleFieldEntry(
                id: "@anycreative~party2027",
                owner: "usr_org_owner",
                visibility: .public,
                audience: nil,
                liveness: .connected,
                graceUntil: nil,
                updatedAt: 1,
                title: "Party 2027",
                occupancy: 5,
                performer: "DJ Mako",
                endpoint: nil
            ),
            AppleFieldEntry(
                id: "cf_legacy_stage",
                owner: "usr_other",
                visibility: .public,
                audience: nil,
                liveness: .connected,
                graceUntil: nil,
                updatedAt: 1,
                title: "Legacy Stage",
                occupancy: 3,
                performer: nil,
                endpoint: nil
            )
        ]
        store.applyHostState(state)

        // Personal owner ("") only lists own non-org standard channels
        store.fieldOwnerDraft = ""
        XCTAssertEqual(store.eligibleFieldRooms.map(\.roomId), ["rm_personal_mine"])
        store.fieldRoomDraft = "rm_personal_mine"

        // Switching to @anycreative resets incompatible fieldRoomDraft and lists only org standard channels
        store.fieldOwnerDraft = "anycreative"
        XCTAssertEqual(store.fieldRoomDraft, "")
        XCTAssertEqual(store.eligibleFieldRooms.map(\.roomId), ["rm_org_anycreative"])
        store.fieldRoomDraft = "rm_org_anycreative"

        // Switching back to personal ("") resets org room draft too
        store.fieldOwnerDraft = ""
        XCTAssertEqual(store.fieldRoomDraft, "")

        // Unmatched live fields remain visible alongside fieldRecords without duplicating matched @handle~slug
        XCTAssertEqual(store.unmatchedLiveFields.map(\.id), ["cf_legacy_stage"])
        XCTAssertEqual(store.totalFieldsCount, 2)

        // Optional slug auto-naming placeholder (Plan 2) and inner-tilde rejection
        XCTAssertEqual(HubStore.slugifyFieldTitle("Midnight Burst 2027!"), "midnight-burst-2027")
        XCTAssertNil(HubStore.slugifyFieldTitle("日曜セッション"))
        XCTAssertEqual(
            HubStore.fieldSlugPlaceholder(title: "Midnight Burst", visibility: .public),
            String(format: loc("%@ (auto if blank)"), "midnight-burst")
        )
        XCTAssertEqual(
            HubStore.fieldSlugPlaceholder(title: "日曜セッション", visibility: .public),
            loc("Random if blank")
        )
        XCTAssertEqual(
            HubStore.fieldSlugPlaceholder(title: "Midnight Burst", visibility: .private),
            loc("Random if blank")
        )
        XCTAssertEqual(
            HubStore.fieldSlugPlaceholder(title: "Midnight Burst", visibility: .shared),
            loc("Random if blank")
        )
        XCTAssertEqual(HubStore.normalizeFieldSlug(""), "")
        XCTAssertFalse(HubStore.isValidFieldSlug(HubStore.normalizeFieldSlug("foo~bar")))

        // Default shared presence groups select orgs then standard rooms before direct rooms
        let orgGroup = AppleOrganization(
            usrId: "usr_org_any",
            handle: "anycreative",
            displayName: "AnyCreative",
            canonicalPath: "/@anycreative",
            accountType: "organization",
            role: "owner"
        )
        let dmRoom = AppleRoom(
            roomId: "rm_dm_1",
            name: "DM",
            orgUser: nil,
            createdBy: "usr_mako",
            createdAt: "2026-12-28T00:00:00Z",
            kind: "direct"
        )
        let stdRoom = AppleRoom(
            roomId: "rm_std_1",
            name: "Center",
            orgUser: nil,
            createdBy: "usr_mako",
            createdAt: "2026-12-28T00:00:00Z",
            kind: "standard"
        )
        XCTAssertEqual(
            HubStore.defaultPresenceGroups(orgs: [orgGroup], rooms: [dmRoom, stdRoom]),
            ["usr_org_any", "rm_std_1", "rm_dm_1"]
        )

        var expState = store.hostState
        expState.snapshot.orgs = [orgGroup]
        expState.snapshot.rooms = [stdRoom]
        expState.snapshot.frontDoorShowPresence = true
        expState.snapshot.myPresence = AppleDesiredPresence(
            statusText: "作業中",
            app: "hub",
            visibility: .public,
            audience: AppleAudience(users: [], machines: [], groups: [])
        )
        store.applyHostState(expState)
        XCTAssertEqual(store.presenceExposure.visibilityLabel, loc("Visible to everyone (including signed-out visitors)"))
        XCTAssertEqual(store.presenceExposure.contentLabel, String(format: loc("\"%@\""), "作業中") + " · hub")
        XCTAssertEqual(
            store.presenceExposure.publicPageLabel,
            String(format: loc("%@: shown on your public page"), "/@mako")
        )

        // Machine Detail Inspector & quick Channel open with preselected -> @handle target
        let extraRoom = AppleRoom(
            roomId: "rm_std_2",
            name: "Dev",
            orgUser: "usr_org_any",
            createdBy: "usr_mako",
            createdAt: "2026-12-28T00:00:00Z",
            kind: "standard"
        )
        expState.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "auth0|mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        expState.snapshot.rooms = [stdRoom, extraRoom, dmRoom]
        expState.snapshot.machines = [
            AppleMachineEntry(
                id: "nd_mac_1",
                owner: "usr_mako",
                visibility: .shared,
                audience: AppleAudience(users: [], machines: [], groups: ["usr_org_any"]),
                liveness: .connected,
                graceUntil: nil,
                updatedAt: 1_798_452_000_000,
                name: "mito-mac",
                activeLanes: 2,
                lanes: ["chronista-hub/lane/lead", "vantage-point/lane/lead"],
                hasMachineAgent: true,
                endpoints: ["100.64.0.10:12879"]
            )
        ]
        expState.snapshot.discoveredNodes = [
            AppleDiscoveredNode(
                nodeId: "nd_mac_1",
                handle: "mito-mac.local",
                name: "mito-mac",
                endpoints: ["100.64.0.10:12879"],
                registeredAt: "2026-12-28T00:00:00Z",
                visibility: .shared,
                connected: true,
                audience: AppleAudience(users: [], machines: [], groups: ["usr_org_any"])
            )
        ]
        expState.snapshot.roomMachines = ["rm_std_1": ["nd_mac_1"]]
        store.applyHostState(expState)

        store.selectMachine("nd_mac_1")
        let inspector = try XCTUnwrap(store.activeMachineView)
        XCTAssertEqual(inspector.handle, "mito-mac.local")
        XCTAssertEqual(inspector.directAgentAddress, "agent@mito-mac.local")
        XCTAssertEqual(inspector.broadcastAgentAddress, "agent@machine")
        XCTAssertTrue(inspector.relayConnected)
        XCTAssertTrue(inspector.isOwned)
        XCTAssertEqual(inspector.laneCount, 2)
        XCTAssertEqual(inspector.enrolledRooms.map(\.roomId), ["rm_std_1"])
        XCTAssertEqual(inspector.unenrolledStandardRooms.map(\.roomId), ["rm_std_2"])

        store.openChannelForMachine(roomId: "rm_std_1", handle: inspector.handle)
        XCTAssertNil(store.activeMachineId)
        XCTAssertEqual(store.selectedMachineHandle, "mito-mac.local")
        XCTAssertFalse(store.targetAgentMachine)

        await store.shutdown()
    }

    func testHeaderStatusPillSummaryOmitsVisibilityTextAndReflectsHandleStatusAndConnection() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))

        var state = store.hostState
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        state.snapshot.connection = .connected
        state.snapshot.me = nil
        store.applyHostState(state)

        XCTAssertEqual(store.headerStatusPill.leadText, loc("Syncing…"))
        XCTAssertNil(store.headerStatusPill.subText)
        XCTAssertFalse(store.headerStatusPill.isWarning)
        XCTAssertFalse(store.showSelfProfile)

        // Off visibility while connected still includes connection state in VoiceOver and detects pending draft (SF-02, SF-03)
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        state.snapshot.myPresence = nil
        store.applyHostState(state)
        XCTAssertEqual(store.headerStatusPill.leadText, "@mako")
        XCTAssertTrue(store.headerStatusPill.accessibilityValue.contains(loc("Presence off")))
        XCTAssertTrue(store.headerStatusPill.accessibilityValue.contains(loc("Connected")))
        store.statusEdited = true
        store.statusDraft = "オフからの一言下書き"
        XCTAssertTrue(store.headerStatusPill.hasPendingDraft)
        XCTAssertTrue(store.headerStatusPill.accessibilityValue.contains(loc("Unsaved changes")))
        store.statusEdited = false
        store.statusDraft = ""

        // First-time user without @handle routes to dedicated Step 2 onboarding instead of opening profile sheet
        let newUserStore = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.appendingPathComponent("new-user").path))
        var newUserState = newUserStore.hostState
        newUserState.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        newUserState.snapshot.connection = .connected
        newUserState.snapshot.me = AppleMeProfile(
            usrId: "usr_new",
            handle: nil,
            displayName: nil,
            canonicalPath: nil,
            creoSub: "sub_new",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        newUserStore.applyHostState(newUserState)
        XCTAssertTrue(newUserStore.needsHandleOnboarding, "logged-in user without @handle must enter Step 2 onboarding")
        XCTAssertFalse(newUserStore.showSelfProfile, "initial @handle onboarding must not auto-open profile sheet")

        // Phrase generator produces valid 3-word canonical handles <= 20 chars
        let firstPhrase = newUserStore.suggestedHandle
        XCTAssertTrue(HubStore.isValidCanonicalHandle(firstPhrase))
        XCTAssertLessThanOrEqual(firstPhrase.count, 20)
        XCTAssertEqual(firstPhrase.split(separator: "-").count, 3)
        newUserStore.rerollSuggestedHandle()
        XCTAssertNotEqual(newUserStore.suggestedHandle, firstPhrase)
        XCTAssertTrue(HubStore.isValidCanonicalHandle(newUserStore.suggestedHandle))
        newUserStore.applySuggestedHandle()
        XCTAssertEqual(newUserStore.handleDraft, newUserStore.suggestedHandle)

        // Strict normalization + validation parity with Hub server & Desktop
        XCTAssertEqual(HubStore.normalizeHandleDraft("  @Mako  "), "mako")
        XCTAssertTrue(HubStore.isValidCanonicalHandle(HubStore.normalizeHandleDraft("  @Mako  ")))
        XCTAssertEqual(HubStore.normalizeHandleDraft("@@mako"), "mako")
        XCTAssertTrue(HubStore.isValidCanonicalHandle(HubStore.normalizeHandleDraft("@@mako")))
        XCTAssertFalse(HubStore.isValidCanonicalHandle(HubStore.normalizeHandleDraft("@ foo")))
        XCTAssertFalse(HubStore.isValidCanonicalHandle(HubStore.normalizeHandleDraft("@ @foo")))

        // Handle-claim errors translate cleanly
        XCTAssertEqual(
            HubErrorText.describe("hub: handle is taken or reserved", context: .general),
            loc("This @handle is already taken or reserved. Please try another.")
        )
        XCTAssertEqual(
            HubErrorText.describe("hub: handle already set; use /settings to rename", context: .general),
            loc("Your @handle is already set. You can change it in /settings.")
        )

        // Default production endpoint stays hidden on LoginView; custom endpoint is shown
        XCTAssertFalse(newUserStore.showsEndpointOnLogin)
        var customEndpointState = newUserState
        customEndpointState.hub = AppleHubInfo(
            unisonEndpoint: "127.0.0.1:12879",
            publicWebUrl: "http://127.0.0.1:3000",
            fieldsUiEnabled: false
        )
        newUserStore.applyHostState(customEndpointState)
        XCTAssertTrue(newUserStore.showsEndpointOnLogin)

        // Once handle is claimed, onboarding completes automatically
        newUserState.snapshot.me?.handle = "amber-cedar-fox"
        newUserStore.applyHostState(newUserState)
        XCTAssertFalse(newUserStore.needsHandleOnboarding)
        await newUserStore.shutdown()

        // Claimed @handle in shared visibility omits '指定公開' from visible pill text while keeping VoiceOver
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        state.snapshot.orgs = [
            AppleOrganization(
                usrId: "usr_org_any",
                handle: "anycreative",
                displayName: "Anycreative",
                canonicalPath: "/@anycreative",
                accountType: "organization",
                role: "owner"
            )
        ]
        state.snapshot.myPresence = AppleDesiredPresence(
            statusText: nil,
            app: nil,
            visibility: .shared,
            audience: AppleAudience(users: [], machines: [], groups: ["usr_org_any"])
        )
        store.applyHostState(state)

        XCTAssertEqual(store.headerStatusPill.leadText, "@mako")
        XCTAssertNil(store.headerStatusPill.subText)
        XCTAssertFalse(store.headerStatusPill.isWarning)
        XCTAssertFalse(store.headerStatusPill.leadText.contains(loc("Shared")))
        XCTAssertTrue(
            store.headerStatusPill.accessibilityValue.contains(
                String(format: loc("%@, %@"), loc("Shared"), loc("Connected"))
            )
        )

        // Committed one-liner appears in subText; unsaved draft sets hasPendingDraft without mutating committed subText
        state.snapshot.myPresence?.statusText = "Modeling Factory 連携を構想中"
        store.applyHostState(state)
        XCTAssertEqual(store.headerStatusPill.leadText, "@mako")
        XCTAssertEqual(store.headerStatusPill.subText, "Modeling Factory 連携を構想中")
        XCTAssertFalse(store.headerStatusPill.hasPendingDraft)

        store.statusEdited = true
        store.statusDraft = "別の一言を下書き中"
        XCTAssertEqual(store.headerStatusPill.subText, "Modeling Factory 連携を構想中")
        XCTAssertTrue(store.headerStatusPill.hasPendingDraft)
        XCTAssertTrue(store.headerStatusPill.accessibilityValue.contains(loc("Unsaved changes")))

        // Reconnecting surfaces connection label first with @handle in subText
        state.snapshot.connection = .reconnecting(attempt: 2)
        store.applyHostState(state)
        XCTAssertEqual(store.headerStatusPill.leadText, String(format: loc("Reconnecting (%u)"), UInt32(2)))
        XCTAssertEqual(store.headerStatusPill.subText, "@mako")
        XCTAssertTrue(store.headerStatusPill.isWarning)

        // Logout clears both self and non-nil other profile presentation states (SF-04)
        let otherBeforeLogout = AppleHumanEntry(
            id: "usr_mito",
            owner: "usr_mito",
            visibility: .public,
            audience: nil,
            liveness: .connected,
            graceUntil: nil,
            updatedAt: 1,
            app: nil,
            statusText: "オンライン",
            handle: nil,
            displayName: nil
        )
        store.openHumanProfile(otherBeforeLogout)
        XCTAssertNotNil(store.activeOtherProfile)
        store.showSelfProfile = true
        var loggedOut = state
        loggedOut.auth = AppleAuthView(status: .loggedOut, attemptId: 1, error: nil)
        store.applyHostState(loggedOut)
        XCTAssertFalse(store.showSelfProfile)
        XCTAssertNil(store.activeOtherProfile)

        await store.shutdown()
    }

    func testProfileSelectionKnownHandleResolutionInitialsAndFrontDoorUrlValidation() async throws {
        XCTAssertEqual(
            HubStore.avatarInitials(displayName: "Mako", handle: "mako", fallbackId: "usr_1"),
            "MA"
        )
        XCTAssertEqual(
            HubStore.avatarInitials(displayName: "Mako Takahashi", handle: "mako", fallbackId: "usr_1"),
            "MT"
        )
        XCTAssertEqual(
            HubStore.avatarInitials(displayName: "みと", handle: "mito", fallbackId: "usr_2"),
            "みと"
        )
        XCTAssertEqual(
            HubStore.avatarInitials(displayName: nil, handle: "mito", fallbackId: "usr_2"),
            "MI"
        )
        XCTAssertEqual(
            HubStore.avatarInitials(displayName: nil, handle: nil, fallbackId: "usr_me", isUnclaimedSelf: true),
            "?"
        )

        XCTAssertEqual(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: "mito"),
            "https://hub.chronista.club/@mito"
        )
        XCTAssertEqual(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: "@mito-357"),
            "https://hub.chronista.club/@mito-357"
        )
        XCTAssertEqual(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: "mito-"),
            "https://hub.chronista.club/@mito-"
        )
        let handle31 = String(repeating: "a", count: 31)
        let handle32 = String(repeating: "a", count: 32)
        XCTAssertEqual(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: handle31),
            "https://hub.chronista.club/@\(handle31)"
        )
        XCTAssertThrowsError(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: handle32)
        )
        XCTAssertThrowsError(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: "mito/../admin")
        )
        XCTAssertThrowsError(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: "mito?x=1")
        )
        XCTAssertThrowsError(
            try HubStore.frontDoorUrl(settingsUrl: "https://hub.chronista.club/settings", handle: "-bad")
        )

        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))

        var state = store.hostState
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        let room = AppleRoom(
            roomId: "rm_1",
            name: "hq",
            orgUser: nil,
            createdBy: "usr_mako",
            createdAt: "t",
            kind: "standard"
        )
        state.hostStateRoomDetailForTest(
            room: room,
            members: [
                AppleMember(memberUser: "usr_mako", role: "owner", joinedAt: "t", memberHandle: "mako"),
                AppleMember(memberUser: "usr_mito", role: "member", joinedAt: "t", memberHandle: "mito")
            ]
        )
        store.applyHostState(state)

        let selfEntry = AppleHumanEntry(
            id: "usr_mako",
            owner: "usr_mako",
            visibility: .shared,
            audience: nil,
            liveness: .connected,
            graceUntil: nil,
            updatedAt: 1,
            app: nil,
            statusText: "作業中",
            handle: nil,
            displayName: nil
        )
        let mitoEntry = AppleHumanEntry(
            id: "usr_mito",
            owner: "usr_mito",
            visibility: .public,
            audience: nil,
            liveness: .connected,
            graceUntil: nil,
            updatedAt: 1,
            app: nil,
            statusText: "サウンド調整中",
            handle: nil,
            displayName: nil
        )
        let unknownEntry = AppleHumanEntry(
            id: "usr_guest",
            owner: "usr_guest",
            visibility: .public,
            audience: nil,
            liveness: .connected,
            graceUntil: nil,
            updatedAt: 1,
            app: nil,
            statusText: nil,
            handle: nil,
            displayName: nil
        )

        XCTAssertEqual(store.knownHandle(forUsrId: "usr_mito"), "mito")
        XCTAssertNil(store.knownHandle(forUsrId: "usr_guest"))
        XCTAssertEqual(store.humanLabel(selfEntry), "Mako (@mako)")
        XCTAssertEqual(store.humanLabel(mitoEntry), "@mito")
        XCTAssertEqual(store.humanLabel(unknownEntry), loc("Unnamed"))

        store.openHumanProfile(mitoEntry)
        XCTAssertEqual(store.activeOtherProfile?.id, "usr_mito")
        XCTAssertFalse(store.showSelfProfile)

        // Updating mito's status in humans refreshes activeOtherProfile; leaving humans clears stale sheet (SF-01)
        var updatedMito = mitoEntry
        updatedMito.statusText = "新曲ミックス中"
        state.snapshot.humans = [selfEntry, updatedMito]
        store.applyHostState(state)
        XCTAssertEqual(store.activeOtherProfile?.statusText, "新曲ミックス中")

        state.snapshot.humans = [selfEntry]
        store.applyHostState(state)
        XCTAssertNil(store.activeOtherProfile, "departed user must not linger with stale online status")

        store.openHumanProfile(selfEntry)
        XCTAssertTrue(store.showSelfProfile)
        XCTAssertNil(store.activeOtherProfile)

        await store.shutdown()
    }

    // mem_1CiZJgGtSbVuYhRyCm7mrj: Room / Org を開いていなくても、カードの名前だけで他人が名乗れる。
    func testOtherHumanIdentityComesFromThePresenceCardWithoutRoomOrOrgDetails() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))

        func entry(_ id: String, displayName: String?, handle: String?) -> AppleHumanEntry {
            AppleHumanEntry(
                id: id,
                owner: id,
                visibility: .public,
                audience: nil,
                liveness: .connected,
                graceUntil: nil,
                updatedAt: 1,
                app: nil,
                statusText: nil,
                handle: handle,
                displayName: displayName
            )
        }
        let both = entry("usr_XSP1", displayName: " Carol Doe ", handle: "carol")
        let handleOnly = entry("usr_XSP2", displayName: "  ", handle: " dave ")
        let nameOnly = entry("usr_XSP3", displayName: "Erin", handle: nil)
        let neither = entry("usr_XSP4", displayName: nil, handle: "")

        var state = store.hostState
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        state.snapshot.humans = [both, handleOnly, nameOnly, neither]
        store.applyHostState(state)

        let expected: [(AppleHumanEntry, String, String, String?, String, String?)] = [
            (both, "Carol Doe (@carol)", "Carol Doe", "@carol", "CD", "carol"),
            (handleOnly, "@dave", "@dave", nil, "DA", "dave"),
            (nameOnly, "Erin", "Erin", nil, "ER", nil),
            (neither, loc("Unnamed"), loc("Unnamed"), nil, "?", nil)
        ]
        for (entry, label, primary, secondary, initials, handle) in expected {
            let identity = store.humanIdentity(entry)
            XCTAssertEqual(store.humanLabel(entry), label)
            XCTAssertEqual(identity.primary, primary)
            XCTAssertEqual(identity.secondary, secondary)
            XCTAssertEqual(identity.initials, initials)
            XCTAssertEqual(identity.handle, handle)
            XCTAssertEqual(store.knownHandle(forUsrId: entry.id), handle)
        }

        await store.shutdown()
    }

    func testFieldsUiFlagDefaultsToFalseAndParsesEnvironment() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let baseEnv = ["CHRONISTA_LOBBY_DATA_DIR": tempDir.path]
        let defaultCfg = try HubStore.resolveDefaultConfig(environment: baseEnv)
        XCTAssertFalse(defaultCfg.fieldsUiEnabled)

        for raw in ["", "   ", "false", "0", "yes"] {
            var env = baseEnv
            env["CHRONISTA_HUB_FIELDS_UI_ENABLED"] = raw
            let cfg = try HubStore.resolveDefaultConfig(environment: env)
            XCTAssertFalse(cfg.fieldsUiEnabled, "raw=\(raw)")
        }

        for raw in ["true", "TRUE", " 1 "] {
            var env = baseEnv
            env["CHRONISTA_HUB_FIELDS_UI_ENABLED"] = raw
            let cfg = try HubStore.resolveDefaultConfig(environment: env)
            XCTAssertTrue(cfg.fieldsUiEnabled, "raw=\(raw)")
        }
    }

    func testOnboardingHandleClaimFlowsAndLogoutRace() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))
        // Drain AppleHubController's initial restore_saved_session() loggedOut push before injecting synthetic state.
        try await Task.sleep(nanoseconds: 100_000_000)
        await Task.yield()
        var state = store.hostState
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        state.snapshot.connection = .connected

        // Profile overlay opened during transient me == nil sync closes on entering Step 2
        state.snapshot.me = nil
        store.applyHostState(state)
        store.showSelfProfile = true
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_onboard",
            handle: nil,
            displayName: nil,
            canonicalPath: nil,
            creoSub: "sub_onboard",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        store.applyHostState(state)
        XCTAssertTrue(store.needsHandleOnboarding)
        XCTAssertFalse(store.showSelfProfile)
        XCTAssertNil(store.activeOtherProfile)

        // Helper to wait for async Task inside HubStore
        func settle() async {
            for _ in 0..<20 {
                await Task.yield()
                if !store.isClaimingHandle { break }
            }
            await Task.yield()
        }

        // 1. Success with optional display name clears both drafts and resets isClaimingHandle
        var claimedHandles: [String] = []
        var updatedNames: [String?] = []
        store.claimInitialHandleOverride = { handle in claimedHandles.append(handle) }
        store.updateDisplayNameOverride = { name in updatedNames.append(name) }
        store.handleDraft = "  @Amber-Cedar-Fox "
        store.onboardingDisplayNameDraft = " Mako "
        store.claimInitialHandle()
        await settle()
        XCTAssertEqual(claimedHandles, ["amber-cedar-fox"])
        XCTAssertEqual(updatedNames, ["Mako"])
        XCTAssertEqual(store.handleDraft, "")
        XCTAssertEqual(store.onboardingDisplayNameDraft, "")
        XCTAssertFalse(store.isClaimingHandle)
        XCTAssertNil(store.notice)

        // 2. Claim failure reports Japanese error, preserves handleDraft, skips updateDisplayName
        claimedHandles.removeAll()
        updatedNames.removeAll()
        store.claimInitialHandleOverride = { _ in
            throw AppleFfiError.Rpc(message: "hub: handle is taken or reserved")
        }
        store.handleDraft = "taken-fox"
        store.onboardingDisplayNameDraft = "Mako"
        store.claimInitialHandle()
        await settle()
        XCTAssertEqual(store.handleDraft, "taken-fox")
        XCTAssertEqual(store.onboardingDisplayNameDraft, "Mako")
        XCTAssertFalse(store.isClaimingHandle)
        XCTAssertTrue(updatedNames.isEmpty)
        XCTAssertEqual(
            store.notice?.text,
            loc("This @handle is already taken or reserved. Please try another.")
        )

        // 3. Double-submit while suspended invokes override only once
        var callCount = 0
        var resumeClaim: CheckedContinuation<Void, any Error>?
        store.claimInitialHandleOverride = { _ in
            callCount += 1
            try await withCheckedThrowingContinuation { cont in
                resumeClaim = cont
            }
        }
        store.updateDisplayNameOverride = { name in updatedNames.append(name) }
        store.handleDraft = "quiet-pine-owl"
        store.onboardingDisplayNameDraft = ""
        store.claimInitialHandle()
        for _ in 0..<10 where resumeClaim == nil {
            await Task.yield()
        }
        XCTAssertTrue(store.isClaimingHandle)
        store.claimInitialHandle()
        await Task.yield()
        XCTAssertEqual(callCount, 1)
        resumeClaim?.resume()
        resumeClaim = nil
        await settle()
        XCTAssertFalse(store.isClaimingHandle)
        XCTAssertEqual(store.handleDraft, "")

        // 4. Display-name-only failure clears handleDraft, keeps display name draft, reports error, resets claiming
        XCTAssertEqual(store.hostState.auth.status, .loggedIn)
        store.claimInitialHandleOverride = { _ in }
        store.updateDisplayNameOverride = { _ in
            throw AppleFfiError.Rpc(message: "hub: forbidden")
        }
        store.handleDraft = "warm-tide-lark"
        store.onboardingDisplayNameDraft = "KeepMe"
        store.claimInitialHandle()
        await settle()
        XCTAssertEqual(store.handleDraft, "")
        XCTAssertEqual(store.onboardingDisplayNameDraft, "KeepMe")
        XCTAssertFalse(store.isClaimingHandle)
        XCTAssertEqual(store.notice?.text, HubErrorText.forbidden)

        // 5. Logout during in-flight claim using real controller ordering:
        //    logout() starts -> claim throws "session stopped" BEFORE loggedOut is pushed -> loggedOut arrives.
        updatedNames.removeAll()
        var resumeLogoutClaim: CheckedContinuation<Void, any Error>?
        var resumeLogout: CheckedContinuation<Void, any Error>?
        store.claimInitialHandleOverride = { _ in
            try await withCheckedThrowingContinuation { cont in
                resumeLogoutClaim = cont
            }
        }
        store.updateDisplayNameOverride = { name in updatedNames.append(name) }
        store.logoutOverride = {
            try await withCheckedThrowingContinuation { cont in
                resumeLogout = cont
            }
        }
        store.handleDraft = "clear-brook-hare"
        store.onboardingDisplayNameDraft = "SkipMe"
        store.claimInitialHandle()
        for _ in 0..<10 where resumeLogoutClaim == nil {
            await Task.yield()
        }
        store.logout()
        for _ in 0..<10 where resumeLogout == nil {
            await Task.yield()
        }
        XCTAssertEqual(store.hostState.auth.status, .loggedIn, "loggedOut push has not arrived yet")
        XCTAssertFalse(store.isClaimingHandle)
        resumeLogoutClaim?.resume(throwing: AppleFfiError.InvalidState(message: "session stopped"))
        resumeLogoutClaim = nil
        await settle()
        XCTAssertNil(store.notice, "session stopped before loggedOut push must not set error notice")
        XCTAssertTrue(updatedNames.isEmpty)
        var loggedOutState = store.hostState
        loggedOutState.auth = AppleAuthView(status: .loggedOut, attemptId: 2, error: nil)
        loggedOutState.snapshot.me = nil
        store.applyHostState(loggedOutState)
        resumeLogout?.resume()
        resumeLogout = nil
        await settle()
        XCTAssertNil(store.notice, "logout-induced session stopped must not flash an error on LoginView")
        XCTAssertTrue(updatedNames.isEmpty)
        XCTAssertFalse(store.isClaimingHandle)

        // 6. Same real ordering when logout() starts while updateDisplayName is in-flight
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 3, error: nil)
        store.applyHostState(state)
        var resumeLogoutName: CheckedContinuation<Void, any Error>?
        var resumeLogout2: CheckedContinuation<Void, any Error>?
        store.claimInitialHandleOverride = { _ in }
        store.updateDisplayNameOverride = { _ in
            try await withCheckedThrowingContinuation { cont in
                resumeLogoutName = cont
            }
        }
        store.logoutOverride = {
            try await withCheckedThrowingContinuation { cont in
                resumeLogout2 = cont
            }
        }
        store.handleDraft = "soft-cove-wren"
        store.onboardingDisplayNameDraft = "MidName"
        store.claimInitialHandle()
        for _ in 0..<20 where resumeLogoutName == nil {
            await Task.yield()
        }
        XCTAssertNotNil(resumeLogoutName)
        store.logout()
        for _ in 0..<10 where resumeLogout2 == nil {
            await Task.yield()
        }
        XCTAssertEqual(store.hostState.auth.status, .loggedIn)
        resumeLogoutName?.resume(throwing: AppleFfiError.InvalidState(message: "session stopped"))
        resumeLogoutName = nil
        await settle()
        XCTAssertNil(store.notice, "display-name session stopped before loggedOut push must not set error notice")
        loggedOutState.auth = AppleAuthView(status: .loggedOut, attemptId: 3, error: nil)
        store.applyHostState(loggedOutState)
        resumeLogout2?.resume()
        resumeLogout2 = nil
        await settle()
        XCTAssertNil(store.notice)
        XCTAssertFalse(store.isClaimingHandle)

        await store.shutdown()
    }

    func testResolveDefaultConfigSupportsCustomRedirectDefaultOverrideAndLoopbackOptOut() throws {
        let defaultCfg = try HubStore.resolveDefaultConfig(environment: [:])
        XCTAssertEqual(defaultCfg.oidcClientId, "mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7")
        XCTAssertEqual(defaultCfg.customRedirectUri, "tech.anycreative.hub://callback")

        let overrideRedirectCfg = try HubStore.resolveDefaultConfig(
            environment: ["CHRONISTA_HUB_REDIRECT_URI": "tech.anycreative.hub://alt-callback"]
        )
        XCTAssertEqual(overrideRedirectCfg.customRedirectUri, "tech.anycreative.hub://alt-callback")

        let loopbackCfg = try HubStore.resolveDefaultConfig(
            environment: ["CHRONISTA_HUB_REDIRECT_URI": "loopback"]
        )
        XCTAssertNil(loopbackCfg.customRedirectUri)

        let noneCfg = try HubStore.resolveDefaultConfig(
            environment: ["CHRONISTA_HUB_REDIRECT_URI": "NONE"]
        )
        XCTAssertNil(noneCfg.customRedirectUri)

        let overrideClientCfg = try HubStore.resolveDefaultConfig(
            environment: ["CHRONISTA_HUB_CLIENT_ID": "override-client"]
        )
        XCTAssertEqual(overrideClientCfg.oidcClientId, "override-client")
    }

    func testApplicationWillTerminateNotificationRunsShutdownBlockingSynchronously() async throws {
        final class TrackingNotificationCenter: NotificationCenter, @unchecked Sendable {
            var removeCount = 0
            override func removeObserver(_ observer: Any) {
                removeCount += 1
                super.removeObserver(observer)
            }
        }

        // 1. Real controller path (no override): synchronous shutdown on notification post & idempotent repeat.
        let dir1 = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir1) }
        let center1 = TrackingNotificationCenter()
        var realStore: HubStore? = try HubStore(config: defaultAppleHubConfig(dataDir: dir1.path))
        weak var weakRealStore = realStore
        realStore?.observeApplicationTermination(center: center1)
        XCTAssertTrue(realStore!.hasActiveStreamTaskForTest)
        center1.post(name: UIApplication.willTerminateNotification, object: nil)
        XCTAssertFalse(realStore!.hasActiveStreamTaskForTest)
        do {
            try await realStore!.refreshControllerForTest()
            XCTFail("expected controller to be shut down synchronously by willTerminateNotification")
        } catch let error as AppleFfiError {
            if case .InvalidState(let message) = error {
                XCTAssertEqual(message, "controller is shut down")
            } else {
                XCTFail("unexpected AppleFfiError: \(error)")
            }
        }
        realStore?.shutdownBlocking()
        await realStore?.shutdown()
        realStore = nil
        XCTAssertNil(weakRealStore)
        XCTAssertEqual(center1.removeCount, 1, "observer must be removed on deinit")

        // 2. Re-registration replaces the old observer (only invoked once), off-main post is safe, and deinit unregisters it.
        let dir2 = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir2) }
        let center2 = TrackingNotificationCenter()
        var invokeCount = 0
        var mockStore: HubStore? = try HubStore(config: defaultAppleHubConfig(dataDir: dir2.path))
        weak var weakMockStore = mockStore
        mockStore?.shutdownBlockingOverride = { invokeCount += 1 }
        mockStore?.observeApplicationTermination(center: center2)
        mockStore?.observeApplicationTermination(center: center2)
        XCTAssertEqual(center2.removeCount, 1, "re-registration must remove the previous observer")
        center2.post(name: UIApplication.willTerminateNotification, object: nil)
        XCTAssertEqual(invokeCount, 1)
        let offMainDone = expectation(description: "off-main willTerminateNotification posted")
        DispatchQueue.global().async {
            center2.post(name: UIApplication.willTerminateNotification, object: nil)
            offMainDone.fulfill()
        }
        await fulfillment(of: [offMainDone], timeout: 2.0)
        XCTAssertEqual(invokeCount, 2)
        await mockStore?.shutdown()
        mockStore = nil
        XCTAssertNil(weakMockStore)
        XCTAssertEqual(center2.removeCount, 2, "deinit must remove the active observer")
        center2.post(name: UIApplication.willTerminateNotification, object: nil)
        XCTAssertEqual(invokeCount, 2)
    }

    func testBackgroundFlushGenerationGuardsExpirationAndIsIdempotent() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))

        var waitCalls = 0
        var continuations: [CheckedContinuation<Void, Never>] = []
        var beginIds: [UIBackgroundTaskIdentifier] = [
            UIBackgroundTaskIdentifier(rawValue: 101),
            UIBackgroundTaskIdentifier(rawValue: 202),
            .invalid,
            .invalid,
            UIBackgroundTaskIdentifier(rawValue: 303),
        ]
        var expirations: [@Sendable () -> Void] = []
        var endedIds: [UIBackgroundTaskIdentifier] = []
        let startedExpectations: [XCTestExpectation] = (1...5).map {
            expectation(description: "flush \($0) started")
        }
        var finishedExpectations: [UInt64: XCTestExpectation] = [:]
        for gen: UInt64 in 1...5 {
            finishedExpectations[gen] = expectation(description: "flush gen \(gen) defer finished")
        }

        store.waitForInFlightRefreshOverride = {
            waitCalls += 1
            let idx = waitCalls - 1
            await withCheckedContinuation { cont in
                continuations.append(cont)
                startedExpectations[idx].fulfill()
            }
        }
        store.beginBackgroundTaskOverride = { _, expiration in
            expirations.append(expiration)
            return beginIds.removeFirst()
        }
        store.endBackgroundTaskOverride = { id in
            endedIds.append(id)
        }
        store.onBackgroundFlushFinishedForTest = { gen in
            finishedExpectations[gen]?.fulfill()
        }

        // Flush A (gen 1) starts; repeated call while active is ignored.
        store.flushInFlightRefreshForBackground()
        store.flushInFlightRefreshForBackground()
        await fulfillment(of: [startedExpectations[0]], timeout: 2.0)
        XCTAssertEqual(waitCalls, 1)
        XCTAssertEqual(expirations.count, 1)
        XCTAssertTrue(endedIds.isEmpty)

        // Expire A -> ends task 101 immediately (and clears handle so B can start).
        expirations[0]()
        XCTAssertEqual(endedIds, [UIBackgroundTaskIdentifier(rawValue: 101)])

        // Flush B (gen 2) starts with task 202 before A's UniFFI call returns.
        store.flushInFlightRefreshForBackground()
        await fulfillment(of: [startedExpectations[1]], timeout: 2.0)
        XCTAssertEqual(waitCalls, 2)
        XCTAssertEqual(expirations.count, 2)

        // Stale expiration of A (gen 1) must NOT clear B or end task 202.
        expirations[0]()
        XCTAssertEqual(endedIds, [UIBackgroundTaskIdentifier(rawValue: 101)])
        store.flushInFlightRefreshForBackground()
        XCTAssertEqual(waitCalls, 2)
        XCTAssertEqual(expirations.count, 2)

        // Stale completion of A (gen 1) must finish its defer WITHOUT clearing B or ending task 202.
        continuations[0].resume()
        await fulfillment(of: [finishedExpectations[1]!], timeout: 2.0)
        XCTAssertEqual(endedIds, [UIBackgroundTaskIdentifier(rawValue: 101)])
        // B must still be considered active (no duplicate C started).
        store.flushInFlightRefreshForBackground()
        XCTAssertEqual(waitCalls, 2)
        XCTAssertEqual(expirations.count, 2)

        // Completing B (gen 2) ends task 202 exactly once.
        continuations[1].resume()
        await fulfillment(of: [finishedExpectations[2]!], timeout: 2.0)
        XCTAssertEqual(
            endedIds,
            [UIBackgroundTaskIdentifier(rawValue: 101), UIBackgroundTaskIdentifier(rawValue: 202)]
        )

        // Flush C (gen 3) receiving `.invalid` keeps task active (backgroundFlushTask == nil guard)
        // and ignores stale expiration from A (gen 1) without passing `.invalid` to endBackgroundTask.
        store.flushInFlightRefreshForBackground()
        await fulfillment(of: [startedExpectations[2]], timeout: 2.0)
        // Directly tests `backgroundFlushTask == nil` when taskId == `.invalid`.
        store.flushInFlightRefreshForBackground()
        XCTAssertEqual(expirations.count, 3)
        // Directly tests `if backgroundFlushGen == gen` on expiration when taskId == `.invalid`.
        expirations[0]()
        store.flushInFlightRefreshForBackground()
        XCTAssertEqual(expirations.count, 3)
        // Expire C -> clears task handle without passing `.invalid` to endBackgroundTask.
        expirations[2]()
        XCTAssertEqual(
            endedIds,
            [UIBackgroundTaskIdentifier(rawValue: 101), UIBackgroundTaskIdentifier(rawValue: 202)]
        )

        // Flush D (gen 4) receiving `.invalid` starts while C's continuation is still suspended.
        store.flushInFlightRefreshForBackground()
        await fulfillment(of: [startedExpectations[3]], timeout: 2.0)
        continuations[2].resume()
        await fulfillment(of: [finishedExpectations[3]!], timeout: 2.0)
        // Directly tests `guard backgroundFlushGen == gen` on completion when taskId == `.invalid`.
        store.flushInFlightRefreshForBackground()
        XCTAssertEqual(expirations.count, 4)
        continuations[3].resume()
        await fulfillment(of: [finishedExpectations[4]!], timeout: 2.0)
        XCTAssertEqual(waitCalls, 4)
        XCTAssertEqual(
            endedIds,
            [UIBackgroundTaskIdentifier(rawValue: 101), UIBackgroundTaskIdentifier(rawValue: 202)]
        )

        // Flush E (gen 5) starts, confirming D released backgroundFlushTask.
        store.flushInFlightRefreshForBackground()
        await fulfillment(of: [startedExpectations[4]], timeout: 2.0)
        continuations[4].resume()
        await fulfillment(of: [finishedExpectations[5]!], timeout: 2.0)
        XCTAssertEqual(waitCalls, 5)
        XCTAssertEqual(
            endedIds,
            [
                UIBackgroundTaskIdentifier(rawValue: 101),
                UIBackgroundTaskIdentifier(rawValue: 202),
                UIBackgroundTaskIdentifier(rawValue: 303),
            ]
        )

        store.onForeground()
        XCTAssertTrue(store.hasActiveStreamTaskForTest)
        await store.shutdown()
        XCTAssertFalse(store.hasActiveStreamTaskForTest)
    }

    func testShutdownBlockingReleasesBackgroundTaskAfterControllerReturns() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: tempDir.path))

        var continuation: CheckedContinuation<Void, Never>?
        var beginCalls = 0
        var endedIds: [UIBackgroundTaskIdentifier] = []
        let started = expectation(description: "background flush started")
        let finished = expectation(description: "orphaned background flush finished")

        store.waitForInFlightRefreshOverride = {
            await withCheckedContinuation { cont in
                continuation = cont
                started.fulfill()
            }
        }
        store.beginBackgroundTaskOverride = { _, _ in
            beginCalls += 1
            return UIBackgroundTaskIdentifier(rawValue: 707)
        }
        store.endBackgroundTaskOverride = { id in
            endedIds.append(id)
        }
        store.onBackgroundFlushFinishedForTest = { _ in
            finished.fulfill()
        }

        store.flushInFlightRefreshForBackground()
        await fulfillment(of: [started], timeout: 2.0)
        XCTAssertTrue(endedIds.isEmpty)

        var endedDuringControllerShutdown: [UIBackgroundTaskIdentifier]?
        store.shutdownBlockingOverride = {
            endedDuringControllerShutdown = endedIds
        }
        store.shutdownBlocking()

        XCTAssertEqual(endedDuringControllerShutdown, [])
        XCTAssertEqual(endedIds, [UIBackgroundTaskIdentifier(rawValue: 707)])
        XCTAssertFalse(store.hasActiveStreamTaskForTest)

        // Directly tests `!isShuttingDown` after shutdownBlocking() returns.
        store.flushInFlightRefreshForBackground()
        XCTAssertEqual(beginCalls, 1)

        continuation?.resume()
        await fulfillment(of: [finished], timeout: 2.0)
        XCTAssertEqual(endedIds, [UIBackgroundTaskIdentifier(rawValue: 707)])

        await store.shutdown()
    }

    func testAsyncShutdownBlocksReentrancyAndHonorsExpirationWhileHoldingAssertion() async throws {
        // Part 1: re-entrant flush suppressed, orphaned flush defer ignored, valid expiration honored during await.
        let dir1 = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir1) }
        let store1 = try HubStore(config: defaultAppleHubConfig(dataDir: dir1.path))

        var flushCont: CheckedContinuation<Void, Never>?
        var shutdownCont: CheckedContinuation<Void, Never>?
        var expirations: [@Sendable () -> Void] = []
        var beginIds: [UIBackgroundTaskIdentifier] = [
            UIBackgroundTaskIdentifier(rawValue: 101),
            UIBackgroundTaskIdentifier(rawValue: 999),
        ]
        var endedIds: [UIBackgroundTaskIdentifier] = []
        let flushStarted = expectation(description: "flush 1 started")
        let flushFinished = expectation(description: "flush 1 defer finished")
        let shutdownEntered = expectation(description: "async shutdown 1 entered override")

        store1.waitForInFlightRefreshOverride = {
            await withCheckedContinuation { cont in
                flushCont = cont
                flushStarted.fulfill()
            }
        }
        store1.beginBackgroundTaskOverride = { _, expiration in
            expirations.append(expiration)
            return beginIds.removeFirst()
        }
        store1.endBackgroundTaskOverride = { id in
            endedIds.append(id)
        }
        store1.onBackgroundFlushFinishedForTest = { _ in
            flushFinished.fulfill()
        }

        store1.flushInFlightRefreshForBackground()
        await fulfillment(of: [flushStarted], timeout: 2.0)
        XCTAssertTrue(endedIds.isEmpty)

        store1.shutdownOverride = {
            await withCheckedContinuation { cont in
                shutdownCont = cont
                shutdownEntered.fulfill()
            }
        }
        let shutdownTask = Task { @MainActor in
            await store1.shutdown()
        }
        await fulfillment(of: [shutdownEntered], timeout: 2.0)
        XCTAssertTrue(endedIds.isEmpty)
        XCTAssertFalse(store1.hasActiveStreamTaskForTest)

        // Re-entrant flush call during suspended shutdown() must be rejected.
        store1.flushInFlightRefreshForBackground()
        XCTAssertEqual(expirations.count, 1)
        XCTAssertTrue(endedIds.isEmpty)

        // Orphaned flush defer must NOT release assertion 101 while shutdown() is still running.
        flushCont?.resume()
        await fulfillment(of: [flushFinished], timeout: 2.0)
        XCTAssertTrue(endedIds.isEmpty)

        // Valid expiration for held assertion 101 during suspended shutdown() must end it immediately.
        expirations[0]()
        XCTAssertEqual(endedIds, [UIBackgroundTaskIdentifier(rawValue: 101)])

        // Directly tests `!isShuttingDown` after assertion 101 is released while shutdown() is still suspended.
        store1.flushInFlightRefreshForBackground()
        XCTAssertEqual(expirations.count, 1)

        // Resuming shutdown() must not double-end assertion 101.
        shutdownCont?.resume()
        await shutdownTask.value
        XCTAssertEqual(endedIds, [UIBackgroundTaskIdentifier(rawValue: 101)])

        store1.shutdownOverride = nil
        await store1.shutdown()

        // Part 2: without expiration, assertion is released strictly AFTER controller shutdown returns,
        // and any post-shutdown stale expiration is a no-op.
        let dir2 = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir2) }
        let store2 = try HubStore(config: defaultAppleHubConfig(dataDir: dir2.path))

        var flush2Cont: CheckedContinuation<Void, Never>?
        var shutdown2Cont: CheckedContinuation<Void, Never>?
        var exp2: (@Sendable () -> Void)?
        var ended2: [UIBackgroundTaskIdentifier] = []
        var endedDuringShutdown: [UIBackgroundTaskIdentifier]?
        let flush2Started = expectation(description: "flush 2 started")
        let flush2Finished = expectation(description: "flush 2 defer finished")
        let shutdown2Entered = expectation(description: "async shutdown 2 entered override")

        store2.waitForInFlightRefreshOverride = {
            await withCheckedContinuation { cont in
                flush2Cont = cont
                flush2Started.fulfill()
            }
        }
        store2.beginBackgroundTaskOverride = { _, expiration in
            exp2 = expiration
            return UIBackgroundTaskIdentifier(rawValue: 202)
        }
        store2.endBackgroundTaskOverride = { id in
            ended2.append(id)
        }
        store2.onBackgroundFlushFinishedForTest = { _ in
            flush2Finished.fulfill()
        }

        store2.flushInFlightRefreshForBackground()
        await fulfillment(of: [flush2Started], timeout: 2.0)

        store2.shutdownOverride = {
            endedDuringShutdown = ended2
            await withCheckedContinuation { cont in
                shutdown2Cont = cont
                shutdown2Entered.fulfill()
            }
        }
        let shutdownTask2 = Task { @MainActor in
            await store2.shutdown()
        }
        await fulfillment(of: [shutdown2Entered], timeout: 2.0)
        XCTAssertEqual(endedDuringShutdown, [])
        XCTAssertTrue(ended2.isEmpty)

        shutdown2Cont?.resume()
        await shutdownTask2.value
        XCTAssertEqual(ended2, [UIBackgroundTaskIdentifier(rawValue: 202)])

        // Stale expiration after shutdown() returned must be a no-op.
        exp2?()
        XCTAssertEqual(ended2, [UIBackgroundTaskIdentifier(rawValue: 202)])

        flush2Cont?.resume()
        await fulfillment(of: [flush2Finished], timeout: 2.0)
        XCTAssertEqual(ended2, [UIBackgroundTaskIdentifier(rawValue: 202)])

        store2.shutdownOverride = nil
        await store2.shutdown()
    }

    func testPrivacyAndSupportURLsAreCanonicalAndPassExternalURLValidator() throws {
        XCTAssertEqual(HubStore.privacyPolicyURL, "https://hub.anycreative.tech/privacy")
        XCTAssertEqual(HubStore.supportURL, "https://hub.anycreative.tech/support")
        XCTAssertEqual(
            try checkAppleExternalUrl(url: HubStore.privacyPolicyURL),
            "https://hub.anycreative.tech/privacy"
        )
        XCTAssertEqual(
            try checkAppleExternalUrl(url: HubStore.supportURL),
            "https://hub.anycreative.tech/support"
        )
        XCTAssertEqual(
            try checkAppleExternalUrl(url: HubStore.contactURL),
            "https://anycreative.tech/contact"
        )
    }

    func testDeleteAccountHandlesErrorLoggedOutPushRaceAndLocalWipeFailure() async throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: dir.path))
        // Let the Rust controller's initial `.loggedOut` state callback settle first.
        try await Task.sleep(nanoseconds: 50_000_000)
        var loggedIn = store.hostState
        loggedIn.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        loggedIn.snapshot.connection = .connected
        loggedIn.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        store.applyHostState(loggedIn)
        store.showDeleteAccount = true
        store.showSelfProfile = true

        // 1. Server failure while still logged in keeps sheets open and surfaces error inline.
        store.deleteAccountOverride = {
            throw AppleFfiError.Rpc(message: "hub: temporary delete failure")
        }
        store.deleteAccount()
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertTrue(store.showDeleteAccount)
        XCTAssertTrue(store.showSelfProfile)
        XCTAssertFalse(store.isDeletingAccount)
        XCTAssertTrue(store.deleteAccountError?.contains("temporary delete failure") == true)

        // 2. Success where Rust pushes `.loggedOut` BEFORE deleteAccount() reply returns:
        //    completion notice must NOT be dropped by authSessionGen bump.
        var loggedOut = loggedIn
        loggedOut.auth = AppleAuthView(status: .loggedOut, attemptId: 1, error: nil)
        loggedOut.snapshot.me = nil
        store.deleteAccountOverride = {
            store.applyHostState(loggedOut)
        }
        store.deleteAccount()
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertFalse(store.showDeleteAccount)
        XCTAssertFalse(store.showSelfProfile)
        XCTAssertFalse(store.isDeletingAccount)
        XCTAssertNil(store.deleteAccountError)
        XCTAssertEqual(store.notice?.tone, .info)
        XCTAssertEqual(
            store.notice?.text,
            loc("Your Chronista Hub account and data have been deleted (your shared Creo ID remains).")
        )

        // 3. Server succeeded & logged out, but local wipe threw Storage error:
        //    sheet closes and error notice is surfaced outside the sheet.
        store.applyHostState(loggedIn)
        store.showDeleteAccount = true
        store.showSelfProfile = true
        store.deleteAccountOverride = {
            store.applyHostState(loggedOut)
            throw AppleFfiError.Storage(
                message: "account deleted on server, but failed to clear local files: cursors.json"
            )
        }
        store.deleteAccount()
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertFalse(store.showDeleteAccount)
        XCTAssertFalse(store.showSelfProfile)
        XCTAssertNil(store.deleteAccountError)
        XCTAssertEqual(store.notice?.tone, .error)
        XCTAssertTrue(store.notice?.text.contains("cursors.json") == true)

        // 4. Local wipe threw Storage error BEFORE `.loggedOut` push arrived:
        //    sheets close immediately and error notice survives the delayed `.loggedOut` push.
        store.applyHostState(loggedIn)
        store.showDeleteAccount = true
        store.showSelfProfile = true
        store.deleteAccountOverride = {
            throw AppleFfiError.Storage(
                message: "account deleted on server, but failed to clear local files: cursors.json"
            )
        }
        store.deleteAccount()
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertFalse(store.showDeleteAccount)
        XCTAssertFalse(store.showSelfProfile)
        XCTAssertNil(store.deleteAccountError)
        XCTAssertEqual(store.notice?.tone, .error)
        XCTAssertTrue(store.notice?.text.contains("cursors.json") == true)
        store.applyHostState(loggedOut)
        XCTAssertFalse(store.showDeleteAccount)
        XCTAssertNil(store.deleteAccountError)
        XCTAssertEqual(store.notice?.tone, .error)
        XCTAssertTrue(store.notice?.text.contains("cursors.json") == true)
        await store.shutdown()
    }

    func testTermsGateOnboardingAndModerationReportBlockFlows() async throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: dir.path))
        try await Task.sleep(nanoseconds: 50_000_000)

        var state = store.hostState
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        state.snapshot.connection = .connected

        // 1. Legacy server without requiredTermsVersion does NOT trigger gate.
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
        store.applyHostState(state)
        XCTAssertFalse(store.needsTermsAgreement)

        // 2. Matching termsVersion passes gate; mismatched triggers gate.
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: "2027-01-01T00:00:00Z",
            termsVersion: "1.0",
            requiredTermsVersion: "1.0"
        )
        store.applyHostState(state)
        XCTAssertFalse(store.needsTermsAgreement)

        state.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: nil,
            displayName: nil,
            canonicalPath: nil,
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: "1.0"
        )
        store.applyHostState(state)
        XCTAssertTrue(store.needsHandleOnboarding)
        XCTAssertTrue(store.needsTermsAgreement)

        // 3. claimInitialHandle refuses without termsAcceptedDraft, then accepts BEFORE claim.
        var calls: [String] = []
        store.acceptTermsOverride = { ver in calls.append("accept:\(ver ?? "nil")") }
        store.claimInitialHandleOverride = { h in calls.append("claim:\(h)") }
        store.handleDraft = "mako-test"
        store.termsAcceptedDraft = false
        store.claimInitialHandle()
        try await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertEqual(calls, [])
        XCTAssertEqual(store.notice?.tone, .error)

        store.termsAcceptedDraft = true
        store.claimInitialHandle()
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertEqual(calls, ["accept:1.0", "claim:mako-test"])

        // 4. acceptTerms() standalone calls override with requiredTermsVersion.
        calls.removeAll()
        store.termsAcceptedDraft = true
        store.acceptTerms()
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertEqual(calls, ["accept:1.0"])

        // 5. Reporting hides message immediately and offers blocking human sender.
        state.snapshot.me = AppleMeProfile(
            usrId: "usr_mako",
            handle: "mako",
            displayName: "Mako",
            canonicalPath: "/@mako",
            creoSub: "sub_mako",
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: "2027-01-01T00:00:00Z",
            termsVersion: "1.0",
            requiredTermsVersion: "1.0"
        )
        let msgBob = AppleRoomMessage(
            msgId: "msg_bob",
            roomId: "rm_1",
            seq: 1,
            senderKind: .human,
            senderId: "usr_bob",
            body: "bad",
            target: nil,
            deleted: false,
            createdAt: "2027-01-01T00:00:00Z",
            deletedAt: nil,
            senderHandle: "bob"
        )
        let msgCarol = AppleRoomMessage(
            msgId: "msg_carol",
            roomId: "rm_1",
            seq: 2,
            senderKind: .human,
            senderId: "usr_carol",
            body: "hello",
            target: nil,
            deleted: false,
            createdAt: "2027-01-01T00:00:01Z",
            deletedAt: nil,
            senderHandle: "carol"
        )
        let activeRoom = AppleActiveRoom(
            roomId: "rm_1",
            messages: [msgBob, msgCarol],
            lastSeq: 2,
            readSeq: 2,
            subscribed: true
        )
        state.snapshot.activeRoom = activeRoom
        state.snapshot.blockedUsers = [
            AppleBlockedUser(usrId: "usr_carol", handle: "carol", displayName: "Carol", createdAt: "t")
        ]
        store.applyHostState(state)
        XCTAssertEqual(store.visibleMessages(for: activeRoom).map(\.msgId), ["msg_bob"])

        store.reportMessageOverride = { roomId, msgId, reason, _ in
            calls.append("report:\(roomId):\(msgId):\(reason)")
            return AppleReportReceipt(reportId: "rpt_1", status: "open", createdAt: "t", duplicate: false)
        }
        let callsBefore = calls.count
        store.openReportMessage(msgBob, senderLabel: "@bob")
        store.reportDetailDraft = String(repeating: "あ", count: 1001)
        store.submitReport()
        XCTAssertEqual(store.notice?.tone, .error)
        XCTAssertEqual(store.notice?.text, loc("Please keep details within 1,000 characters."))
        XCTAssertEqual(calls.count, callsBefore)
        store.reportDetailDraft = ""
        store.submitReport()
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertEqual(store.visibleMessages(for: activeRoom), [])
        XCTAssertNil(store.reportTarget)
        XCTAssertNil(store.postReportBlockCandidate)
        store.consumePendingPostReportBlockCandidate()
        XCTAssertEqual(store.postReportBlockCandidate?.usrId, "usr_bob")

        store.blockUserOverride = { usr in calls.append("block:\(usr)") }
        store.unblockUserOverride = { usr in calls.append("unblock:\(usr)") }
        store.blockUser(usrId: "usr_bob", label: "@bob")
        store.unblockUser(usrId: "usr_carol")
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertTrue(calls.contains("block:usr_bob"))
        XCTAssertTrue(calls.contains("unblock:usr_carol"))
        await store.shutdown()
    }

    func testMessageSendGuardsDuplicatesPreservesNewDraftRestoresOnFailureAndTracksPerRoom() async throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        var cfg = defaultAppleHubConfig(dataDir: dir.path)
        cfg.unisonEndpoint = "127.0.0.1:1"
        cfg.insecureLocalTls = true
        let store = try HubStore(config: cfg)
        // Drain initial LoggedOut push emitted asynchronously by AppleHubActor on startup.
        try await Task.sleep(nanoseconds: 80_000_000)

        func makeState(roomId: String) -> AppleHostState {
            var s = store.hostState
            s.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
            s.snapshot.activeRoom = AppleActiveRoom(
                roomId: roomId,
                messages: [],
                lastSeq: 0,
                readSeq: 0,
                subscribed: true
            )
            return s
        }

        store.applyHostState(makeState(roomId: "rm_1"))
        var sentBodies: [String] = []
        var continuation: CheckedContinuation<Void, Error>?
        store.sendMessageOverride = { _, body, _ in
            sentBodies.append(body)
            try await withCheckedThrowingContinuation { cont in
                continuation = cont
            }
        }

        store.messageDraft = "first"
        store.sendCurrentMessage()
        store.sendCurrentMessage()
        XCTAssertTrue(store.isSendingMessage)
        XCTAssertEqual(store.messageDraft, "")

        // User types a new draft while the first send is in flight.
        store.messageDraft = "second-draft"
        try await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertEqual(sentBodies, ["first"], "duplicate send must be ignored while in flight")
        continuation?.resume()
        continuation = nil
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertFalse(store.isSendingMessage)
        XCTAssertEqual(store.messageDraft, "second-draft", "new draft typed during send must survive success")

        // Switch room and verify per-room draft isolation.
        store.applyHostState(makeState(roomId: "rm_2"))
        XCTAssertEqual(store.messageDraft, "")
        store.messageDraft = "draft-in-rm2"
        store.applyHostState(makeState(roomId: "rm_1"))
        XCTAssertEqual(store.messageDraft, "second-draft")

        // Failed send restores raw draft when composer is still empty.
        store.sendMessageOverride = { _, _, _ in
            throw AppleFfiError.Rpc(message: "transport: offline")
        }
        store.messageDraft = "retry-me"
        store.sendCurrentMessage()
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertEqual(store.messageDraft, "retry-me")
        XCTAssertEqual(store.notice?.tone, .error)
        XCTAssertEqual(
            store.notice?.text,
            loc("Couldn't connect to the server. Please check your network and try again.")
        )

        // Verify stale send failure after logout does not resurrect drafts.
        var lateFailCont: CheckedContinuation<Void, Error>?
        store.sendMessageOverride = { _, _, _ in
            try await withCheckedThrowingContinuation { cont in
                lateFailCont = cont
            }
        }
        store.messageDraft = "ghost-after-logout"
        store.sendCurrentMessage()
        try await Task.sleep(nanoseconds: 30_000_000)
        var loggedOut = store.hostState
        loggedOut.auth = AppleAuthView(status: .loggedOut, attemptId: 2, error: nil)
        loggedOut.snapshot.activeRoom = nil
        store.applyHostState(loggedOut)
        lateFailCont?.resume(throwing: AppleFfiError.Rpc(message: "transport: offline"))
        lateFailCont = nil
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertEqual(store.messageDraft, "")
        store.applyHostState(makeState(roomId: "rm_1"))
        XCTAssertEqual(store.messageDraft, "", "stale failure after logout must not resurrect draft")

        // Verify markRead is suppressed while hidden/machine-detail is shown and retries after failure.
        var markCalls: [(String, UInt64)] = []
        var failMark = true
        store.markReadOverride = { r, s in
            markCalls.append((r, s))
            if failMark {
                failMark = false
                throw AppleFfiError.Rpc(message: "transport: offline")
            }
        }
        store.setSceneActive(false)
        var unreadState = makeState(roomId: "rm_mark")
        unreadState.snapshot.activeRoom = AppleActiveRoom(
            roomId: "rm_mark",
            messages: [
                AppleRoomMessage(
                    msgId: "m1",
                    roomId: "rm_mark",
                    seq: 5,
                    senderKind: .human,
                    senderId: "usr_bob",
                    body: "hi",
                    target: nil,
                    deleted: false,
                    createdAt: "t",
                    deletedAt: nil,
                    senderHandle: "bob"
                )
            ],
            lastSeq: 5,
            readSeq: 0,
            subscribed: true
        )
        store.applyHostState(unreadState)
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertTrue(markCalls.isEmpty, "hidden scene must not advance markRead")

        // Room detail sheet and post-report block alert must also suppress markRead.
        store.showRoomDetail = true
        store.setSceneActive(true)
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertTrue(markCalls.isEmpty, "room detail sheet must suppress markRead")
        store.postReportBlockCandidate = BlockCandidate(usrId: "usr_bob", label: "@bob")
        store.showRoomDetail = false
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertTrue(markCalls.isEmpty, "post-report block alert must suppress markRead")
        store.pendingDeleteMessage = unreadState.snapshot.activeRoom?.messages.first
        store.postReportBlockCandidate = nil
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertTrue(markCalls.isEmpty, "pending delete confirmation must suppress markRead")

        // Modal-to-modal transition (profile dismiss -> report sheet) must keep markRead suppressed.
        store.activeOtherProfile = AppleHumanEntry(
            id: "usr_bob",
            owner: "usr_bob",
            visibility: .public,
            audience: nil,
            liveness: .connected,
            graceUntil: nil,
            updatedAt: 1,
            app: nil,
            statusText: nil,
            handle: "bob",
            displayName: nil
        )
        store.pendingDeleteMessage = nil
        store.openReportUser(usrId: "usr_bob", label: "@bob", afterDismissingProfile: true)
        try await Task.sleep(nanoseconds: 60_000_000)
        XCTAssertTrue(markCalls.isEmpty, "modal-to-modal pending transition must suppress markRead")
        store.consumePendingReportTargetAfterProfileDismiss()
        store.reportTarget = nil

        // Inline sidebar cards (e.g. activeOrgManage) and a stale activeMachineId must not stall markRead.
        store.activeOrgManage = "org_1"
        store.activeMachineId = "mc_gone"
        try await Task.sleep(nanoseconds: 80_000_000)
        XCTAssertEqual(markCalls.count, 1, "clearing modal gates attempts markRead even with inline sidebar card or stale activeMachineId")
        store.activeOrgManage = nil
        store.activeMachineId = nil
        // State pushes during backoff must NOT bypass the retry timer.
        store.applyHostState(unreadState)
        store.applyHostState(unreadState)
        try await Task.sleep(nanoseconds: 200_000_000)
        XCTAssertEqual(markCalls.count, 1, "state pushes during backoff must not bypass retry timer")
        try await Task.sleep(nanoseconds: 1_600_000_000)
        XCTAssertEqual(markCalls.count, 2, "failed markRead retries after backoff delay elapses")

        // Sole independent room leave warning helper.
        let indRoom = AppleRoom(roomId: "rm_1", name: "Solo", orgUser: nil, createdBy: "u", createdAt: "t", kind: "standard")
        let orgRoom = AppleRoom(roomId: "rm_2", name: "Team", orgUser: "org_1", createdBy: "u", createdAt: "t", kind: "standard")
        let oneMember = AppleRoomDetail(
            room: indRoom,
            members: [AppleMember(memberUser: "u", role: "owner", joinedAt: "t", memberHandle: "me")],
            machines: [],
            machineHandles: [:],
            invites: []
        )
        let twoMembers = AppleRoomDetail(
            room: indRoom,
            members: [
                AppleMember(memberUser: "u", role: "owner", joinedAt: "t", memberHandle: "me"),
                AppleMember(memberUser: "u2", role: "member", joinedAt: "t", memberHandle: "bob"),
            ],
            machines: [],
            machineHandles: [:],
            invites: []
        )
        XCTAssertFalse(HubStore.isSoleIndependentRoom(room: indRoom, detail: nil))
        XCTAssertTrue(HubStore.isSoleIndependentRoom(room: indRoom, detail: oneMember))
        XCTAssertFalse(HubStore.isSoleIndependentRoom(room: indRoom, detail: twoMembers))
        XCTAssertFalse(HubStore.isSoleIndependentRoom(room: orgRoom, detail: oneMember))

        await store.shutdown()
    }

    func testKeychainTokenStoreMigratesLegacyFileAndExcludesBackup() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        HubDataDirectoryProtection.protectDirectory(at: dir)
        let values = try dir.resourceValues(forKeys: [.isExcludedFromBackupKey])
        XCTAssertEqual(values.isExcludedFromBackup, true)

        let legacyURL = dir.appendingPathComponent("tokens.json")
        let legacyPayload = #"{"access_token":"legacy-at","refresh_token":"legacy-rt","token_type":"Bearer"}"#
        try legacyPayload.write(to: legacyURL, atomically: true, encoding: .utf8)

        let svc = "tech.anycreative.hub.tests.\(UUID().uuidString)"
        let store = KeychainTokenStore(service: svc, account: "test", legacyTokensFileURL: legacyURL)
        defer { try? store.clearTokens() }

        let loaded = try store.loadTokensJson()
        XCTAssertEqual(loaded, legacyPayload)
        XCTAssertFalse(FileManager.default.fileExists(atPath: legacyURL.path), "legacy plaintext file must be removed after Keychain migration")

        let updated = #"{"access_token":"new-at","refresh_token":"new-rt","token_type":"Bearer"}"#
        try store.saveTokensJson(json: updated)
        XCTAssertEqual(try store.loadTokensJson(), updated)

        try store.clearTokens()
        XCTAssertNil(try store.loadTokensJson())

        // Even if a stale legacy file reappears after logout/migration, it must not be re-imported and must be cleaned up.
        try legacyPayload.write(to: legacyURL, atomically: true, encoding: .utf8)
        XCTAssertNil(try store.loadTokensJson())
        XCTAssertFalse(FileManager.default.fileExists(atPath: legacyURL.path), "stray legacy file must be deleted on post-logout load")
    }
}

private extension AppleHostState {
    mutating func hostStateRoomDetailForTest(room: AppleRoom, members: [AppleMember]) {
        self.activeRoomDetail = AppleRoomDetail(
            room: room,
            members: members,
            machines: [],
            machineHandles: [:],
            invites: []
        )
    }
}
