import CreoUI
import SwiftUI
import XCTest
@testable import ChronistaHub

@MainActor
final class HubLayoutTests: XCTestCase {
    func testStatusDotDescribesVisibilitySeparatelyFromConnection() {
        XCTAssertEqual(PresenceDotView(state: .connected, visibility: nil).accessibilityText, "在席表示オフ")
        XCTAssertEqual(PresenceDotView(state: .offline, visibility: nil).accessibilityText, "在席表示オフ")
        XCTAssertEqual(PresenceDotView(state: .connected, visibility: .private).accessibilityText, "自分のみ、接続中")
        XCTAssertEqual(PresenceDotView(state: .grace, visibility: .shared).accessibilityText, "指定公開、猶予中")
        XCTAssertEqual(PresenceDotView(state: .offline, visibility: .public).accessibilityText, "全体公開、未接続")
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
}
