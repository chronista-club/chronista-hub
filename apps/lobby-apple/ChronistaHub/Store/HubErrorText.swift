import Foundation

/// Hub の拒否（`hub: conflict` など。サーバー `RoomFault` の Display）を、画面に出せる日本語にする。
///
/// 同じ `conflict` でも招待なら「既メンバー・招待済み」、Org 作成なら handle 重複なので、
/// 失敗したコマンドの文脈なしには言い換えない。知らないメッセージは手がかりを消さないよう素通しする。
/// Desktop 側 `describeHubError`（`apps/lobby-desktop/ui/src/bridge.ts`）と同じ表。
enum HubErrorText {
    enum Context {
        /// Org / Room に @handle を招く。
        case invite
        /// 参加・辞退・取消・除名。
        case membership
        /// それ以外（Org 作成など）。
        case general
    }

    static var forbidden: String {
        String(localized: "You don't have permission for this action.")
    }
    static var notFound: String {
        String(localized: "The target group or invite could not be found.")
    }

    static func describe(_ raw: String, context: Context) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = trimmed.lowercased()
        if lower.hasPrefix("hub:") {
            let code = lower.dropFirst("hub:".count)
                .trimmingCharacters(in: .whitespacesAndNewlines)
                .replacingOccurrences(of: "_", with: " ")
            switch code {
            case "forbidden":
                return forbidden
            case "not found":
                return context == .general ? trimmed : notFound
            case "conflict":
                switch context {
                case .invite: return String(localized: "Already a member or invited.")
                case .membership: return String(localized: "This action isn't available in the current state.")
                case .general: return trimmed
                }
            case "invalid request", "bad request":
                return context == .invite
                    ? String(localized: "User not found. Please check the @handle.")
                    : trimmed
            case "handle is taken or reserved":
                return String(localized: "This @handle is already taken or reserved. Please try another.")
            case "handle already set; use /settings to rename":
                return String(localized: "Your @handle is already set. You can change it in /settings.")
            case "message rejected by content filter":
                return String(localized: "Message couldn't be sent because it contains disallowed content or characters.")
            case "message rate limit exceeded":
                return String(localized: "You're sending messages too quickly. Please wait a moment and try again.")
            case "report rate limit exceeded":
                return String(localized: "You've reached the report limit. Please try again later.")
            default:
                return trimmed
            }
        }
        return describeClientError(trimmed, lower: lower)
    }

    static func describe(_ error: Error, context: Context = .general) -> String {
        if let ffiErr = error as? AppleFfiError {
            switch ffiErr {
            case .InvalidConfig:
                return String(localized: "Invalid configuration.")
            case .InvalidUrl:
                return String(localized: "Action canceled because the URL can't be opened.")
            case .InvalidState(let message):
                let lower = message.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                if lower.contains("already logged in") {
                    return String(localized: "You're already signed in.")
                }
                return String(localized: "This action isn't available in the current state.")
            case .Auth(let message):
                return describeClientError(message.trimmingCharacters(in: .whitespacesAndNewlines), lower: message.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(), defaultAuth: true)
            case .Storage(let message):
                let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
                return describeClientError(trimmed, lower: trimmed.lowercased(), defaultStorage: true)
            case .Rpc(let message):
                return describe(message, context: context)
            }
        }
        return describe(error.localizedDescription, context: context)
    }

    private static func describeClientError(
        _ trimmed: String,
        lower: String,
        defaultAuth: Bool = false,
        defaultStorage: Bool = false
    ) -> String {
        if lower.hasPrefix("account deleted on server, but failed to clear local files") {
            let detail = trimmed.split(separator: ":", maxSplits: 1)
                .dropFirst()
                .first?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if detail.isEmpty {
                return String(localized: "Your account was deleted on the server, but local files could not be cleared.")
            }
            return String(localized: "Your account was deleted on the server, but local files could not be cleared (\(detail)).")
        }
        if lower == "offline" || lower.contains("not connected") || lower == "not logged in" {
            return String(localized: "You're offline. Please reconnect and try again.")
        }
        if lower.contains("timed out") || lower.contains("timeout") {
            return String(localized: "The connection or request timed out. Please wait a moment and try again.")
        }
        if lower.contains("login canceled") || lower.contains("login cancelled") || lower == "canceled" || lower == "cancelled" {
            return String(localized: "Sign-in was canceled.")
        }
        if lower.contains("authorization denied") {
            return String(localized: "Sign-in wasn't permitted. Please try again.")
        }
        if lower.contains("authorization callback has no code") {
            return String(localized: "Couldn't retrieve the authorization code. Please sign in again.")
        }
        if lower.contains("callback does not match redirect_uri") {
            return String(localized: "The sign-in callback URL didn't match. Please try again.")
        }
        if lower.contains("ignored stale callback state") || lower.contains("state mismatch") {
            return String(localized: "Couldn't verify the sign-in state. Please try again.")
        }
        if lower.contains("login required")
            || lower.hasPrefix("authentication error:")
            || lower.hasPrefix("auth:")
            || lower.contains("authentication denied")
            || lower.contains("token endpoint http")
        {
            return String(localized: "Authentication failed or your session expired. Please sign in again.")
        }
        if lower.contains("token endpoint transport")
            || lower.hasPrefix("transport:")
            || lower.contains("connect failed")
            || lower.contains("connection refused")
            || lower.contains("connection closed")
        {
            return String(localized: "Couldn't connect to the server. Please check your network and try again.")
        }
        if lower.hasPrefix("presence restore:") {
            return String(localized: "Couldn't sync your presence status. Please try again later.")
        }
        if lower.hasPrefix("storage error:")
            || lower.hasPrefix("store:")
            || lower.hasPrefix("presence prefs write:")
            || lower.hasPrefix("presence prefs read:")
            || lower.contains("failed to open cursors.json")
            || lower.contains("failed to open presence-prefs.json")
            || lower.contains("keychain ")
        {
            return String(localized: "Couldn't save local data on this device. Please check available storage.")
        }
        if lower.hasPrefix("invalid url:") {
            return String(localized: "Action canceled because the URL can't be opened.")
        }
        if lower.hasPrefix("invalid configuration:") || lower.hasPrefix("invalid oidc config:") {
            return String(localized: "Invalid configuration.")
        }
        if lower.hasPrefix("access to room ") && lower.contains("was revoked") {
            return String(localized: "You don't have access to this Channel.")
        }
        if lower.hasPrefix("invalid input:") {
            return String(localized: "Please check your input.")
        }
        if lower.hasPrefix("invalid state:")
            || lower.contains("controller is shut down")
            || lower.contains("session stopped")
            || lower.contains("lobby engine is shut down")
        {
            if lower.contains("already logged in") {
                return String(localized: "You're already signed in.")
            }
            return String(localized: "This action isn't available in the current state.")
        }
        if defaultAuth {
            return String(localized: "Authentication failed or your session expired. Please sign in again.")
        }
        if defaultStorage {
            return String(localized: "Couldn't save local data on this device. Please check available storage.")
        }
        return trimmed
    }
}

/// Org 内の役割と、管理 UI（招待フォーム・取消）を出してよいか。
enum HubOrgRoles {
    static func canManage(_ role: String?) -> Bool {
        role == "owner" || role == "admin"
    }
}
