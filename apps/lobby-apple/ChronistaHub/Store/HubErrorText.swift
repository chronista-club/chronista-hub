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

    static let forbidden = "この操作を行う権限がありません"
    static let notFound = "対象のグループまたは招待が見つかりません"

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
                case .invite: return "すでにメンバー、または招待済みです"
                case .membership: return "現在の状態ではこの操作を行えません"
                case .general: return trimmed
                }
            case "invalid request", "bad request":
                return context == .invite
                    ? "指定したユーザーが見つかりません（@handle を確認してください）"
                    : trimmed
            case "handle is taken or reserved":
                return "この @handle はすでに使われているか予約されています。別の候補をお試しください。"
            case "handle already set; use /settings to rename":
                return "@handle はすでに設定されています。変更は設定画面（/settings）から行えます。"
            case "message rejected by content filter":
                return "不適切な表現または使用できない文字が含まれているため送信できませんでした。"
            case "message rate limit exceeded":
                return "短時間に送信しすぎています。少し待ってからお試しください。"
            case "report rate limit exceeded":
                return "通報の送信回数が上限に達しました。しばらくしてからお試しください。"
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
                return "設定内容に誤りがあります。"
            case .InvalidUrl:
                return "開けない URL のため操作を中止しました。"
            case .InvalidState(let message):
                let lower = message.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                if lower.contains("already logged in") {
                    return "すでにログインしています。"
                }
                return "現在の状態ではこの操作を行えません。"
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
                return "サーバー上のアカウント削除は完了しましたが、端末内ファイルの消去に失敗しました。"
            }
            return "サーバー上のアカウント削除は完了しましたが、端末内ファイルの消去に失敗しました（\(detail)）。"
        }
        if lower == "offline" || lower.contains("not connected") || lower == "not logged in" {
            return "現在オフラインです。再接続してからもう一度お試しください。"
        }
        if lower.contains("timed out") || lower.contains("timeout") {
            return "接続または応答がタイムアウトしました。少し待ってからもう一度お試しください。"
        }
        if lower.contains("login canceled") || lower.contains("login cancelled") || lower == "canceled" || lower == "cancelled" {
            return "ログインをキャンセルしました。"
        }
        if lower.contains("authorization denied") {
            return "ログインが許可されませんでした。もう一度お試しください。"
        }
        if lower.contains("authorization callback has no code") {
            return "認証コードを取得できませんでした。もう一度ログインしてください。"
        }
        if lower.contains("callback does not match redirect_uri") {
            return "ログインのコールバック先が一致しませんでした。もう一度お試しください。"
        }
        if lower.contains("ignored stale callback state") || lower.contains("state mismatch") {
            return "ログインの有効確認に失敗しました。もう一度お試しください。"
        }
        if lower.contains("login required")
            || lower.hasPrefix("authentication error:")
            || lower.hasPrefix("auth:")
            || lower.contains("authentication denied")
            || lower.contains("token endpoint http")
        {
            return "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"
        }
        if lower.contains("token endpoint transport")
            || lower.hasPrefix("transport:")
            || lower.contains("connect failed")
            || lower.contains("connection refused")
            || lower.contains("connection closed")
        {
            return "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。"
        }
        if lower.hasPrefix("presence restore:") {
            return "在席状態の同期に失敗しました。しばらくしてからもう一度お試しください。"
        }
        if lower.hasPrefix("storage error:")
            || lower.hasPrefix("store:")
            || lower.hasPrefix("presence prefs write:")
            || lower.hasPrefix("presence prefs read:")
            || lower.contains("failed to open cursors.json")
            || lower.contains("failed to open presence-prefs.json")
            || lower.contains("keychain ")
        {
            return "端末内のデータ保存に失敗しました。空き容量を確認してください。"
        }
        if lower.hasPrefix("invalid url:") {
            return "開けない URL のため操作を中止しました。"
        }
        if lower.hasPrefix("invalid configuration:") || lower.hasPrefix("invalid oidc config:") {
            return "設定内容に誤りがあります。"
        }
        if lower.hasPrefix("access to room ") && lower.contains("was revoked") {
            return "この Channel へのアクセス権がありません。"
        }
        if lower.hasPrefix("invalid input:") {
            return "入力内容を確認してください。"
        }
        if lower.hasPrefix("invalid state:")
            || lower.contains("controller is shut down")
            || lower.contains("session stopped")
            || lower.contains("lobby engine is shut down")
        {
            if lower.contains("already logged in") {
                return "すでにログインしています。"
            }
            return "現在の状態ではこの操作を行えません。"
        }
        if defaultAuth {
            return "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"
        }
        if defaultStorage {
            return "端末内のデータ保存に失敗しました。空き容量を確認してください。"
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
