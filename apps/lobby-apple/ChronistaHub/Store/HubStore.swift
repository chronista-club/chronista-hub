import AuthenticationServices
import CreoUI
import Foundation
import SwiftUI
import UIKit

public enum DoorMode: String, CaseIterable, Identifiable, Equatable, Sendable {
    case off
    case `private`
    case shared
    case `public`

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .off: return String(localized: "Off")
        case .private: return String(localized: "Private")
        case .shared: return String(localized: "Shared")
        case .public: return String(localized: "Public")
        }
    }

    public var ffiVisibility: AppleVisibility? {
        switch self {
        case .off: return nil
        case .private: return .private
        case .shared: return .shared
        case .public: return .public
        }
    }
}

public struct HubNotice: Equatable, Sendable {
    public enum Tone: Equatable, Sendable {
        case info
        case error
    }

    public let tone: Tone
    public let text: String
}

public enum ReportSheetTarget: Identifiable, Equatable, Sendable {
    case message(roomId: String, msgId: String, senderLabel: String, excerpt: String?, blockCandidate: BlockCandidate?)
    case user(usrId: String, label: String)

    public var id: String {
        switch self {
        case .message(let roomId, let msgId, _, _, _):
            return "msg:\(roomId):\(msgId)"
        case .user(let usrId, _):
            return "user:\(usrId)"
        }
    }
}

public struct BlockCandidate: Identifiable, Equatable, Sendable {
    public let usrId: String
    public let label: String

    public var id: String { usrId }
}

extension AppleReportReason {
    static let allCases: [AppleReportReason] = [
        .spam,
        .harassment,
        .hateSpeech,
        .inappropriate,
        .illegal,
        .other,
    ]

    var label: String {
        switch self {
        case .spam: return String(localized: "Spam / Promotion")
        case .harassment: return String(localized: "Harassment / Threats")
        case .hateSpeech: return String(localized: "Hate Speech / Discrimination")
        case .inappropriate: return String(localized: "Inappropriate Content")
        case .illegal: return String(localized: "Illegal / Rights Violation")
        case .other: return String(localized: "Other")
        }
    }
}

private enum BridgeDelivery: Sendable {
    case state(AppleHostState)
    case event(AppleHostEvent)
}

private final class ListenerBridge: AppleHubListener, Sendable {
    private let continuation: AsyncStream<BridgeDelivery>.Continuation

    init(continuation: AsyncStream<BridgeDelivery>.Continuation) {
        self.continuation = continuation
    }

    func onState(state: AppleHostState) {
        continuation.yield(.state(state))
    }

    func onEvent(event: AppleHostEvent) {
        continuation.yield(.event(event))
    }

    deinit {
        continuation.finish()
    }
}

@MainActor
public protocol WebAuthSessionControlling: AnyObject {
    func start() -> Bool
    func cancel()
}

private final class SystemWebAuthSessionAdapter: WebAuthSessionControlling {
    private let session: ASWebAuthenticationSession

    init(
        url: URL,
        callbackURLScheme: String,
        anchorProvider: WebAuthAnchorProvider,
        completionHandler: @escaping @Sendable (URL?, (any Error)?) -> Void
    ) {
        let session = ASWebAuthenticationSession(
            url: url,
            callbackURLScheme: callbackURLScheme,
            completionHandler: completionHandler
        )
        session.presentationContextProvider = anchorProvider
        session.prefersEphemeralWebBrowserSession = false
        self.session = session
    }

    func start() -> Bool {
        session.start()
    }

    func cancel() {
        session.cancel()
    }
}

@MainActor
private final class WeakWebAuthSessionBox {
    weak var session: (any WebAuthSessionControlling)?
}

private final class NotificationObserverToken: @unchecked Sendable {
    private let center: NotificationCenter
    private let token: any NSObjectProtocol

    init(center: NotificationCenter, token: any NSObjectProtocol) {
        self.center = center
        self.token = token
    }

    deinit {
        center.removeObserver(token)
    }
}

private struct ActiveWebAuth {
    let attemptId: UInt64
    let usesCustomRedirect: Bool
    let session: any WebAuthSessionControlling
}

@MainActor
public final class HubStore: ObservableObject {
    public typealias WebAuthSessionFactory = @MainActor (
        URL,
        String,
        @escaping @Sendable (URL?, (any Error)?) -> Void
    ) -> any WebAuthSessionControlling
    public static let customURLScheme = "tech.anycreative.hub"
    public static let defaultProductionEndpoint = "hub.chronista.club:12879"

    private static let handleAdjectives = [
        "amber", "quiet", "warm", "misty", "clear", "soft",
        "crisp", "calm", "bright", "deep", "still", "gold",
        "silver", "blue", "green", "pale", "mild", "fresh",
        "cool", "wild", "pure", "swift", "gentle", "light"
    ]
    private static let handleScenes = [
        "cedar", "tide", "moss", "meadow", "creek", "pine",
        "cloud", "harbor", "ridge", "grove", "shore", "breeze",
        "lantern", "reed", "stone", "river", "valley", "forest",
        "garden", "cove", "brook", "drift", "dawn", "glade"
    ]
    private static let handleCreatures = [
        "fox", "owl", "lark", "wren", "deer", "crane",
        "robin", "swan", "heron", "otter", "finch", "hare",
        "moth", "seal", "dove", "lynx", "carp", "bear",
        "jay", "tern", "kite", "newt", "vole", "hawk"
    ]

    public static func normalizeHandleDraft(_ raw: String) -> String {
        raw.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "^@+", with: "", options: .regularExpression)
            .lowercased()
    }

    public static func isValidCanonicalHandle(_ raw: String) -> Bool {
        let bytes = Array(raw.utf8)
        guard (1...31).contains(bytes.count), let first = bytes.first else {
            return false
        }
        let isLowerAlphaNum: (UInt8) -> Bool = { b in
            (b >= UInt8(ascii: "a") && b <= UInt8(ascii: "z"))
                || (b >= UInt8(ascii: "0") && b <= UInt8(ascii: "9"))
        }
        guard isLowerAlphaNum(first) else { return false }
        return bytes.dropFirst().allSatisfy { isLowerAlphaNum($0) || $0 == UInt8(ascii: "-") }
    }

    public static func generateHandlePhrase(excluding previous: String? = nil) -> String {
        for _ in 0..<8 {
            let a = handleAdjectives.randomElement() ?? "amber"
            let b = handleScenes.randomElement() ?? "cedar"
            let c = handleCreatures.randomElement() ?? "fox"
            let phrase = "\(a)-\(b)-\(c)"
            if phrase != previous {
                return phrase
            }
        }
        return "amber-cedar-fox"
    }

    @Published public private(set) var hostState: AppleHostState
    @Published public var notice: HubNotice?

    // Profile / onboarding handle claim drafts
    @Published public var handleDraft: String = ""
    @Published public var suggestedHandle: String = HubStore.generateHandlePhrase()
    @Published public var onboardingDisplayNameDraft: String = ""
    @Published public var isClaimingHandle: Bool = false
    @Published public var termsAcceptedDraft: Bool = false
    @Published public var isAcceptingTerms: Bool = false
    @Published public var isDeletingAccount: Bool = false
    @Published public var showDeleteAccount: Bool = false { didSet { evaluateAutoMarkRead() } }
    @Published public var deleteAccountError: String?
    @Published public var editingDisplayName: Bool = false
    @Published public var displayNameDraft: String = ""

    // Moderation (STORE-2 / Guideline 1.2)
    @Published public var hiddenReportedMessageIds: Set<String> = []
    @Published public var reportTarget: ReportSheetTarget? { didSet { evaluateAutoMarkRead() } }
    @Published public var reportReason: AppleReportReason = .inappropriate
    @Published public var reportDetailDraft: String = ""
    @Published public var isSubmittingReport: Bool = false
    @Published public var postReportBlockCandidate: BlockCandidate? { didSet { evaluateAutoMarkRead() } }
    @Published public var pendingBlockTarget: BlockCandidate? { didSet { evaluateAutoMarkRead() } }
    @Published public var showBlockedUsersSheet: Bool = false { didSet { evaluateAutoMarkRead() } }
    private var pendingReportTargetAfterProfileDismiss: ReportSheetTarget? { didSet { evaluateAutoMarkRead() } }
    private var pendingPostReportBlockCandidate: BlockCandidate? { didSet { evaluateAutoMarkRead() } }

    // Status / visibility & profile sheet drafts
    @Published public var statusDraft: String = ""
    @Published public var statusEdited: Bool = false
    @Published public var sharedGroups: [String] = []
    @Published public var doorPickerMode: DoorMode?
    @Published public var showSelfProfile: Bool = false { didSet { evaluateAutoMarkRead() } }
    @Published public var activeOtherProfile: AppleHumanEntry? { didSet { evaluateAutoMarkRead() } }

    // Organization & Room creation drafts
    @Published public var showNewOrg: Bool = false
    @Published public var orgHandleDraft: String = ""
    @Published public var orgNameDraft: String = ""
    @Published public var activeOrgManage: String?
    @Published public var orgInviteUserDraft: String = ""

    @Published public var showNewRoom: Bool = false
    @Published public var roomNameDraft: String = ""
    @Published public var roomOrgDraft: String = ""

    // Field creation drafts
    @Published public var showNewField: Bool = false
    @Published public var fieldTitleDraft: String = ""
    @Published public var fieldSlugDraft: String = ""
    @Published public var fieldOwnerDraft: String = "" {
        didSet {
            if fieldOwnerDraft != oldValue,
               !fieldRoomDraft.isEmpty,
               !eligibleFieldRooms.contains(where: { $0.roomId == fieldRoomDraft }) {
                fieldRoomDraft = ""
            }
        }
    }
    @Published public var fieldVisibilityDraft: AppleVisibility = .private
    @Published public var fieldRoomDraft: String = ""

    // Active room conversation & detail inspector drafts
    @Published public var messageDraft: String = ""
    @Published public var pendingDeleteMessage: AppleRoomMessage? { didSet { evaluateAutoMarkRead() } }
    @Published public private(set) var sendingRoomIds: Set<String> = []
    @Published public var targetAgentMachine: Bool = false
    @Published public var selectedMachineHandle: String?
    @Published public var customTargetDraft: String = ""
    @Published public var showCustomTarget: Bool = false
    @Published public var showRoomDetail: Bool = false { didSet { evaluateAutoMarkRead() } }
    @Published public var roomInviteDraft: String = ""
    @Published public var machineNodeDraft: String = ""
    @Published public var activeMachineId: String? { didSet { evaluateAutoMarkRead() } }
    @Published public var machineEnrollRoomDraft: String = ""
    @Published public var copiedMachineToken: String?
    @Published public private(set) var isSceneActive: Bool = true
    private var markReadRetryTask: Task<Void, Never>?
    private var markReadRetryGen: UInt64 = 0
    private var markReadRetryDelayNs: UInt64 = 1_500_000_000
    internal var markReadOverride: ((String, UInt64) async throws -> Void)?

    private let controller: AppleHubController
    private let configuredCustomRedirectURL: URL?
    private let anchorProvider = WebAuthAnchorProvider()
    private var webAuthSessionFactory: WebAuthSessionFactory?
    private var activeWebAuth: ActiveWebAuth?
    private var startingCallId: UInt64 = 0
    private var activeStartingCallId: UInt64?
    private var pendingCancelTask: Task<Void, Never>?
    private var streamTask: Task<Void, Never>?
    private var terminationObserver: NotificationObserverToken?
    private var isShuttingDown: Bool = false
    private var backgroundFlushTask: Task<Void, Never>?
    private var backgroundFlushTaskId: UIBackgroundTaskIdentifier = .invalid
    private var backgroundFlushGen: UInt64 = 0
    private var backgroundFlushAssertionGen: UInt64?
    private var lastMarkedRoom: String = ""
    private var lastMarkedSeq: UInt64 = 0
    private var roomMessageDrafts: [String: String] = [:]
    private var lastDraftRoomId: String?
    private var authSessionGen: UInt64 = 0
    @Published public private(set) var isLoggingOut: Bool = false
    internal var sendMessageOverride: ((String, String, String?) async throws -> Void)?
    internal var claimInitialHandleOverride: ((String) async throws -> Void)?
    internal var acceptTermsOverride: ((String?) async throws -> Void)?
    internal var updateDisplayNameOverride: ((String?) async throws -> Void)?
    internal var blockUserOverride: ((String) async throws -> Void)?
    internal var unblockUserOverride: ((String) async throws -> Void)?
    internal var reportMessageOverride: ((String, String, AppleReportReason, String?) async throws -> AppleReportReceipt)?
    internal var reportUserOverride: ((String, AppleReportReason, String?) async throws -> AppleReportReceipt)?
    internal var logoutOverride: (() async throws -> Void)?
    internal var deleteAccountOverride: (() async throws -> Void)?
    internal var shutdownBlockingOverride: (() -> Void)?
    internal var shutdownOverride: (() async -> Void)?
    internal var waitForInFlightRefreshOverride: (() async -> Void)?
    internal var beginBackgroundTaskOverride: ((String, @escaping @Sendable () -> Void) -> UIBackgroundTaskIdentifier)?
    internal var endBackgroundTaskOverride: ((UIBackgroundTaskIdentifier) -> Void)?
    internal var onBackgroundFlushFinishedForTest: ((UInt64) -> Void)?
    internal var hasActiveStreamTaskForTest: Bool { streamTask != nil }

    internal func refreshControllerForTest() async throws {
        try await controller.refresh()
    }

    public var isSendingMessage: Bool {
        activeRoom.map { sendingRoomIds.contains($0.roomId) } ?? false
    }

    public init(
        config: AppleHubConfig? = nil,
        webAuthSessionFactory: WebAuthSessionFactory? = nil,
        secretStore: (any AppleSecretStore)? = nil
    ) throws {
        initAppleTracing()
        let resolvedConfig = try config ?? Self.resolveDefaultConfig()
        let trimmedCustomRedirect = resolvedConfig.customRedirectUri?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let parsedCustomRedirect: URL? = if let trimmedCustomRedirect, !trimmedCustomRedirect.isEmpty {
            URL(string: trimmedCustomRedirect)
        } else {
            nil
        }
        let (stream, continuation) = AsyncStream<BridgeDelivery>.makeStream()
        let bridge = ListenerBridge(continuation: continuation)
        let ctrl: AppleHubController
        if let secretStore {
            ctrl = try AppleHubController.newWithSecretStore(
                config: resolvedConfig,
                listener: bridge,
                secretStore: secretStore
            )
        } else if config == nil {
            let dataDirURL = URL(fileURLWithPath: resolvedConfig.dataDir, isDirectory: true)
            HubDataDirectoryProtection.protectDirectory(at: dataDirURL)
            let legacyTokens = dataDirURL.appendingPathComponent("tokens.json")
            let keychainStore = KeychainTokenStore(legacyTokensFileURL: legacyTokens)
            ctrl = try AppleHubController.newWithSecretStore(
                config: resolvedConfig,
                listener: bridge,
                secretStore: keychainStore
            )
        } else {
            ctrl = try AppleHubController(config: resolvedConfig, listener: bridge)
        }
        self.controller = ctrl
        self.configuredCustomRedirectURL = parsedCustomRedirect
        self.webAuthSessionFactory = webAuthSessionFactory
        self.hostState = ctrl.state()

        self.streamTask = Task { [weak self] in
            for await delivery in stream {
                guard let self else { break }
                switch delivery {
                case .state(let state):
                    self.applyHostState(state)
                case .event(let event):
                    self.applyHostEvent(event)
                }
            }
        }
    }

    deinit {
        streamTask?.cancel()
    }

    public static func resolveDefaultConfig(
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) throws -> AppleHubConfig {
        let fm = FileManager.default
        let appSupport = try fm.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        let defaultDir = appSupport.appendingPathComponent("ChronistaHub", isDirectory: true).path
        var cfg = defaultAppleHubConfig(dataDir: defaultDir)

        func nonEmpty(_ key: String) -> String? {
            guard let raw = environment[key]?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !raw.isEmpty else {
                return nil
            }
            return raw
        }

        if let ep = nonEmpty("CHRONISTA_HUB_UNISON_ENDPOINT") {
            cfg.unisonEndpoint = ep
        }
        if let pub = nonEmpty("CHRONISTA_HUB_PUBLIC_URL") {
            cfg.publicWebUrl = pub
        }
        if let iss = nonEmpty("CREO_ID_ISSUER") {
            cfg.oidcIssuer = iss
        }
        if let aud = nonEmpty("CREO_ID_AUDIENCE") {
            cfg.oidcAudience = aud
        }
        if let cid = nonEmpty("CHRONISTA_HUB_CLIENT_ID") {
            cfg.oidcClientId = cid
        }
        if let portStr = nonEmpty("CHRONISTA_HUB_CALLBACK_PORT"),
           let port = UInt16(portStr) {
            cfg.callbackPort = port
        }
        if let redirect = nonEmpty("CHRONISTA_HUB_REDIRECT_URI") {
            if redirect.caseInsensitiveCompare("loopback") == .orderedSame
                || redirect.caseInsensitiveCompare("none") == .orderedSame {
                cfg.customRedirectUri = nil
            } else {
                cfg.customRedirectUri = redirect
            }
        }
        if let dataDir = nonEmpty("CHRONISTA_LOBBY_DATA_DIR") {
            cfg.dataDir = dataDir
        }
        if let insecure = nonEmpty("CHRONISTA_HUB_INSECURE_LOCAL_TLS"),
           insecure.caseInsensitiveCompare("true") == .orderedSame || insecure == "1" {
            cfg.insecureLocalTls = true
        }
        if let fieldsEnabled = nonEmpty("CHRONISTA_HUB_FIELDS_UI_ENABLED"),
           fieldsEnabled.caseInsensitiveCompare("true") == .orderedSame || fieldsEnabled == "1" {
            cfg.fieldsUiEnabled = true
        }
        return cfg
    }

    // MARK: - Pure State Helpers (Unit Tested)

    public static func pruneSharedGroups(
        _ current: [String],
        orgs: [AppleOrganization],
        rooms: [AppleRoom]
    ) -> [String] {
        var valid = Set<String>()
        for org in orgs { valid.insert(org.usrId) }
        for room in rooms { valid.insert(room.roomId) }
        return current.filter { !$0.isEmpty && valid.contains($0) }
    }

    public static func connectionLabel(_ state: AppleConnectionState) -> String {
        switch state {
        case .connected:
            return String(localized: "Connected")
        case .connecting:
            return String(localized: "Connecting…")
        case .reconnecting(let attempt):
            return String(localized: "Reconnecting (\(attempt))")
        case .disconnected:
            return String(localized: "Disconnected")
        }
    }

    public static func normalizeFieldSlug(_ raw: String) -> String {
        let norm = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "〜", with: "~")
            .replacingOccurrences(of: "～", with: "~")
        let tail: String
        if norm.hasPrefix("@") {
            let parts = norm.split(separator: "~", omittingEmptySubsequences: false)
            if parts.count == 2 {
                tail = String(parts[1])
            } else {
                tail = norm
            }
        } else if norm.hasPrefix("~") {
            tail = String(norm.dropFirst())
        } else {
            tail = norm
        }
        return tail.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    public static func slugifyFieldTitle(_ title: String) -> String? {
        var out = ""
        var prevSep = true
        for scalar in title.unicodeScalars {
            let v = scalar.value
            let isAsciiAlnum = (v >= 0x30 && v <= 0x39)
                || (v >= 0x41 && v <= 0x5A)
                || (v >= 0x61 && v <= 0x7A)
            if isAsciiAlnum {
                if out.utf8.count >= 55 { break }
                out.append(String(scalar).lowercased())
                prevSep = false
            } else if !prevSep && out.utf8.count < 54 {
                out.append("-")
                prevSep = true
            }
        }
        let trimmed = out.trimmingCharacters(in: CharacterSet(charactersIn: "-"))
        return isValidFieldSlug(trimmed) ? trimmed : nil
    }

    public static func fieldSlugPlaceholder(title: String, visibility: AppleVisibility) -> String {
        if visibility == .public, let cand = slugifyFieldTitle(title) {
            return String(localized: "\(cand) (auto if blank)")
        }
        return String(localized: "Random if blank")
    }

    public static func isValidFieldSlug(_ slug: String) -> Bool {
        guard !slug.isEmpty, slug.utf8.count <= 63, !slug.hasPrefix("-") else {
            return false
        }
        return slug.utf8.allSatisfy { b in
            (b >= UInt8(ascii: "a") && b <= UInt8(ascii: "z"))
                || (b >= UInt8(ascii: "0") && b <= UInt8(ascii: "9"))
                || b == UInt8(ascii: "-")
        }
    }

    public static func isValidUserHandle(_ handle: String) -> Bool {
        guard !handle.isEmpty,
              handle.utf8.count <= 31,
              !handle.hasPrefix("-") else {
            return false
        }
        return handle.utf8.allSatisfy { b in
            (b >= UInt8(ascii: "a") && b <= UInt8(ascii: "z"))
                || (b >= UInt8(ascii: "0") && b <= UInt8(ascii: "9"))
                || b == UInt8(ascii: "-")
        }
    }

    public static func avatarInitials(
        displayName: String?,
        handle: String?,
        fallbackId: String,
        isUnclaimedSelf: Bool = false
    ) -> String {
        if let rawName = displayName?.trimmingCharacters(in: .whitespacesAndNewlines),
           !rawName.isEmpty {
            let parts = rawName.split(whereSeparator: \.isWhitespace)
            if parts.count >= 2,
               let first = parts.first?.first,
               let second = parts.dropFirst().first?.first {
                return "\(first)\(second)".uppercased()
            }
            return String(rawName.prefix(2)).uppercased()
        }
        if isUnclaimedSelf {
            return "?"
        }
        if let rawHandle = handle?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "^@+", with: "", options: .regularExpression),
           !rawHandle.isEmpty {
            return String(rawHandle.prefix(2)).uppercased()
        }
        let cleanedFallback = fallbackId.hasPrefix("usr_")
            ? String(fallbackId.dropFirst(4))
            : fallbackId
        let trimmedFallback = cleanedFallback.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmedFallback.isEmpty ? "?" : String(trimmedFallback.prefix(2)).uppercased()
    }

    public static func frontDoorUrl(settingsUrl: String, handle: String) throws -> String {
        let trimmed = handle.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanHandle: String
        if trimmed.hasPrefix("@") {
            cleanHandle = String(trimmed.dropFirst()).lowercased()
        } else {
            cleanHandle = trimmed.lowercased()
        }
        guard isValidUserHandle(cleanHandle) else {
            throw AppleFfiError.InvalidUrl(message: String(localized: "Invalid @handle"))
        }
        guard var comps = URLComponents(string: settingsUrl),
              comps.path.hasSuffix("/settings") else {
            throw AppleFfiError.InvalidUrl(message: settingsUrl)
        }
        let prefix = String(comps.path.dropLast("/settings".count))
        comps.path = "\(prefix)/@\(cleanHandle)"
        comps.query = nil
        comps.fragment = nil
        guard let candidate = comps.string else {
            throw AppleFfiError.InvalidUrl(message: settingsUrl)
        }
        return try checkAppleExternalUrl(url: candidate)
    }

    public struct HeaderStatusPillSummary: Equatable, Sendable {
        public let leadText: String
        public let subText: String?
        public let isWarning: Bool
        public let hasPendingDraft: Bool
        public let accessibilityLabel: String
        public let accessibilityValue: String
    }

    public var needsHandleOnboarding: Bool {
        hostState.auth.status == .loggedIn && me != nil && me?.handle == nil
    }

    public var needsTermsAgreement: Bool {
        guard hostState.auth.status == .loggedIn,
              let profile = me,
              let required = profile.requiredTermsVersion,
              !required.isEmpty else { return false }
        return profile.termsVersion != required
    }

    public func isBlocked(usrId: String) -> Bool {
        snapshot.blockedUsers.contains { $0.usrId == usrId }
    }

    public func visibleMessages(for active: AppleActiveRoom) -> [AppleRoomMessage] {
        let blockedIds = Set(snapshot.blockedUsers.map(\.usrId))
        return active.messages.filter { msg in
            if hiddenReportedMessageIds.contains(msg.msgId) {
                return false
            }
            if msg.senderKind == .human && blockedIds.contains(msg.senderId) {
                return false
            }
            return true
        }
    }

    public func canModerateMessage(_ msg: AppleRoomMessage) -> Bool {
        guard !msg.deleted else { return false }
        guard let myId = me?.usrId else { return false }
        if msg.senderKind == .human {
            return msg.senderId != myId && msg.senderId != "deleted"
        }
        return !ownedMachines.contains { $0.id == msg.senderId }
    }

    public func blockCandidate(for msg: AppleRoomMessage, senderLabel: String) -> BlockCandidate? {
        guard msg.senderKind == .human,
              let myId = me?.usrId,
              msg.senderId != myId,
              msg.senderId != "deleted" else {
            return nil
        }
        return BlockCandidate(usrId: msg.senderId, label: senderLabel)
    }

    public var showsEndpointOnLogin: Bool {
        hostState.hub.unisonEndpoint.trimmingCharacters(in: .whitespacesAndNewlines)
            != Self.defaultProductionEndpoint
    }

    public func rerollSuggestedHandle() {
        suggestedHandle = Self.generateHandlePhrase(excluding: suggestedHandle)
    }

    public func applySuggestedHandle() {
        handleDraft = suggestedHandle
    }

    public var headerStatusPill: HeaderStatusPillSummary {
        let conn = snapshot.connection
        let committedStatus = (snapshot.myPresence?.statusText ?? "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let pending = presenceExposure.hasPendingDraft

        let leadText: String
        let subText: String?
        let isWarning: Bool

        if let profile = me {
            if let handle = profile.handle, !handle.isEmpty {
                let who = "@\(handle)"
                if case .connected = conn {
                    leadText = who
                    subText = committedStatus.isEmpty ? nil : committedStatus
                    isWarning = false
                } else {
                    leadText = Self.connectionLabel(conn)
                    subText = who
                    isWarning = true
                }
            } else {
                leadText = String(localized: "@handle not set")
                if case .connected = conn {
                    subText = nil
                } else {
                    subText = Self.connectionLabel(conn)
                }
                isWarning = true
            }
        } else {
            if case .connected = conn {
                leadText = String(localized: "Syncing…")
                subText = nil
                isWarning = false
            } else {
                leadText = Self.connectionLabel(conn)
                subText = nil
                isWarning = true
            }
        }

        let scopeLabel: String = switch snapshot.myPresence?.visibility {
        case nil: String(localized: "Presence off")
        case .private: String(localized: "Private")
        case .shared: String(localized: "Shared")
        case .public: String(localized: "Public")
        }
        let connLabel = Self.connectionLabel(conn)
        let statusA11y = (leadText == connLabel || subText == connLabel)
            ? scopeLabel
            : String(localized: "\(scopeLabel), \(connLabel)")
        let valueParts = [
            leadText,
            subText,
            statusA11y,
            pending ? String(localized: "Unsaved changes") : nil
        ].compactMap { $0 }

        return HeaderStatusPillSummary(
            leadText: leadText,
            subText: subText,
            isWarning: isWarning,
            hasPendingDraft: pending,
            accessibilityLabel: String(localized: "Status and profile"),
            accessibilityValue: valueParts.joined(separator: String(localized: ", "))
        )
    }

    // MARK: - Computed Properties

    /// 保存値 `{family}-{mode}` を 2 軸に分解したもの (mode = system / light / dark)。
    public var currentThemeSelection: HubThemeSelection {
        HubThemeCatalog.selection(for: hostState.theme)
    }

    public var snapshot: AppleSnapshot {
        hostState.snapshot
    }

    public var me: AppleMeProfile? {
        snapshot.me
    }

    public var activeRoom: AppleActiveRoom? {
        snapshot.activeRoom
    }

    public var activeRoomObj: AppleRoom? {
        guard let active = snapshot.activeRoom else { return nil }
        return snapshot.rooms.first(where: { $0.roomId == active.roomId }) ?? AppleRoom(
            roomId: active.roomId,
            name: active.roomId,
            orgUser: nil,
            createdBy: "",
            createdAt: "",
            kind: "standard"
        )
    }

    public var currentDoor: DoorMode {
        if doorPickerMode == .shared {
            return .shared
        }
        guard let p = snapshot.myPresence else {
            return .off
        }
        switch p.visibility {
        case .private: return .private
        case .shared: return .shared
        case .public: return .public
        }
    }

    public var orgByUsrId: [String: AppleOrganization] {
        Dictionary(uniqueKeysWithValues: snapshot.orgs.map { ($0.usrId, $0) })
    }

    public var manageableOrgs: [AppleOrganization] {
        snapshot.orgs.filter { HubOrgRoles.canManage($0.role) }
    }

    public var eligibleFieldRooms: [AppleRoom] {
        let owner = fieldOwnerDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let standardRooms = snapshot.rooms.filter {
            $0.kind == "standard" || $0.kind.isEmpty
        }
        if !owner.isEmpty {
            guard let selectedOrg = snapshot.orgs.first(where: { $0.handle == owner }) else {
                return []
            }
            return standardRooms.filter { $0.orgUser == selectedOrg.usrId }
        }
        guard let myId = me?.usrId else { return [] }
        return standardRooms.filter {
            ($0.orgUser == nil || $0.orgUser?.isEmpty == true) && $0.createdBy == myId
        }
    }

    public var unmatchedLiveFields: [AppleFieldEntry] {
        let addresses = Set(snapshot.fieldRecords.map(\.canonicalAddress))
        return snapshot.fields.filter { !addresses.contains($0.id) }
    }

    public var totalFieldsCount: Int {
        snapshot.fieldRecords.count + unmatchedLiveFields.count
    }

    public var isFieldsUiEnabled: Bool {
        hostState.hub.fieldsUiEnabled
    }

    public var visibleSidebarSections: [SidebarSection] {
        SidebarSection.visibleSections(fieldsEnabled: isFieldsUiEnabled)
    }

    public func canManageField(_ field: AppleFieldRecord) -> Bool {
        if let myId = me?.usrId, myId == field.ownerUser {
            return true
        }
        let org = snapshot.orgs.first {
            $0.usrId == field.ownerUser || $0.handle == field.ownerHandle
        }
        return HubOrgRoles.canManage(org?.role)
    }

    public struct MachineInspectorView: Equatable, Sendable {
        public let nodeId: String
        public let handle: String?
        public let displayName: String
        public let dotState: PresenceDotState
        public let livenessLabel: String
        public let relayConnected: Bool
        public let visibility: AppleVisibility
        public let visibilityLabel: String
        public let ownerLabel: String?
        public let isOwned: Bool
        public let hasMachineAgent: Bool
        public let directAgentAddress: String?
        public let mentionAddress: String?
        public let broadcastAgentAddress: String
        public let laneCount: Int
        public let lanes: [String]
        public let endpoints: [String]
        public let updatedAt: Int64?
        public let registeredAt: String?
        public let enrolledRooms: [AppleRoom]
        public let unenrolledStandardRooms: [AppleRoom]
    }

    public var nodeHandleByNodeId: [String: String] {
        var map: [String: String] = [:]
        for n in snapshot.discoveredNodes {
            if let nid = n.nodeId, !nid.isEmpty, !n.handle.isEmpty {
                map[nid] = n.handle
            }
        }
        if let detail = hostState.activeRoomDetail {
            for (nid, h) in detail.machineHandles where !nid.isEmpty && !h.isEmpty && map[nid] == nil {
                map[nid] = h
            }
        }
        return map
    }

    public var activeMachineView: MachineInspectorView? {
        guard let rawId = activeMachineId?.trimmingCharacters(in: .whitespacesAndNewlines),
              !rawId.isEmpty else {
            return nil
        }
        let live = snapshot.machines.first { $0.id == rawId }
        let node = snapshot.discoveredNodes.first { $0.nodeId == rawId }
        if live == nil && node == nil {
            return nil
        }

        let handleRaw = node?.handle.trimmingCharacters(in: .whitespacesAndNewlines)
            ?? hostState.activeRoomDetail?.machineHandles[rawId]?.trimmingCharacters(in: .whitespacesAndNewlines)
        let handle = (handleRaw?.isEmpty == false) ? handleRaw : nil

        let liveName = live?.name?.trimmingCharacters(in: .whitespacesAndNewlines)
        let nodeName = node?.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let displayName: String
        if let liveName, !liveName.isEmpty {
            displayName = liveName
        } else if let nodeName, !nodeName.isEmpty {
            displayName = nodeName
        } else if let handle {
            displayName = handle
        } else {
            displayName = rawId
        }

        let dotState: PresenceDotState
        let livenessLabel: String
        if let live {
            switch live.liveness {
            case .connected:
                dotState = .connected
                livenessLabel = String(localized: "Connected")
            case .grace:
                dotState = .grace
                livenessLabel = String(localized: "Grace period (60s)")
            }
        } else {
            dotState = .offline
            livenessLabel = String(localized: "Disconnected")
        }

        let relayConnected = node?.connected ?? (live?.liveness == .connected)
        let visibility = live?.visibility ?? node?.visibility ?? .private
        let audienceGroups = live?.audience?.groups ?? node?.audience?.groups ?? []
        let orgMap = Dictionary(uniqueKeysWithValues: snapshot.orgs.map { ($0.usrId, "@\($0.handle)") })
        let roomMap = Dictionary(uniqueKeysWithValues: snapshot.rooms.map { ($0.roomId, "#\($0.name)") })

        let visibilityLabel: String
        switch visibility {
        case .private:
            visibilityLabel = String(localized: "Private")
        case .public:
            visibilityLabel = String(localized: "Public")
        case .shared:
            let labels = audienceGroups.compactMap { orgMap[$0] ?? roomMap[$0] }
            visibilityLabel = labels.isEmpty ? String(localized: "Shared") : String(localized: "Shared (\(labels.joined(separator: ", ")))")
        }

        let ownerLabel: String?
        if let live {
            if let me, live.owner == me.usrId {
                ownerLabel = me.handle.map { String(localized: "@\($0) (You)") } ?? String(localized: "You")
            } else if let orgHandle = orgMap[live.owner] {
                ownerLabel = orgHandle
            } else {
                ownerLabel = live.owner
            }
        } else {
            ownerLabel = nil
        }

        let isOwned: Bool
        if let live, let myId = me?.usrId {
            let orgIds = Set(snapshot.orgs.map(\.usrId))
            isOwned = live.owner == myId || orgIds.contains(live.owner)
        } else {
            isOwned = false
        }

        let standardRooms = snapshot.rooms.filter { $0.kind != "direct" }
        let enrolledRooms = standardRooms.filter { room in
            if let known = snapshot.roomMachines[room.roomId] {
                return known.contains(rawId)
            }
            if let detail = hostState.activeRoomDetail, detail.room.roomId == room.roomId {
                return detail.machines.contains(rawId)
            }
            return false
        }
        let enrolledIds = Set(enrolledRooms.map(\.roomId))
        let unenrolledStandardRooms = isOwned
            ? standardRooms.filter { !enrolledIds.contains($0.roomId) }
            : []

        let endpoints = (live?.endpoints.isEmpty == false)
            ? (live?.endpoints ?? [])
            : (node?.endpoints ?? [])

        let laneCount = live.map { Int($0.activeLanes ?? UInt32($0.lanes.count)) } ?? 0

        return MachineInspectorView(
            nodeId: rawId,
            handle: handle,
            displayName: displayName,
            dotState: dotState,
            livenessLabel: livenessLabel,
            relayConnected: relayConnected,
            visibility: visibility,
            visibilityLabel: visibilityLabel,
            ownerLabel: ownerLabel,
            isOwned: isOwned,
            hasMachineAgent: live?.hasMachineAgent == true,
            directAgentAddress: handle.map { "agent@\($0)" },
            mentionAddress: handle.map { "@\($0)" },
            broadcastAgentAddress: "agent@machine",
            laneCount: laneCount,
            lanes: live?.lanes ?? [],
            endpoints: endpoints,
            updatedAt: live?.updatedAt,
            registeredAt: (node?.registeredAt.isEmpty == false) ? node?.registeredAt : nil,
            enrolledRooms: enrolledRooms,
            unenrolledStandardRooms: unenrolledStandardRooms
        )
    }

    public var ownedMachines: [AppleMachineEntry] {
        guard let myId = me?.usrId else { return [] }
        let orgIds = Set(snapshot.orgs.map(\.usrId))
        return snapshot.machines.filter { $0.owner == myId || orgIds.contains($0.owner) }
    }

    public var isRoomManager: Bool {
        guard let myId = me?.usrId, let room = activeRoomObj else { return false }
        if room.createdBy == myId { return true }
        if let orgUser = room.orgUser,
           let org = orgByUsrId[orgUser],
           org.role == "owner" || org.role == "admin" {
            return true
        }
        if let detail = hostState.activeRoomDetail,
           detail.room.roomId == room.roomId {
            return detail.members.contains {
                $0.memberUser == myId && ($0.role == "owner" || $0.role == "admin")
            }
        }
        return false
    }

    public var activeRoomMachineHandles: [String] {
        guard let active = snapshot.activeRoom,
              let detail = hostState.activeRoomDetail,
              detail.room.roomId == active.roomId else {
            return []
        }
        return HubDisplayNames.enrolledMachineHandles(
            machines: detail.machines,
            machineHandles: detail.machineHandles
        )
    }

    public var activeTarget: String? {
        if targetAgentMachine {
            return "agent@machine"
        }
        if let picked = selectedMachineHandle,
           activeRoomMachineHandles.contains(picked) {
            return "agent@\(picked)"
        }
        let custom = customTargetDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        return (showCustomTarget && !custom.isEmpty) ? custom : nil
    }

    public func roomUnread(_ room: AppleRoom) -> UInt64 {
        if let active = snapshot.activeRoom, active.roomId == room.roomId {
            return active.lastSeq > active.readSeq ? (active.lastSeq - active.readSeq) : 0
        }
        guard let prog = hostState.roomProgress[room.roomId] else { return 0 }
        return prog.lastSeq > prog.readSeq ? (prog.lastSeq - prog.readSeq) : 0
    }

    public func canDeleteMessage(_ msg: AppleRoomMessage) -> Bool {
        if msg.deleted { return false }
        guard let myId = me?.usrId else { return false }
        if isRoomManager { return true }
        if msg.senderKind == .human && msg.senderId == myId { return true }
        if msg.senderKind == .machine {
            return ownedMachines.contains { $0.id == msg.senderId }
        }
        return false
    }

    public func knownHandle(forUsrId usrId: String) -> String? {
        guard !usrId.isEmpty else { return nil }
        if let profile = me, profile.usrId == usrId,
           let handle = profile.handle, !handle.isEmpty {
            return handle
        }
        if let handle = HubDisplayNames.trimmed(
            snapshot.humans.first(where: { $0.id == usrId })?.handle
        ) {
            return handle
        }
        if let detail = hostState.activeRoomDetail {
            if let handle = detail.members.first(where: { $0.memberUser == usrId })?.memberHandle,
               !handle.isEmpty {
                return handle
            }
            if let handle = detail.invites.first(where: { $0.inviteeUser == usrId })?.inviteeHandle,
               !handle.isEmpty {
                return handle
            }
        }
        for key in hostState.orgDetails.keys.sorted() {
            guard let detail = hostState.orgDetails[key] else { continue }
            if let handle = detail.members.first(where: { $0.memberUser == usrId })?.memberHandle,
               !handle.isEmpty {
                return handle
            }
            if let handle = detail.invites.first(where: { $0.inviteeUser == usrId })?.inviteeHandle,
               !handle.isEmpty {
                return handle
            }
        }
        if let messages = snapshot.activeRoom?.messages {
            for msg in messages.reversed() where msg.senderKind == .human && msg.senderId == usrId {
                if let handle = msg.senderHandle, !handle.isEmpty {
                    return handle
                }
            }
        }
        return nil
    }

    func humanIdentity(_ entry: AppleHumanEntry) -> HumanIdentity {
        HumanIdentity(
            displayName: entry.displayName,
            handle: entry.handle,
            fallbackHandle: knownHandle(forUsrId: entry.id)
        )
    }

    public func humanLabel(_ entry: AppleHumanEntry) -> String {
        if let profile = me, entry.id == profile.usrId {
            if let name = profile.displayName, !name.isEmpty, let handle = profile.handle, !handle.isEmpty {
                return "\(name) (@\(handle))"
            }
            if let handle = profile.handle, !handle.isEmpty { return "@\(handle)" }
            if let name = profile.displayName, !name.isEmpty { return name }
            return String(localized: "You")
        }
        return humanIdentity(entry).label
    }

    public func openHumanProfile(_ entry: AppleHumanEntry) {
        if let profile = me, entry.id == profile.usrId {
            activeOtherProfile = nil
            showSelfProfile = true
        } else {
            showSelfProfile = false
            activeOtherProfile = entry
        }
    }

    // MARK: - Reactive State Ingestion

    private func dismissWebAuthSession() {
        let prev = self.activeWebAuth
        self.activeWebAuth = nil
        prev?.session.cancel()
    }

    public func applyHostState(_ newState: AppleHostState) {
        let wasLoggedIn = self.hostState.auth.status == .loggedIn
        let prevPresence = self.hostState.snapshot.myPresence

        self.hostState = newState

        // Monotonic attempt_id dismissal: only dismiss activeWebAuth when its own attemptId
        // finishes (.loggedIn / .loggedOut) or is superseded by a strictly newer attemptId.
        if let active = self.activeWebAuth,
           newState.auth.attemptId > active.attemptId
               || (newState.auth.attemptId == active.attemptId && newState.auth.status != .loggingIn) {
            dismissWebAuthSession()
        }

        if newState.auth.status != .loggedIn {
            resetDrafts()
            return
        }

        if let managed = activeOrgManage,
           !newState.snapshot.orgs.contains(where: { $0.handle == managed }) {
            activeOrgManage = nil
        }
        if !roomOrgDraft.isEmpty,
           !newState.snapshot.orgs.contains(where: { $0.handle == roomOrgDraft }) {
            roomOrgDraft = ""
        }
        if !fieldOwnerDraft.isEmpty,
           !newState.snapshot.orgs.contains(where: {
               $0.handle == fieldOwnerDraft && HubOrgRoles.canManage($0.role)
           }) {
            fieldOwnerDraft = ""
        }
        if !fieldRoomDraft.isEmpty,
           !eligibleFieldRooms.contains(where: { $0.roomId == fieldRoomDraft }) {
            fieldRoomDraft = ""
        }

        let pruned = Self.pruneSharedGroups(
            sharedGroups,
            orgs: newState.snapshot.orgs,
            rooms: newState.snapshot.rooms
        )
        if pruned != sharedGroups {
            sharedGroups = pruned
        }

        let presenceChanged = !wasLoggedIn || newState.snapshot.myPresence != prevPresence
        if presenceChanged {
            if !statusEdited {
                statusDraft = newState.snapshot.myPresence?.statusText ?? ""
            }
            if let p = newState.snapshot.myPresence {
                if p.visibility == .shared, let groups = p.audience?.groups {
                    let validServerGroups = Self.pruneSharedGroups(
                        groups,
                        orgs: newState.snapshot.orgs,
                        rooms: newState.snapshot.rooms
                    )
                    if validServerGroups != sharedGroups {
                        sharedGroups = validServerGroups
                    }
                }
                doorPickerMode = nil
            }
        }

        if needsHandleOnboarding {
            showSelfProfile = false
            activeOtherProfile = nil
        }

        if let currentOther = activeOtherProfile {
            activeOtherProfile = newState.snapshot.humans.first(where: { $0.id == currentOther.id })
        }

        // Sync per-room message drafts when active room changes
        let nextRoomId = newState.snapshot.activeRoom?.roomId
        if nextRoomId != lastDraftRoomId {
            if let prevId = lastDraftRoomId {
                roomMessageDrafts[prevId] = messageDraft
            }
            messageDraft = nextRoomId.flatMap { roomMessageDrafts[$0] } ?? ""
            lastDraftRoomId = nextRoomId
        }

        // Auto-advance read cursor only while the active room is genuinely visible.
        if newState.snapshot.activeRoom == nil {
            cancelMarkReadRetry(resetDelay: true)
            lastMarkedRoom = ""
            lastMarkedSeq = 0
            if showRoomDetail {
                showRoomDetail = false
            }
            if pendingDeleteMessage != nil {
                pendingDeleteMessage = nil
            }
        } else {
            if let nextRoom = newState.snapshot.activeRoom, nextRoom.roomId != lastMarkedRoom, pendingDeleteMessage != nil {
                pendingDeleteMessage = nil
            }
            evaluateAutoMarkRead()
        }
    }

    private func cancelMarkReadRetry(resetDelay: Bool) {
        markReadRetryGen &+= 1
        markReadRetryTask?.cancel()
        markReadRetryTask = nil
        if resetDelay {
            markReadRetryDelayNs = 1_500_000_000
        }
    }

    public func setSceneActive(_ active: Bool) {
        guard isSceneActive != active else { return }
        isSceneActive = active
        if active {
            evaluateAutoMarkRead()
        } else {
            cancelMarkReadRetry(resetDelay: true)
        }
    }

    private var canAutoMarkRead: Bool {
        hostState.auth.status == .loggedIn
            && isSceneActive
            && !needsHandleOnboarding
            && !needsTermsAgreement
            && activeMachineView == nil
            && !showSelfProfile
            && activeOtherProfile == nil
            && !showRoomDetail
            && !showDeleteAccount
            && pendingDeleteMessage == nil
            && reportTarget == nil
            && pendingReportTargetAfterProfileDismiss == nil
            && pendingPostReportBlockCandidate == nil
            && postReportBlockCandidate == nil
            && pendingBlockTarget == nil
            && !showBlockedUsersSheet
    }

    private func evaluateAutoMarkRead() {
        guard let active = hostState.snapshot.activeRoom else { return }
        if active.roomId != lastMarkedRoom {
            cancelMarkReadRetry(resetDelay: true)
            lastMarkedRoom = active.roomId
            lastMarkedSeq = active.readSeq
        }
        guard canAutoMarkRead else { return }
        guard markReadRetryTask == nil else { return }
        let highestDelivered = active.messages.last?.seq ?? 0
        guard highestDelivered > active.readSeq && highestDelivered > lastMarkedSeq else { return }
        let roomId = active.roomId
        let prevSeq = lastMarkedSeq
        let sentGen = authSessionGen
        lastMarkedSeq = highestDelivered
        Task { [weak self] in
            guard let self else { return }
            do {
                if let override = self.markReadOverride {
                    try await override(roomId, highestDelivered)
                } else {
                    try await self.controller.markRead(roomId: roomId, seq: highestDelivered)
                }
                if self.authSessionGen == sentGen && self.lastMarkedRoom == roomId {
                    self.markReadRetryDelayNs = 1_500_000_000
                }
            } catch {
                guard self.authSessionGen == sentGen,
                      self.lastMarkedRoom == roomId,
                      self.lastMarkedSeq == highestDelivered else {
                    return
                }
                let serverRead = self.hostState.snapshot.activeRoom?.readSeq ?? active.readSeq
                self.lastMarkedSeq = min(prevSeq, serverRead)
                let delay = self.markReadRetryDelayNs
                self.markReadRetryDelayNs = min(delay * 2, 30_000_000_000)
                self.cancelMarkReadRetry(resetDelay: false)
                let retryGen = self.markReadRetryGen
                self.markReadRetryTask = Task { [weak self] in
                    try? await Task.sleep(nanoseconds: delay)
                    guard !Task.isCancelled,
                          let self,
                          self.authSessionGen == sentGen,
                          self.lastMarkedRoom == roomId,
                          self.markReadRetryGen == retryGen else {
                        return
                    }
                    self.markReadRetryTask = nil
                    self.evaluateAutoMarkRead()
                }
            }
        }
    }

    public func applyHostEvent(_ event: AppleHostEvent) {
        switch event {
        case .roomRevoked(let roomId):
            showRoomDetail = false
            notice = HubNotice(tone: .info, text: String(localized: "Access to Channel (\(roomId)) ended."))
        case .authenticationFailed(let message):
            notice = HubNotice(tone: .error, text: String(localized: "Authentication error: \(HubErrorText.describe(message, context: .general))"))
        case .error(let message):
            notice = HubNotice(tone: .error, text: HubErrorText.describe(message, context: .general))
        case .connected, .reconnected, .disconnected, .messageReceived, .messageDeleted:
            break
        }
    }

    private func resetDrafts() {
        authSessionGen &+= 1
        isLoggingOut = false
        handleDraft = ""
        suggestedHandle = Self.generateHandlePhrase(excluding: suggestedHandle)
        onboardingDisplayNameDraft = ""
        isClaimingHandle = false
        termsAcceptedDraft = false
        isAcceptingTerms = false
        hiddenReportedMessageIds = []
        reportTarget = nil
        reportReason = .inappropriate
        reportDetailDraft = ""
        isSubmittingReport = false
        postReportBlockCandidate = nil
        pendingBlockTarget = nil
        showBlockedUsersSheet = false
        pendingReportTargetAfterProfileDismiss = nil
        pendingPostReportBlockCandidate = nil
        editingDisplayName = false
        displayNameDraft = ""
        statusDraft = ""
        statusEdited = false
        sharedGroups = []
        doorPickerMode = nil
        showSelfProfile = false
        showDeleteAccount = false
        deleteAccountError = nil
        activeOtherProfile = nil
        showNewOrg = false
        orgHandleDraft = ""
        orgNameDraft = ""
        activeOrgManage = nil
        orgInviteUserDraft = ""
        showNewRoom = false
        roomNameDraft = ""
        roomOrgDraft = ""
        showNewField = false
        fieldTitleDraft = ""
        fieldSlugDraft = ""
        fieldOwnerDraft = ""
        fieldVisibilityDraft = .private
        fieldRoomDraft = ""
        messageDraft = ""
        pendingDeleteMessage = nil
        roomMessageDrafts.removeAll()
        lastDraftRoomId = nil
        sendingRoomIds.removeAll()
        targetAgentMachine = false
        selectedMachineHandle = nil
        customTargetDraft = ""
        showCustomTarget = false
        showRoomDetail = false
        roomInviteDraft = ""
        machineNodeDraft = ""
        activeMachineId = nil
        machineEnrollRoomDraft = ""
        copiedMachineToken = nil
        lastMarkedRoom = ""
        lastMarkedSeq = 0
        cancelMarkReadRetry(resetDelay: true)
    }

    public static func errorMessage(for error: Error) -> String {
        if let ffiErr = error as? AppleFfiError {
            switch ffiErr {
            case .InvalidConfig(let message),
                 .InvalidUrl(let message),
                 .InvalidState(let message),
                 .Auth(let message),
                 .Rpc(let message),
                 .Storage(let message):
                return message
            }
        }
        return error.localizedDescription
    }

    /// `context` は失敗したコマンドの文脈。`hub: conflict` などを文脈に合う日本語にする（`HubErrorText`）。
    private func reportError(_ error: Error, context: HubErrorText.Context = .general) {
        notice = HubNotice(
            tone: .error,
            text: HubErrorText.describe(error, context: context)
        )
    }

    // MARK: - Lifecycle & Auth Actions

    public func onForeground() {
        controller.onForeground()
    }

    public func observeApplicationTermination(center: NotificationCenter = .default) {
        terminationObserver = nil
        let token = center.addObserver(
            forName: UIApplication.willTerminateNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    self?.shutdownBlocking()
                }
            } else {
                DispatchQueue.main.sync {
                    MainActor.assumeIsolated {
                        self?.shutdownBlocking()
                    }
                }
            }
        }
        terminationObserver = NotificationObserverToken(center: center, token: token)
    }

    /// Flushes any current-generation in-flight refresh on `.background` transition without stopping the actor.
    /// Rapid foreground->background cycles while a flush is already waiting reuse the active task (no stacking).
    public func flushInFlightRefreshForBackground() {
        guard !isShuttingDown,
              backgroundFlushTask == nil,
              backgroundFlushTaskId == .invalid else {
            return
        }
        backgroundFlushGen &+= 1
        let gen = backgroundFlushGen
        let expiration: @Sendable () -> Void = { [weak self] in
            MainActor.assumeIsolated {
                self?.handleBackgroundFlushExpiration(gen: gen)
            }
        }
        let taskId = beginBackgroundTaskOverride?(
            "ChronistaHubRefreshFlush",
            expiration
        ) ?? UIApplication.shared.beginBackgroundTask(
            withName: "ChronistaHubRefreshFlush",
            expirationHandler: expiration
        )
        if taskId != .invalid {
            backgroundFlushTaskId = taskId
            backgroundFlushAssertionGen = gen
        }
        let ctrl = self.controller
        let waitOverride = self.waitForInFlightRefreshOverride
        backgroundFlushTask = Task { @MainActor [weak self] in
            defer {
                self?.finishBackgroundFlushTask(gen: gen)
                self?.onBackgroundFlushFinishedForTest?(gen)
            }
            if let waitOverride {
                await waitOverride()
            } else {
                await ctrl.waitForInFlightRefresh()
            }
        }
    }

    private func handleBackgroundFlushExpiration(gen: UInt64) {
        if backgroundFlushGen == gen {
            backgroundFlushTask?.cancel()
            backgroundFlushTask = nil
        }
        // Always release the currently-held assertion if it belongs to this expiration handler
        // (including while `shutdown()` is suspended awaiting `controller.shutdown()`).
        if backgroundFlushAssertionGen == gen {
            endBackgroundFlushTask()
        }
    }

    private func finishBackgroundFlushTask(gen: UInt64) {
        // Ignore stale completion handlers from superseded flush generations
        // (UniFFI async calls do not propagate Swift Task cancellation).
        guard backgroundFlushGen == gen else { return }
        backgroundFlushTask?.cancel()
        backgroundFlushTask = nil
        if backgroundFlushAssertionGen == gen {
            endBackgroundFlushTask()
        }
    }

    private func endBackgroundFlushTask() {
        let taskId = backgroundFlushTaskId
        backgroundFlushTaskId = .invalid
        backgroundFlushAssertionGen = nil
        guard taskId != .invalid else { return }
        if let endBackgroundTaskOverride {
            endBackgroundTaskOverride(taskId)
        } else {
            UIApplication.shared.endBackgroundTask(taskId)
        }
    }

    public func shutdownBlocking() {
        isShuttingDown = true
        activeStartingCallId = nil
        dismissWebAuthSession()
        pendingCancelTask?.cancel()
        pendingCancelTask = nil
        backgroundFlushGen &+= 1
        backgroundFlushTask?.cancel()
        backgroundFlushTask = nil
        streamTask?.cancel()
        streamTask = nil
        if let shutdownBlockingOverride {
            shutdownBlockingOverride()
        } else {
            controller.shutdownBlocking()
        }
        // Release any active background assertion only after the blocking shutdown wait returns.
        endBackgroundFlushTask()
    }

    public func shutdown() async {
        isShuttingDown = true
        activeStartingCallId = nil
        dismissWebAuthSession()
        backgroundFlushGen &+= 1
        backgroundFlushTask?.cancel()
        backgroundFlushTask = nil
        streamTask?.cancel()
        streamTask = nil
        let pendingCancel = pendingCancelTask
        pendingCancelTask = nil
        await pendingCancel?.value
        if let shutdownOverride {
            await shutdownOverride()
        } else {
            await controller.shutdown()
        }
        // Release any still-active background assertion only after controller shutdown returns.
        endBackgroundFlushTask()
    }

    /// スタイルだけを変える (外観モードは保つ)。
    public func setThemeFamily(_ family: HubThemeFamily) {
        setTheme(currentThemeSelection.with(family: family).id)
    }

    /// 外観モードだけを変える (スタイルは保つ)。
    public func setThemeMode(_ mode: HubThemeMode) {
        setTheme(currentThemeSelection.with(mode: mode).id)
    }

    public func setTheme(_ themeId: String) {
        Task {
            do {
                _ = try await controller.setTheme(theme: themeId)
            } catch {
                reportError(error)
            }
        }
    }

    public static let privacyPolicyURL = "https://hub.anycreative.tech/privacy"
    public static let termsURL = "https://hub.anycreative.tech/terms"
    public static let supportURL = "https://hub.anycreative.tech/support"
    public static let contactURL = "https://anycreative.tech/contact"

    public func openTermsInBrowser() {
        openValidatedExternalURL(Self.termsURL)
    }

    public func openSettingsInBrowser() {
        do {
            let validated = try checkAppleExternalUrl(url: controller.settingsUrl())
            guard let url = URL(string: validated) else { return }
            UIApplication.shared.open(url)
        } catch {
            reportError(error)
        }
    }

    public func openPrivacyPolicyInBrowser() {
        openValidatedExternalURL(Self.privacyPolicyURL)
    }

    public func openSupportInBrowser() {
        openValidatedExternalURL(Self.supportURL)
    }

    public func openContactInBrowser() {
        openValidatedExternalURL(Self.contactURL)
    }

    private func openValidatedExternalURL(_ raw: String) {
        do {
            let validated = try checkAppleExternalUrl(url: raw)
            guard let url = URL(string: validated) else { return }
            UIApplication.shared.open(url)
        } catch {
            reportError(error)
        }
    }

    public func openFrontDoorInBrowser(handle: String) {
        do {
            let validated = try Self.frontDoorUrl(
                settingsUrl: controller.settingsUrl(),
                handle: handle
            )
            guard let url = URL(string: validated) else { return }
            UIApplication.shared.open(url)
        } catch {
            reportError(error)
        }
    }

    public static func matchesCustomRedirectEndpoint(_ incoming: URL, expected: URL) -> Bool {
        guard let inScheme = incoming.scheme?.lowercased(),
              let expScheme = expected.scheme?.lowercased(),
              !inScheme.isEmpty,
              inScheme == expScheme else {
            return false
        }
        let inHost = (incoming.host ?? "").lowercased()
        let expHost = (expected.host ?? "").lowercased()
        guard inHost == expHost,
              incoming.port == expected.port,
              incoming.path == expected.path else {
            return false
        }
        return true
    }

    @discardableResult
    private func enqueueCancelLoginAttempt(_ attemptId: UInt64) -> Task<Void, Never> {
        let prevCancel = pendingCancelTask
        let task = Task {
            await prevCancel?.value
            await controller.cancelLoginAttempt(attemptId: attemptId)
        }
        pendingCancelTask = task
        return task
    }

    public func startLogin() {
        guard activeStartingCallId == nil,
              activeWebAuth == nil,
              hostState.auth.status != .loggedIn else {
            return
        }
        startingCallId &+= 1
        let callId = startingCallId
        activeStartingCallId = callId
        notice = nil
        let cancelToWait = pendingCancelTask

        Task {
            if let cancelToWait {
                await cancelToWait.value
            }
            guard self.activeStartingCallId == callId,
                  self.hostState.auth.status != .loggedIn else {
                return
            }

            do {
                let started = try await controller.startLogin()
                guard self.activeStartingCallId == callId else {
                    if self.startingCallId == callId && self.activeWebAuth == nil {
                        await self.enqueueCancelLoginAttempt(started.attemptId).value
                    }
                    return
                }
                self.activeStartingCallId = nil

                // If this attemptId already reached a terminal state while startLogin() was returning, do not open sheet
                if self.hostState.auth.status == .loggedIn
                    || self.hostState.auth.attemptId > started.attemptId
                    || (self.hostState.auth.attemptId == started.attemptId && self.hostState.auth.status != .loggingIn) {
                    return
                }

                guard let authorizeURL = URL(string: started.authorizeUrl) else {
                    await self.enqueueCancelLoginAttempt(started.attemptId).value
                    throw AppleFfiError.InvalidUrl(message: started.authorizeUrl)
                }

                dismissWebAuthSession()
                let attemptId = started.attemptId
                let usesCustom = started.usesCustomRedirect
                let expectedState = URLComponents(url: authorizeURL, resolvingAgainstBaseURL: false)?
                    .queryItems?
                    .first(where: { $0.name == "state" })?
                    .value
                let callbackScheme = configuredCustomRedirectURL?.scheme ?? Self.customURLScheme
                let weakBox = WeakWebAuthSessionBox()
                let completion: @Sendable (URL?, (any Error)?) -> Void = { [weak self] callbackURL, _ in
                    Task { @MainActor [weak self] in
                        guard let self else { return }
                        if let callbackURL {
                            if usesCustom,
                               let expected = self.configuredCustomRedirectURL,
                               Self.matchesCustomRedirectEndpoint(callbackURL, expected: expected),
                               let session = weakBox.session,
                               self.activeWebAuth?.session === session,
                               self.activeWebAuth?.attemptId == attemptId {
                                let callbackState = URLComponents(url: callbackURL, resolvingAgainstBaseURL: false)?
                                    .queryItems?
                                    .first(where: { $0.name == "state" })?
                                    .value
                                if let expectedState, callbackState != expectedState {
                                    // Keep activeWebAuth alive on stale/mismatched state so the real callback still completes.
                                    return
                                }
                                self.activeWebAuth = nil
                                await self.completeCustomCallback(callbackURL)
                            }
                        } else if let session = weakBox.session,
                                  self.activeWebAuth?.session === session,
                                  self.activeWebAuth?.attemptId == attemptId {
                            // User tapped Cancel on this active ASWebAuthenticationSession sheet
                            self.activeWebAuth = nil
                            await self.enqueueCancelLoginAttempt(attemptId).value
                        }
                    }
                }
                let session: any WebAuthSessionControlling
                if let factory = self.webAuthSessionFactory {
                    session = factory(authorizeURL, callbackScheme, completion)
                } else {
                    session = SystemWebAuthSessionAdapter(
                        url: authorizeURL,
                        callbackURLScheme: callbackScheme,
                        anchorProvider: anchorProvider,
                        completionHandler: completion
                    )
                }
                weakBox.session = session
                self.activeWebAuth = ActiveWebAuth(
                    attemptId: attemptId,
                    usesCustomRedirect: usesCustom,
                    session: session
                )
                if !session.start() {
                    if self.activeWebAuth?.session === session,
                       self.activeWebAuth?.attemptId == attemptId {
                        self.activeWebAuth = nil
                        await self.enqueueCancelLoginAttempt(attemptId).value
                        self.notice = HubNotice(tone: .error, text: String(localized: "Couldn't open the authentication sheet."))
                    }
                }
            } catch {
                if self.activeStartingCallId == callId {
                    self.activeStartingCallId = nil
                    reportError(error)
                }
            }
        }
    }

    public func cancelLogin() {
        activeStartingCallId = nil
        dismissWebAuthSession()
        let prevCancel = pendingCancelTask
        pendingCancelTask = Task {
            await prevCancel?.value
            await controller.cancelLogin()
        }
    }

    private func completeCustomCallback(_ url: URL) async {
        do {
            try await controller.completeCallbackUrl(callbackUrl: url.absoluteString)
        } catch {
            reportError(error)
        }
    }

    public func logout() {
        authSessionGen &+= 1
        isLoggingOut = true
        isClaimingHandle = false
        showDeleteAccount = false
        deleteAccountError = nil
        notice = nil
        activeStartingCallId = nil
        dismissWebAuthSession()
        Task {
            defer { isLoggingOut = false }
            do {
                if let override = logoutOverride {
                    try await override()
                } else {
                    try await controller.logout()
                }
            } catch {
                reportError(error)
            }
        }
    }

    public func deleteAccount() {
        guard !isDeletingAccount, !isLoggingOut else { return }
        let gen = authSessionGen
        isDeletingAccount = true
        deleteAccountError = nil
        notice = nil
        Task {
            defer { isDeletingAccount = false }
            do {
                if let override = deleteAccountOverride {
                    try await override()
                } else {
                    try await controller.deleteAccount()
                }
                // Rust 側が reply より先に LoggedOut を push して authSessionGen が進むため、
                // 次の新しいログインが始まっているときだけ破棄する。
                if hostState.auth.status == .loggedIn && authSessionGen != gen {
                    return
                }
                authSessionGen &+= 1
                isClaimingHandle = false
                showDeleteAccount = false
                showSelfProfile = false
                activeOtherProfile = nil
                activeStartingCallId = nil
                dismissWebAuthSession()
                notice = HubNotice(
                    tone: .info,
                    text: String(localized: "Your Chronista Hub account and data have been deleted (your shared Creo ID remains).")
                )
            } catch {
                if hostState.auth.status == .loggedIn && authSessionGen != gen {
                    return
                }
                let isLocalWipeError: Bool
                if case AppleFfiError.Storage = error {
                    isLocalWipeError = true
                } else {
                    isLocalWipeError = false
                }
                if isLocalWipeError || hostState.auth.status != .loggedIn {
                    // サーバー削除は完了してログアウト済みだが、端末ローカルファイルの消去に失敗したケース。
                    // `.loggedOut` push より先にエラー reply が届く順序でもシート外 notice に残す。
                    authSessionGen &+= 1
                    isClaimingHandle = false
                    showDeleteAccount = false
                    showSelfProfile = false
                    activeOtherProfile = nil
                    activeStartingCallId = nil
                    dismissWebAuthSession()
                    deleteAccountError = nil
                    notice = HubNotice(tone: .error, text: HubErrorText.describe(error, context: .general))
                } else {
                    deleteAccountError = HubErrorText.describe(error, context: .general)
                }
            }
        }
    }

    // MARK: - Hub Operations

    public func refresh() {
        Task {
            do {
                try await controller.refresh()
            } catch {
                reportError(error)
            }
        }
    }

    public func acceptTerms() {
        guard termsAcceptedDraft, !isAcceptingTerms, !isLoggingOut else { return }
        let gen = authSessionGen
        let requiredVersion = me?.requiredTermsVersion
        isAcceptingTerms = true
        notice = nil
        Task {
            defer {
                if authSessionGen == gen {
                    isAcceptingTerms = false
                }
            }
            do {
                if let override = acceptTermsOverride {
                    try await override(requiredVersion)
                } else {
                    try await controller.acceptTerms(version: requiredVersion)
                }
                guard authSessionGen == gen, hostState.auth.status == .loggedIn, !isLoggingOut else { return }
                termsAcceptedDraft = false
            } catch {
                if authSessionGen == gen && hostState.auth.status == .loggedIn && !isLoggingOut {
                    reportError(error)
                }
            }
        }
    }

    public func claimInitialHandle() {
        let clean = Self.normalizeHandleDraft(handleDraft)
        guard Self.isValidCanonicalHandle(clean), !isClaimingHandle, !isLoggingOut else { return }
        if needsTermsAgreement && !termsAcceptedDraft {
            notice = HubNotice(tone: .error, text: String(localized: "You must agree to the Terms of Service."))
            return
        }
        let mustAcceptTerms = needsTermsAgreement
        let requiredVersion = me?.requiredTermsVersion
        let displayName = onboardingDisplayNameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let gen = authSessionGen
        isClaimingHandle = true
        notice = nil
        Task {
            defer {
                if authSessionGen == gen {
                    isClaimingHandle = false
                }
            }
            do {
                if mustAcceptTerms {
                    if let override = acceptTermsOverride {
                        try await override(requiredVersion)
                    } else {
                        try await controller.acceptTerms(version: requiredVersion)
                    }
                    guard authSessionGen == gen, hostState.auth.status == .loggedIn, !isLoggingOut else { return }
                    termsAcceptedDraft = false
                }
                if let override = claimInitialHandleOverride {
                    try await override(clean)
                } else {
                    try await controller.claimInitialHandle(handle: clean)
                }
                guard authSessionGen == gen, hostState.auth.status == .loggedIn, !isLoggingOut else { return }
                handleDraft = ""
                if !displayName.isEmpty {
                    do {
                        if let override = updateDisplayNameOverride {
                            try await override(displayName)
                        } else {
                            try await controller.updateDisplayName(displayName: displayName)
                        }
                        guard authSessionGen == gen, hostState.auth.status == .loggedIn, !isLoggingOut else { return }
                        onboardingDisplayNameDraft = ""
                    } catch {
                        if authSessionGen == gen && hostState.auth.status == .loggedIn && !isLoggingOut {
                            reportError(error)
                        }
                    }
                }
            } catch {
                if authSessionGen == gen && hostState.auth.status == .loggedIn && !isLoggingOut {
                    reportError(error)
                }
            }
        }
    }

    public func openReportMessage(_ msg: AppleRoomMessage, senderLabel: String) {
        pendingPostReportBlockCandidate = nil
        reportReason = .inappropriate
        reportDetailDraft = ""
        reportTarget = .message(
            roomId: msg.roomId,
            msgId: msg.msgId,
            senderLabel: senderLabel,
            excerpt: msg.body,
            blockCandidate: blockCandidate(for: msg, senderLabel: senderLabel)
        )
    }

    public func openReportUser(usrId: String, label: String, afterDismissingProfile: Bool = false) {
        pendingPostReportBlockCandidate = nil
        reportReason = .harassment
        reportDetailDraft = ""
        let target = ReportSheetTarget.user(usrId: usrId, label: label)
        if afterDismissingProfile {
            pendingReportTargetAfterProfileDismiss = target
            activeOtherProfile = nil
        } else {
            reportTarget = target
        }
    }

    public func consumePendingReportTargetAfterProfileDismiss() {
        guard let target = pendingReportTargetAfterProfileDismiss else { return }
        reportTarget = target
        pendingReportTargetAfterProfileDismiss = nil
    }

    public func consumePendingPostReportBlockCandidate() {
        guard let candidate = pendingPostReportBlockCandidate else { return }
        postReportBlockCandidate = candidate
        pendingPostReportBlockCandidate = nil
    }

    public func submitReport() {
        guard let target = reportTarget, !isSubmittingReport else { return }
        let detail = reportDetailDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        if detail.count > 1000 {
            notice = HubNotice(tone: .error, text: String(localized: "Please keep details within 1,000 characters."))
            return
        }
        let detailOpt = detail.isEmpty ? nil : detail
        let reason = reportReason
        let gen = authSessionGen
        isSubmittingReport = true
        Task {
            defer {
                if authSessionGen == gen {
                    isSubmittingReport = false
                }
            }
            do {
                let receipt: AppleReportReceipt
                let blockNext: BlockCandidate?
                switch target {
                case .message(let roomId, let msgId, _, _, let candidate):
                    if let override = reportMessageOverride {
                        receipt = try await override(roomId, msgId, reason, detailOpt)
                    } else {
                        receipt = try await controller.reportMessage(
                            roomId: roomId,
                            msgId: msgId,
                            reason: reason,
                            detail: detailOpt
                        )
                    }
                    guard authSessionGen == gen else { return }
                    hiddenReportedMessageIds.insert(msgId)
                    blockNext = candidate
                case .user(let usrId, let label):
                    if let override = reportUserOverride {
                        receipt = try await override(usrId, reason, detailOpt)
                    } else {
                        receipt = try await controller.reportUser(
                            user: usrId,
                            reason: reason,
                            detail: detailOpt
                        )
                    }
                    guard authSessionGen == gen else { return }
                    blockNext = BlockCandidate(usrId: usrId, label: label)
                }
                let msg = receipt.duplicate
                    ? String(localized: "This report has already been received (we'll review it within 24 hours).")
                    : String(localized: "Report received (we'll review it within 24 hours).")
                notice = HubNotice(tone: .info, text: msg)
                if reportTarget == target {
                    if let blockNext, !isBlocked(usrId: blockNext.usrId) {
                        pendingPostReportBlockCandidate = blockNext
                    }
                    reportTarget = nil
                    reportDetailDraft = ""
                }
            } catch {
                if authSessionGen == gen {
                    reportError(error)
                }
            }
        }
    }

    public func blockUser(usrId: String, label: String) {
        let gen = authSessionGen
        Task {
            do {
                if let override = blockUserOverride {
                    try await override(usrId)
                } else {
                    try await controller.blockUser(user: usrId)
                }
                guard authSessionGen == gen else { return }
                pendingBlockTarget = nil
                postReportBlockCandidate = nil
                if activeOtherProfile?.id == usrId {
                    activeOtherProfile = nil
                }
                notice = HubNotice(tone: .info, text: String(localized: "Blocked \(label)."))
            } catch {
                if authSessionGen == gen {
                    reportError(error)
                }
            }
        }
    }

    public func unblockUser(usrId: String) {
        let gen = authSessionGen
        Task {
            do {
                if let override = unblockUserOverride {
                    try await override(usrId)
                } else {
                    try await controller.unblockUser(user: usrId)
                }
                guard authSessionGen == gen else { return }
                notice = HubNotice(tone: .info, text: String(localized: "User unblocked."))
            } catch {
                if authSessionGen == gen {
                    reportError(error)
                }
            }
        }
    }

    public func saveDisplayName() {
        let trimmed = displayNameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let nextValue: String? = trimmed.isEmpty ? nil : trimmed
        Task {
            do {
                try await controller.updateDisplayName(displayName: nextValue)
                editingDisplayName = false
            } catch {
                reportError(error)
            }
        }
    }

    private func effectiveStatusText() -> String? {
        let st = statusDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        return st.isEmpty ? nil : st
    }

    public static let maxAudienceGroups = 32

    public static func defaultPresenceGroups(
        orgs: [AppleOrganization],
        rooms: [AppleRoom]
    ) -> [String] {
        var out: [String] = []
        var seen = Set<String>()
        func push(_ id: String) {
            if !id.isEmpty && out.count < maxAudienceGroups && seen.insert(id).inserted {
                out.append(id)
            }
        }
        for org in orgs { push(org.usrId) }
        for room in rooms where room.kind != "direct" { push(room.roomId) }
        for room in rooms where room.kind == "direct" { push(room.roomId) }
        return out
    }

    public struct PresenceExposureSummary: Equatable, Sendable {
        public let visibilityLabel: String
        public let contentLabel: String?
        public let publicPageLabel: String?
        public let hasPendingDraft: Bool
        public let isPublic: Bool
    }

    public var presenceExposure: PresenceExposureSummary {
        let p = snapshot.myPresence
        let committedStatus = (p?.statusText ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let committedApp = (p?.app ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let nextStatus = statusDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasPendingDraft = statusEdited && nextStatus != committedStatus

        let visibilityLabel: String
        let isPublic: Bool
        if let p {
            switch p.visibility {
            case .private:
                visibilityLabel = String(localized: "Only on your device (hidden from others and public pages)")
                isPublic = false
            case .shared:
                let orgMap = Dictionary(uniqueKeysWithValues: snapshot.orgs.map { ($0.usrId, "@\($0.handle)") })
                let roomMap = Dictionary(uniqueKeysWithValues: snapshot.rooms.map { ($0.roomId, "#\($0.name)") })
                let labels = (p.audience?.groups ?? []).compactMap { orgMap[$0] ?? roomMap[$0] }
                if labels.isEmpty {
                    visibilityLabel = String(localized: "Selected audience only (hidden from external and signed-out visitors)")
                } else {
                    let head = labels.prefix(3).joined(separator: ", ")
                    let extra = labels.count > 3 ? String(localized: " and \(labels.count - 3) more") : ""
                    visibilityLabel = String(localized: "Shared with: \(head)\(extra) (hidden from external and signed-out visitors)")
                }
                isPublic = false
            case .public:
                visibilityLabel = String(localized: "Visible to everyone (including signed-out visitors)")
                isPublic = true
            }
        } else {
            visibilityLabel = String(localized: "Hidden from others and public pages")
            isPublic = false
        }

        let contentLabel: String?
        if p != nil {
            var parts: [String] = []
            if !committedStatus.isEmpty { parts.append(String(localized: "\"\(committedStatus)\"")) }
            if !committedApp.isEmpty { parts.append(committedApp) }
            contentLabel = parts.isEmpty ? String(localized: "Presence only (no status text)") : parts.joined(separator: " · ")
        } else {
            contentLabel = nil
        }

        let publicPageLabel: String?
        if let handle = me?.handle, !handle.isEmpty {
            let path = "/@\(handle)"
            switch snapshot.frontDoorShowPresence {
            case .some(true):
                publicPageLabel = isPublic
                    ? String(localized: "\(path): shown on your public page")
                    : String(localized: "\(path): enabled (not shown while non-public)")
            case .some(false):
                publicPageLabel = isPublic
                    ? String(localized: "\(path): hidden on public page (turn on in Settings)")
                    : String(localized: "\(path): hidden on public page")
            case .none:
                publicPageLabel = String(localized: "\(path): manage visibility in Web /settings")
            }
        } else {
            publicPageLabel = nil
        }

        return PresenceExposureSummary(
            visibilityLabel: visibilityLabel,
            contentLabel: contentLabel,
            publicPageLabel: publicPageLabel,
            hasPendingDraft: hasPendingDraft,
            isPublic: isPublic
        )
    }

    public func selectDoor(_ mode: DoorMode) {
        notice = nil
        if mode == .off {
            doorPickerMode = nil
            Task {
                do {
                    try await controller.clearMyPresence()
                } catch {
                    reportError(error)
                }
            }
            return
        }

        if mode == .shared {
            let existing = Self.pruneSharedGroups(
                sharedGroups,
                orgs: snapshot.orgs,
                rooms: snapshot.rooms
            )
            if existing != sharedGroups {
                sharedGroups = existing
            }
            let targetGroups: [String]
            if existing.isEmpty {
                let defaults = Self.defaultPresenceGroups(
                    orgs: snapshot.orgs,
                    rooms: snapshot.rooms
                )
                guard !defaults.isEmpty else {
                    doorPickerMode = .shared
                    notice = HubNotice(
                        tone: .info,
                        text: String(localized: "Join an Organization or Channel to use Shared presence.")
                    )
                    return
                }
                sharedGroups = defaults
                targetGroups = defaults
            } else {
                targetGroups = existing
            }
            doorPickerMode = nil
            let statusText = effectiveStatusText()
            Task {
                do {
                    try await controller.setMyPresence(
                        statusText: statusText,
                        app: nil,
                        visibility: .shared,
                        audienceGroups: targetGroups,
                        audienceUsers: [],
                        audienceMachines: []
                    )
                    statusEdited = false
                } catch {
                    reportError(error)
                }
            }
            return
        }

        guard let vis = mode.ffiVisibility else { return }
        doorPickerMode = nil
        let statusText = effectiveStatusText()
        Task {
            do {
                try await controller.setMyPresence(
                    statusText: statusText,
                    app: nil,
                    visibility: vis,
                    audienceGroups: [],
                    audienceUsers: [],
                    audienceMachines: []
                )
                statusEdited = false
            } catch {
                reportError(error)
            }
        }
    }

    public func toggleSharedGroup(_ groupId: String) {
        let validIds = Set(snapshot.orgs.map(\.usrId) + snapshot.rooms.map(\.roomId))
        var next = Self.pruneSharedGroups(sharedGroups, orgs: snapshot.orgs, rooms: snapshot.rooms)
        if let idx = next.firstIndex(of: groupId) {
            next.remove(at: idx)
        } else if validIds.contains(groupId) {
            next.append(groupId)
        }
        sharedGroups = next
        if !next.isEmpty && currentDoor == .shared {
            let statusText = effectiveStatusText()
            Task {
                do {
                    try await controller.setMyPresence(
                        statusText: statusText,
                        app: nil,
                        visibility: .shared,
                        audienceGroups: next,
                        audienceUsers: [],
                        audienceMachines: []
                    )
                    statusEdited = false
                } catch {
                    reportError(error)
                }
            }
        } else if next.isEmpty {
            doorPickerMode = .shared
        }
    }

    public func submitPresenceText() {
        let door = currentDoor
        let targetVis: AppleVisibility = door.ffiVisibility ?? .private
        let statusText = effectiveStatusText()
        let validShared = Self.pruneSharedGroups(sharedGroups, orgs: snapshot.orgs, rooms: snapshot.rooms)
        if validShared != sharedGroups {
            sharedGroups = validShared
        }
        if targetVis == .shared && validShared.isEmpty {
            notice = HubNotice(
                tone: .info,
                text: String(localized: "Select at least one Organization or Channel to share with.")
            )
            return
        }
        Task {
            do {
                try await controller.setMyPresence(
                    statusText: statusText,
                    app: nil,
                    visibility: targetVis,
                    audienceGroups: targetVis == .shared ? validShared : [],
                    audienceUsers: [],
                    audienceMachines: []
                )
                statusEdited = false
            } catch {
                reportError(error)
            }
        }
    }

    public func submitCreateOrg() {
        let clean = orgHandleDraft
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "^@+", with: "", options: .regularExpression)
        guard !clean.isEmpty else { return }
        let nameTrimmed = orgNameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let displayName: String? = nameTrimmed.isEmpty ? nil : nameTrimmed
        Task {
            do {
                try await controller.createOrg(handle: clean, displayName: displayName)
                orgHandleDraft = ""
                orgNameDraft = ""
                showNewOrg = false
            } catch {
                reportError(error)
            }
        }
    }

    public func toggleManageOrg(_ handle: String) {
        if activeOrgManage == handle {
            activeOrgManage = nil
        } else {
            activeOrgManage = handle
            Task {
                do {
                    try await controller.getOrgDetail(handle: handle)
                } catch {
                    // 黙って捨てると管理カードが「読み込み中…」のまま理由が分からない。
                    reportError(error)
                }
            }
        }
    }

    public func inviteOrgMember(orgHandle: String) {
        let user = orgInviteUserDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !user.isEmpty else { return }
        Task {
            do {
                try await controller.inviteOrgMember(handle: orgHandle, user: user, role: "member")
                orgInviteUserDraft = ""
            } catch {
                reportError(error, context: .invite)
            }
        }
    }

    /// 管理カードの Org 一覧での役割（`snapshot.orgs`）。詳細の取得を待たずに決まるので、フォームがチラつかない。
    public func orgRole(_ orgHandle: String) -> String? {
        snapshot.orgs.first(where: { $0.handle == orgHandle })?.role
    }

    public func canManageOrg(_ orgHandle: String) -> Bool {
        HubOrgRoles.canManage(orgRole(orgHandle))
    }

    /// 管理者が出した招待を取り消す。`user` は ID（表示の @handle ではない）。成功後の詳細は controller が取り直す。
    public func cancelOrgInvite(orgHandle: String, user: String) {
        Task {
            do {
                try await controller.cancelOrgInvite(handle: orgHandle, user: user)
            } catch {
                reportError(error, context: .membership)
            }
        }
    }

    public func acceptOrgInvite(_ handle: String) {
        Task {
            do {
                try await controller.acceptOrgInvite(handle: handle)
            } catch {
                reportError(error, context: .membership)
            }
        }
    }

    public func declineOrgInvite(_ inv: AppleInvite) {
        let handle = inv.orgUser ?? ""
        let user = me?.usrId ?? inv.inviteeUser
        guard !handle.isEmpty else { return }
        Task {
            do {
                try await controller.cancelOrgInvite(handle: handle, user: user)
            } catch {
                reportError(error, context: .membership)
            }
        }
    }

    public func submitCreateRoom() {
        let name = roomNameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        let orgTrimmed = roomOrgDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let org: String? = orgTrimmed.isEmpty ? nil : orgTrimmed
        Task {
            do {
                try await controller.createRoom(name: name, org: org)
                roomNameDraft = ""
                roomOrgDraft = ""
                showNewRoom = false
            } catch {
                reportError(error)
            }
        }
    }

    public func submitCreateField() {
        let title = fieldTitleDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !title.isEmpty else {
            notice = HubNotice(
                tone: .error,
                text: String(localized: "Please enter a Field name.")
            )
            return
        }
        let slug = Self.normalizeFieldSlug(fieldSlugDraft)
        guard slug.isEmpty || Self.isValidFieldSlug(slug) else {
            notice = HubNotice(
                tone: .error,
                text: String(localized: "~slug must use lowercase letters, numbers, and hyphens (starting with a letter or number).")
            )
            return
        }
        let ownerTrimmed = fieldOwnerDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let owner: String? = ownerTrimmed.isEmpty ? nil : ownerTrimmed
        let roomTrimmed = fieldRoomDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let roomId: String? = (!roomTrimmed.isEmpty && eligibleFieldRooms.contains(where: { $0.roomId == roomTrimmed }))
            ? roomTrimmed
            : nil
        let visibility = fieldVisibilityDraft
        Task {
            do {
                try await controller.createField(
                    handle: owner,
                    slug: slug,
                    title: title,
                    description: nil,
                    visibility: visibility,
                    roomId: roomId
                )
                fieldTitleDraft = ""
                fieldSlugDraft = ""
                fieldOwnerDraft = ""
                fieldVisibilityDraft = .private
                fieldRoomDraft = ""
                showNewField = false
            } catch {
                reportError(error)
            }
        }
    }

    public func deleteField(_ field: String) {
        let trimmed = field.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        Task {
            do {
                try await controller.deleteField(field: trimmed)
            } catch {
                reportError(error)
            }
        }
    }

    public func openFieldInBrowser(_ canonicalAddress: String) {
        do {
            let validated = try controller.fieldVenueUrl(canonicalAddress: canonicalAddress)
            guard let url = URL(string: validated) else { return }
            UIApplication.shared.open(url)
        } catch {
            reportError(error)
        }
    }

    public func acceptRoomInvite(_ roomId: String) {
        guard !roomId.isEmpty else { return }
        Task {
            do {
                try await controller.acceptRoomInvite(roomId: roomId)
            } catch {
                reportError(error, context: .membership)
            }
        }
    }

    public func declineRoomInvite(_ inv: AppleInvite) {
        let roomId = inv.roomId ?? ""
        let user = me?.usrId ?? inv.inviteeUser
        guard !roomId.isEmpty else { return }
        Task {
            do {
                try await controller.cancelRoomInvite(roomId: roomId, user: user)
            } catch {
                reportError(error, context: .membership)
            }
        }
    }

    public func selectMachine(_ machineId: String?) {
        machineEnrollRoomDraft = ""
        if let machineId, activeMachineId == machineId {
            activeMachineId = nil
        } else {
            activeMachineId = machineId
        }
    }

    public func copyMachineValue(_ value: String, key: String) {
        UIPasteboard.general.string = value
        copiedMachineToken = key
        Task {
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            if copiedMachineToken == key {
                copiedMachineToken = nil
            }
        }
    }

    public func openChannelForMachine(roomId: String, handle: String?) {
        activeMachineId = nil
        showCustomTarget = false
        if let handle, !handle.isEmpty {
            targetAgentMachine = false
            selectedMachineHandle = handle
        } else {
            selectedMachineHandle = nil
            targetAgentMachine = true
        }
        selectRoom(roomId)
    }

    public func enrollMachineInRoom(nodeId: String, roomId: String) {
        let cleanNode = nodeId.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanRoom = roomId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanNode.isEmpty, !cleanRoom.isEmpty else { return }
        Task {
            do {
                try await controller.addMachine(roomId: cleanRoom, nodeId: cleanNode)
                machineEnrollRoomDraft = ""
            } catch {
                reportError(error)
            }
        }
    }

    public func selectRoom(_ roomId: String?) {
        if roomId != nil {
            activeMachineId = nil
        }
        if roomId == nil {
            showRoomDetail = false
        }
        Task {
            do {
                try await controller.selectRoom(roomId: roomId)
            } catch {
                reportError(error)
            }
        }
    }

    public static func isSoleIndependentRoom(room: AppleRoom?, detail: AppleRoomDetail?) -> Bool {
        guard let room, room.orgUser == nil,
              let detail, detail.room.roomId == room.roomId else {
            return false
        }
        return detail.members.count <= 1
    }

    public func openRoomDetail() {
        guard let roomId = activeRoom?.roomId else { return }
        showRoomDetail = true
        Task {
            do {
                try await controller.getRoomDetail(roomId: roomId)
            } catch {
                reportError(error)
            }
        }
    }

    public func sendCurrentMessage() {
        guard let roomId = activeRoom?.roomId else { return }
        guard !sendingRoomIds.contains(roomId) else { return }
        let rawDraft = messageDraft
        let body = rawDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return }
        let target = HubDisplayNames.resolveMessageTarget(
            explicitTarget: activeTarget,
            body: body,
            enrolledHandles: activeRoomMachineHandles
        )
        let sentGen = authSessionGen
        sendingRoomIds.insert(roomId)
        messageDraft = ""
        roomMessageDrafts[roomId] = ""
        Task {
            defer {
                if self.authSessionGen == sentGen {
                    self.sendingRoomIds.remove(roomId)
                }
            }
            do {
                if let sendMessageOverride {
                    try await sendMessageOverride(roomId, body, target)
                } else {
                    try await controller.sendMessage(roomId: roomId, body: body, target: target)
                }
            } catch {
                guard self.authSessionGen == sentGen,
                      self.hostState.auth.status == .loggedIn else {
                    return
                }
                reportError(error)
                if self.lastDraftRoomId == roomId {
                    if self.messageDraft.isEmpty {
                        self.messageDraft = rawDraft
                        self.roomMessageDrafts[roomId] = rawDraft
                    }
                } else if (self.roomMessageDrafts[roomId] ?? "").isEmpty {
                    self.roomMessageDrafts[roomId] = rawDraft
                }
            }
        }
    }

    public func deleteMessage(_ msg: AppleRoomMessage) {
        Task {
            do {
                try await controller.deleteMessage(roomId: msg.roomId, msgId: msg.msgId)
            } catch {
                reportError(error)
            }
        }
    }

    public func inviteRoomMember() {
        guard let roomId = activeRoom?.roomId else { return }
        let user = roomInviteDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !user.isEmpty else { return }
        Task {
            do {
                try await controller.inviteRoomMember(roomId: roomId, user: user)
                roomInviteDraft = ""
            } catch {
                reportError(error, context: .invite)
            }
        }
    }

    public func addMachineToActiveRoom(_ nodeId: String) {
        guard let roomId = activeRoom?.roomId else { return }
        let trimmed = nodeId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        Task {
            do {
                try await controller.addMachine(roomId: roomId, nodeId: trimmed)
                if trimmed == machineNodeDraft.trimmingCharacters(in: .whitespacesAndNewlines) {
                    machineNodeDraft = ""
                }
            } catch {
                reportError(error)
            }
        }
    }

    public func removeMachineFromActiveRoom(_ nodeId: String) {
        guard let roomId = activeRoom?.roomId else { return }
        Task {
            do {
                try await controller.removeMachine(roomId: roomId, nodeId: nodeId)
            } catch {
                reportError(error)
            }
        }
    }

    public func leaveActiveRoom() async -> Bool {
        guard let roomId = activeRoom?.roomId, let usrId = me?.usrId else { return false }
        do {
            try await controller.removeRoomMember(roomId: roomId, user: usrId)
            showRoomDetail = false
            try? await controller.selectRoom(roomId: nil)
            return true
        } catch {
            reportError(error, context: .membership)
            return false
        }
    }
}
