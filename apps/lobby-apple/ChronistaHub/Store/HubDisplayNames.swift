import Foundation

/// 在席している他人の表示名（表示専用）。名前が分からなくても生の `usr_...` は出さない。
struct HumanIdentity: Equatable, Sendable {
    let displayName: String?
    let handle: String?

    /// カードの名前を正とし、handle が無いとき（旧 Hub）だけ `fallbackHandle` で補う。
    init(displayName: String?, handle: String?, fallbackHandle: String? = nil) {
        self.displayName = HubDisplayNames.trimmed(displayName)
        self.handle = HubDisplayNames.trimmed(handle) ?? fallbackHandle
    }

    /// `People` の 1 行表示。
    var label: String {
        guard let displayName, let handle else { return primary }
        return "\(displayName) (@\(handle))"
    }

    /// プロフィールの 1 行目。
    var primary: String {
        displayName ?? HubDisplayNames.at(handle) ?? String(localized: "Unnamed")
    }

    /// プロフィールの 2 行目。1 行目が表示名のときだけ `@handle` を添える。
    var secondary: String? {
        displayName == nil ? nil : HubDisplayNames.at(handle)
    }

    @MainActor
    var initials: String {
        HubStore.avatarInitials(displayName: displayName, handle: handle, fallbackId: "")
    }
}

/// 画面に出す名前の解決（表示専用）。
///
/// `senderId` / `memberUser` / `orgUser` / `roomId` はコマンド・認可・同一性判定の正本なので触らない。
/// 表示だけ Hub が添えた `@handle` / Room 名 → 手元で分かる名前（自分・メンバー一覧）→ ID の順に解決する。
/// 旧サーバー（protocol 0.13 以前）では添え名が `nil` で届くため、最後は必ず ID に落ちる。
enum HubDisplayNames {
    static func trimmed(_ value: String?) -> String? {
        guard let value = value?.trimmingCharacters(in: .whitespacesAndNewlines),
              !value.isEmpty else { return nil }
        return value
    }

    /// 空でない handle を `@handle` にする。
    static func at(_ handle: String?) -> String? {
        guard let handle, !handle.isEmpty else { return nil }
        return "@\(handle)"
    }

    static func sender(
        _ msg: AppleRoomMessage,
        me: AppleMeProfile?,
        members: [AppleMember],
        machineHandles: [String: String] = [:]
    ) -> String {
        if let name = at(msg.senderHandle) { return name }
        guard msg.senderKind == .human else {
            return at(machineHandles[msg.senderId]) ?? msg.senderId
        }
        if msg.senderId == "deleted" { return String(localized: "Deleted user") }
        if let me, me.usrId == msg.senderId, let name = at(me.handle) { return name }
        if let name = at(members.first(where: { $0.memberUser == msg.senderId })?.memberHandle) {
            return name
        }
        return msg.senderId
    }

    static func enrolledMachine(_ nodeId: String, machineHandles: [String: String]) -> String {
        if let handle = at(machineHandles[nodeId]) {
            return "\(handle) (\(nodeId))"
        }
        return nodeId
    }

    static func enrolledMachineHandles(
        machines: [String],
        machineHandles: [String: String]
    ) -> [String] {
        var seen = Set<String>()
        var out: [String] = []
        for nodeId in machines {
            guard let raw = machineHandles[nodeId]?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !raw.isEmpty,
                  seen.insert(raw).inserted else {
                continue
            }
            out.append(raw)
        }
        return out
    }

    static func resolveMessageTarget(
        explicitTarget: String?,
        body: String,
        enrolledHandles: [String]
    ) -> String? {
        if let explicit = explicitTarget?.trimmingCharacters(in: .whitespacesAndNewlines),
           !explicit.isEmpty {
            return explicit
        }
        let trimmed = body.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("@") else { return nil }
        let afterAt = trimmed.dropFirst()
        let tokenSub = afterAt.prefix { !$0.isWhitespace }
        guard !tokenSub.isEmpty else { return nil }
        let token = tokenSub.lowercased()
        if token == "machine" { return "agent@machine" }
        if let exact = enrolledHandles.first(where: { $0.lowercased() == token }) {
            return "agent@\(exact)"
        }
        let byShort = enrolledHandles.filter { handle in
            handle.split(separator: ".", maxSplits: 1, omittingEmptySubsequences: false)
                .first?
                .lowercased() == token
        }
        return byShort.count == 1 ? "agent@\(byShort[0])" : nil
    }

    static func member(_ member: AppleMember, me: AppleMeProfile?) -> String {
        if let name = at(member.memberHandle) { return name }
        if let me, me.usrId == member.memberUser, let name = at(me.handle) { return name }
        return member.memberUser
    }

    /// Org 招待トレイの見出し（`@orgHandle`、無ければ ID）。
    static func orgInvite(_ inv: AppleInvite) -> String {
        at(inv.orgHandle) ?? inv.orgUser ?? ""
    }

    /// Channel 招待トレイの見出し（Channel 名、無ければ ID）。
    static func roomInvite(_ inv: AppleInvite) -> String {
        if let name = inv.roomName, !name.isEmpty { return name }
        return inv.roomId ?? ""
    }

    /// 管理カードの「招待中」一覧の相手（`inviteeHandle`、無ければ ID）。取消コマンドは ID を使う。
    static func invitee(_ inv: AppleInvite) -> String {
        at(inv.inviteeHandle) ?? inv.inviteeUser
    }

    /// 招待元（handle があるときだけ控えめに併記する）。
    static func inviter(_ inv: AppleInvite) -> String? {
        at(inv.inviterHandle)
    }

    static func role(_ raw: String) -> String {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "owner": return String(localized: "Owner")
        case "admin": return String(localized: "Admin")
        case "member": return String(localized: "Member")
        default: return raw
        }
    }
}
