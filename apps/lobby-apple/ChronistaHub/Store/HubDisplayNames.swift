import Foundation

/// 画面に出す名前の解決（表示専用）。
///
/// `senderId` / `memberUser` / `orgUser` / `roomId` はコマンド・認可・同一性判定の正本なので触らない。
/// 表示だけ Hub が添えた `@handle` / Room 名 → 手元で分かる名前（自分・メンバー一覧）→ ID の順に解決する。
/// 旧サーバー（protocol 0.13 以前）では添え名が `nil` で届くため、最後は必ず ID に落ちる。
enum HubDisplayNames {
    /// 空でない handle を `@handle` にする。
    static func at(_ handle: String?) -> String? {
        guard let handle, !handle.isEmpty else { return nil }
        return "@\(handle)"
    }

    static func sender(
        _ msg: AppleRoomMessage,
        me: AppleMeProfile?,
        members: [AppleMember]
    ) -> String {
        if let name = at(msg.senderHandle) { return name }
        guard msg.senderKind == .human else { return msg.senderId }
        if let me, me.usrId == msg.senderId, let name = at(me.handle) { return name }
        if let name = at(members.first(where: { $0.memberUser == msg.senderId })?.memberHandle) {
            return name
        }
        return msg.senderId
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

    /// Room 招待トレイの見出し（Room 名、無ければ ID）。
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
}
