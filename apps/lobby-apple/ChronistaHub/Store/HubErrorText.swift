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
        guard trimmed.lowercased().hasPrefix("hub:") else { return trimmed }
        let code = trimmed.dropFirst("hub:".count)
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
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
}

/// Org 内の役割と、管理 UI（招待フォーム・取消）を出してよいか。
enum HubOrgRoles {
    static func canManage(_ role: String?) -> Bool {
        role == "owner" || role == "admin"
    }
}
