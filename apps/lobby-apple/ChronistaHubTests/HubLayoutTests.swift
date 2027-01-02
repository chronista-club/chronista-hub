// Action: mem_1CiW4meQG11hKzDyVMjumu
import CreoUI
import SwiftUI
import XCTest
@testable import ChronistaHub

@MainActor
final class HubLayoutTests: XCTestCase {
    private func loc(_ key: String) -> String {
        Bundle.main.localizedString(forKey: key, value: key, table: nil)
    }

    func testStatusDotDescribesVisibilitySeparatelyFromConnection() {
        XCTAssertEqual(PresenceDotView(state: .connected, visibility: nil).accessibilityText, loc("Presence off"))
        XCTAssertEqual(PresenceDotView(state: .offline, visibility: nil).accessibilityText, loc("Presence off"))
        XCTAssertEqual(
            PresenceDotView(state: .connected, visibility: .private).accessibilityText,
            String(format: loc("%@, %@"), loc("Private"), loc("Connected"))
        )
        XCTAssertEqual(
            PresenceDotView(state: .grace, visibility: .shared).accessibilityText,
            String(format: loc("%@, %@"), loc("Shared"), loc("Grace period"))
        )
        XCTAssertEqual(
            PresenceDotView(state: .offline, visibility: .public).accessibilityText,
            String(format: loc("%@, %@"), loc("Public"), loc("Disconnected"))
        )
    }

    func testStatusDotKeepsRoomForRingAcrossConnectionAndVisibilityStates() {
        for visibility: AppleVisibility? in [nil, .private, .shared, .public] {
            for state: PresenceDotState in [.connected, .grace, .offline] {
                let controller = UIHostingController(rootView:
                    PresenceDotView(state: state, visibility: visibility).creoTheme(.oldschoolDark)
                )
                let size = controller.sizeThatFits(in: CGSize(width: 100, height: 100))
                XCTAssertEqual(size.width, 20, accuracy: 0.5)
                XCTAssertEqual(size.height, 20, accuracy: 0.5)
            }
        }
    }

    func testLoginFitsShortViewportWithAccessibilityText() async throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: directory.path))
        let controller = UIHostingController(rootView:
            LoginView(store: store)
                .environment(\.sizeCategory, .accessibilityExtraExtraExtraLarge)
                .creoTheme(.oldschoolDark)
        )
        let viewport = CGSize(width: 320, height: 240)
        let fitted = controller.sizeThatFits(in: viewport)
        XCTAssertLessThanOrEqual(fitted.width, viewport.width + 1)
        XCTAssertLessThanOrEqual(fitted.height, viewport.height + 1,
            "Login must scroll within a short viewport rather than pushing controls offscreen")
        await store.shutdown()
    }

    func testDownEdgeHidesOnlyWhileACompactChatIsOpen() {
        // iPhone のチャット中は入力欄・キーボードが下端に来るので畳む (HIG)
        XCTAssertFalse(RootView.showsDownEdge(isLoggedIn: true, usesWideLayout: false, hasActiveRoom: true))
        // ロビー一覧・ログイン・wide 表示では出す
        XCTAssertTrue(RootView.showsDownEdge(isLoggedIn: true, usesWideLayout: false, hasActiveRoom: false))
        XCTAssertTrue(RootView.showsDownEdge(isLoggedIn: false, usesWideLayout: false, hasActiveRoom: false))
        XCTAssertTrue(RootView.showsDownEdge(isLoggedIn: false, usesWideLayout: false, hasActiveRoom: true))
        XCTAssertTrue(RootView.showsDownEdge(isLoggedIn: true, usesWideLayout: true, hasActiveRoom: true))
    }

    func testThemeTriggerKeepsTheMinimumTapTarget() async throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: directory.path))
        let controller = UIHostingController(rootView:
            HubThemeMenu(store: store)
                .creoTheme(.oldschoolDark)
        )
        let size = controller.sizeThatFits(in: CGSize(width: 400, height: 200))
        XCTAssertGreaterThanOrEqual(size.height, CreoUITokens.layoutTargetTap - 0.5)
        XCTAssertGreaterThanOrEqual(size.width, CreoUITokens.layoutTargetTap - 0.5)
        await store.shutdown()
    }

    func testSidebarSectionsUseApprovedIconsAndExistInSFSymbols() {
        XCTAssertEqual(
            SidebarSection.allCases,
            [.people, .machines, .fields, .channels, .organizations]
        )
        XCTAssertEqual(SidebarSection.people.systemImage, "person.2")
        XCTAssertEqual(SidebarSection.machines.systemImage, "cpu")
        XCTAssertEqual(SidebarSection.fields.systemImage, "cube.transparent")
        XCTAssertEqual(SidebarSection.channels.systemImage, "bubble.left")
        XCTAssertEqual(SidebarSection.organizations.systemImage, "person.2.circle")

        for section in SidebarSection.allCases {
            XCTAssertNotNil(
                UIImage(systemName: section.systemImage),
                "SF Symbol '\(section.systemImage)' must exist on iOS runtime"
            )
        }
        XCTAssertEqual(
            SidebarSection.visibleSections(fieldsEnabled: false),
            [.people, .machines, .channels, .organizations]
        )
        XCTAssertEqual(
            SidebarSection.visibleSections(fieldsEnabled: true),
            [.people, .machines, .fields, .channels, .organizations]
        )
    }

    func testSidebarViewHidesFieldsByDefaultAndRendersWhenEnabled() async throws {
        let dirOff = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        let dirOn = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer {
            try? FileManager.default.removeItem(at: dirOff)
            try? FileManager.default.removeItem(at: dirOn)
        }

        func measureIntrinsicSidebar(_ store: HubStore) -> CGSize {
            let controller = UIHostingController(rootView:
                SidebarView(store: store, scrollable: false).creoTheme(.oldschoolDark)
            )
            return controller.sizeThatFits(in: CGSize(width: 320, height: 4000))
        }

        let sampleFields: [AppleFieldRecord] = [
            AppleFieldRecord(
                fieldId: "fld_1",
                ownerUser: "usr_mako",
                ownerHandle: "mako",
                slug: "studio",
                canonicalAddress: "@mako~studio",
                title: "Mako Studio",
                description: nil,
                visibility: .public,
                roomId: nil,
                liveness: .connected,
                graceUntil: nil,
                occupancy: 8,
                performer: "DJ Mako",
                createdBy: "usr_mako",
                createdAt: "2026-12-30T00:00:00Z",
                updatedAt: "2026-12-30T00:00:00Z",
                audience: nil,
                performerUsers: nil
            ),
            AppleFieldRecord(
                fieldId: "fld_2",
                ownerUser: "usr_mako",
                ownerHandle: "mako",
                slug: "afterhours",
                canonicalAddress: "@mako~afterhours",
                title: "Afterhours Lounge",
                description: nil,
                visibility: .private,
                roomId: nil,
                liveness: .offline,
                graceUntil: nil,
                occupancy: nil,
                performer: nil,
                createdBy: "usr_mako",
                createdAt: "2026-12-30T00:00:00Z",
                updatedAt: "2026-12-30T00:00:00Z",
                audience: nil,
                performerUsers: nil
            ),
        ]
        let sampleMe = AppleMeProfile(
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

        let storeOff = try HubStore(config: defaultAppleHubConfig(dataDir: dirOff.path))
        XCTAssertFalse(storeOff.isFieldsUiEnabled)
        XCTAssertEqual(storeOff.visibleSidebarSections, [.people, .machines, .channels, .organizations])
        var offState = storeOff.hostState
        offState.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        offState.snapshot.me = sampleMe
        storeOff.applyHostState(offState)
        let offEmptySize = measureIntrinsicSidebar(storeOff)
        XCTAssertLessThanOrEqual(offEmptySize.width, 321)

        // Populating fieldRecords + toggling showNewField must NOT render anything when fieldsUiEnabled == false
        offState.snapshot.fieldRecords = sampleFields
        storeOff.applyHostState(offState)
        storeOff.showNewField = true
        let offPopulatedSize = measureIntrinsicSidebar(storeOff)
        XCTAssertEqual(
            offPopulatedSize.height,
            offEmptySize.height,
            accuracy: 0.5,
            "Fields section, + Field form, and field rows must not render when fieldsUiEnabled is false"
        )

        var cfgOn = defaultAppleHubConfig(dataDir: dirOn.path)
        cfgOn.fieldsUiEnabled = true
        let storeOn = try HubStore(config: cfgOn)
        XCTAssertTrue(storeOn.isFieldsUiEnabled)
        XCTAssertEqual(storeOn.visibleSidebarSections, [.people, .machines, .fields, .channels, .organizations])
        var onState = storeOn.hostState
        onState.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        onState.snapshot.me = sampleMe
        storeOn.applyHostState(onState)
        let onEmptySize = measureIntrinsicSidebar(storeOn)
        XCTAssertLessThanOrEqual(onEmptySize.width, 321)
        XCTAssertGreaterThan(
            onEmptySize.height,
            offEmptySize.height + 25,
            "Enabling fieldsUiEnabled must render the Fields section header and empty state"
        )

        onState.snapshot.fieldRecords = sampleFields
        storeOn.applyHostState(onState)
        storeOn.showNewField = true
        let onPopulatedSize = measureIntrinsicSidebar(storeOn)
        XCTAssertGreaterThan(
            onPopulatedSize.height,
            onEmptySize.height + 80,
            "Enabling fieldsUiEnabled must render populated Field rows and the + Field creation card"
        )

        await storeOff.shutdown()
        await storeOn.shutdown()
    }

    func testBrandIconAndHeaderStatusPillMeetMinimumTapTargetAndFitNarrowHeader() async throws {
        let iconController = UIHostingController(rootView:
            HubBrandIconView().creoTheme(.oldschoolDark)
        )
        let iconSize = iconController.sizeThatFits(in: CGSize(width: 100, height: 100))
        XCTAssertEqual(iconSize.width, 28, accuracy: 0.5)
        XCTAssertEqual(iconSize.height, 28, accuracy: 0.5)

        let heroIconController = UIHostingController(rootView:
            HubBrandIconView(size: 64).creoTheme(.oldschoolLight)
        )
        let heroIconSize = heroIconController.sizeThatFits(in: CGSize(width: 120, height: 120))
        XCTAssertEqual(heroIconSize.width, 64, accuracy: 0.5)
        XCTAssertEqual(heroIconSize.height, 64, accuracy: 0.5)

        let lockupController = UIHostingController(rootView:
            HubBrandLockupView().creoTheme(.oldschoolDark)
        )
        let lockupSize = lockupController.sizeThatFits(in: CGSize(width: 160, height: 60))
        XCTAssertGreaterThan(lockupSize.width, 55)
        XCTAssertLessThan(lockupSize.width, 100)
        XCTAssertEqual(lockupSize.height, 28, accuracy: 2.0)

        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: directory.path))

        // Step 1 LoginView fits cleanly at 320pt narrow width
        let loginController = UIHostingController(rootView:
            LoginView(store: store).creoTheme(.oldschoolDark)
        )
        let loginSize = loginController.sizeThatFits(in: CGSize(width: 320, height: 640))
        XCTAssertLessThanOrEqual(loginSize.width, 321, "LoginView must fit within 320pt compact width")

        var state = store.hostState
        state.auth = AppleAuthView(status: .loggedIn, attemptId: 1, error: nil)
        state.snapshot.connection = .connected
        state.snapshot.me = AppleMeProfile(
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
        store.applyHostState(state)

        // Step 2 OnboardingHandleView fits cleanly at 320pt narrow width
        let onboardingController = UIHostingController(rootView:
            OnboardingHandleView(store: store).creoTheme(.oldschoolDark)
        )
        let onboardingSize = onboardingController.sizeThatFits(in: CGSize(width: 320, height: 640))
        XCTAssertLessThanOrEqual(onboardingSize.width, 321, "OnboardingHandleView must fit within 320pt compact width")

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
        state.snapshot.myPresence = AppleDesiredPresence(
            statusText: "とても長い一言ステータスを入力しても320pt幅のヘッダからはみ出さずに省略されることを確認するテスト",
            app: nil,
            visibility: .shared,
            audience: AppleAudience(users: [], machines: [], groups: [])
        )
        store.applyHostState(state)

        let pillController = UIHostingController(rootView:
            HeaderStatusPillButton(store: store, presentsPopover: false)
                .creoTheme(.oldschoolDark)
        )
        let pillSize = pillController.sizeThatFits(in: CGSize(width: 220, height: 80))
        XCTAssertGreaterThanOrEqual(pillSize.height, CreoUITokens.layoutTargetTap - 0.5)
        XCTAssertGreaterThanOrEqual(pillSize.width, CreoUITokens.layoutTargetTap - 0.5)
        XCTAssertLessThanOrEqual(pillSize.width, 221, "Pill must truncate long one-liners within narrow header")

        let rootController = UIHostingController(rootView:
            RootView(store: store)
                .environment(\.horizontalSizeClass, .compact)
                .creoTheme(.oldschoolDark)
        )
        let rootSize = rootController.sizeThatFits(in: CGSize(width: 320, height: 568))
        XCTAssertLessThanOrEqual(rootSize.width, 321, "Full RootView header must fit within 320pt compact width")

        await store.shutdown()
    }

    func testUserProfileSheetRendersSelfAndOtherModesWithinMediumSheetViewport() async throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = try HubStore(config: defaultAppleHubConfig(dataDir: directory.path))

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
        store.applyHostState(state)

        let selfSheet = UIHostingController(rootView:
            UserProfileSheet(store: store, subject: .me)
                .creoTheme(.oldschoolDark)
        )
        let selfSize = selfSheet.sizeThatFits(in: CGSize(width: 375, height: 420))
        XCTAssertLessThanOrEqual(selfSize.width, 376)

        let otherEntry = AppleHumanEntry(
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
        let longName = String(repeating: "長い表示名", count: 16)
        for (displayName, handle) in [
            (longName, String(repeating: "a", count: 31)),
            (nil, "mito"),
            ("みと", nil),
            (nil, nil)
        ] as [(String?, String?)] {
            var entry = otherEntry
            entry.displayName = displayName
            entry.handle = handle
            let otherSheet = UIHostingController(rootView:
                UserProfileSheet(store: store, subject: .other(entry))
                    .creoTheme(.oldschoolDark)
            )
            let otherSize = otherSheet.sizeThatFits(in: CGSize(width: 375, height: 420))
            XCTAssertLessThanOrEqual(otherSize.width, 376)
        }

        await store.shutdown()
    }
}
