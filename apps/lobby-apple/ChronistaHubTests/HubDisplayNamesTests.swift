import XCTest
@testable import ChronistaHub

final class HubDisplayNamesTests: XCTestCase {
    private func message(
        senderId: String,
        kind: AppleSenderKind = .human,
        handle: String? = nil
    ) -> AppleRoomMessage {
        AppleRoomMessage(
            msgId: "msg_1",
            roomId: "rm_1",
            seq: 1,
            senderKind: kind,
            senderId: senderId,
            body: "hi",
            target: nil,
            deleted: false,
            createdAt: "2026-12-24T00:00:00Z",
            deletedAt: nil,
            senderHandle: handle
        )
    }

    private func me(_ usrId: String, handle: String?) -> AppleMeProfile {
        AppleMeProfile(
            usrId: usrId,
            handle: handle,
            displayName: nil,
            canonicalPath: nil,
            creoSub: nil,
            handleChangedAt: nil,
            reservedHandle: nil,
            termsAcceptedAt: nil,
            termsVersion: nil,
            requiredTermsVersion: nil
        )
    }

    private func member(_ usrId: String, handle: String?) -> AppleMember {
        AppleMember(memberUser: usrId, role: "member", joinedAt: "t", memberHandle: handle)
    }

    private func invite(
        orgUser: String? = nil,
        roomId: String? = nil,
        orgHandle: String? = nil,
        roomName: String? = nil,
        inviterHandle: String? = nil,
        inviteeHandle: String? = nil
    ) -> AppleInvite {
        AppleInvite(
            orgUser: orgUser,
            roomId: roomId,
            inviteeUser: "usr_me",
            inviterUser: "usr_alice",
            role: nil,
            createdAt: "t",
            orgHandle: orgHandle,
            roomName: roomName,
            inviterHandle: inviterHandle,
            inviteeHandle: inviteeHandle
        )
    }

    func testSenderPrefersHubHandleOverEverything() {
        let msg = message(senderId: "usr_bob", handle: "bob")
        XCTAssertEqual(
            HubDisplayNames.sender(msg, me: me("usr_bob", handle: "old"), members: []),
            "@bob"
        )
    }

    func testSenderFallsBackToMeThenMembersThenId() {
        let members = [member("usr_carol", handle: "carol")]
        XCTAssertEqual(
            HubDisplayNames.sender(message(senderId: "usr_me"), me: me("usr_me", handle: "mako"), members: members),
            "@mako"
        )
        XCTAssertEqual(
            HubDisplayNames.sender(message(senderId: "usr_carol"), me: me("usr_me", handle: "mako"), members: members),
            "@carol"
        )
        XCTAssertEqual(
            HubDisplayNames.sender(message(senderId: "usr_XXX"), me: nil, members: members),
            "usr_XXX"
        )
        XCTAssertEqual(
            HubDisplayNames.sender(message(senderId: "usr_carol", handle: ""), me: nil, members: []),
            "usr_carol"
        )
    }

    func testMachineSenderIsNeverResolvedAsAHuman() {
        let msg = message(senderId: "usr_me", kind: .machine)
        XCTAssertEqual(HubDisplayNames.sender(msg, me: me("usr_me", handle: "mako"), members: []), "usr_me")
    }

    func testMachineSenderResolvesHandleAndRoomMachineHandles() {
        let withSenderHandle = message(senderId: "nd_mac", kind: .machine, handle: "mito-mac.local")
        XCTAssertEqual(
            HubDisplayNames.sender(withSenderHandle, me: nil, members: []),
            "@mito-mac.local"
        )
        let fallbackToRoomDetail = message(senderId: "nd_mba", kind: .machine)
        XCTAssertEqual(
            HubDisplayNames.sender(
                fallbackToRoomDetail,
                me: nil,
                members: [],
                machineHandles: ["nd_mba": "mito-mba.local"]
            ),
            "@mito-mba.local"
        )
        XCTAssertEqual(
            HubDisplayNames.enrolledMachine("nd_mac", machineHandles: ["nd_mac": "mito-mac.local"]),
            "@mito-mac.local (nd_mac)"
        )
        XCTAssertEqual(
            HubDisplayNames.enrolledMachine("nd_unknown", machineHandles: [:]),
            "nd_unknown"
        )
    }

    func testResolveMessageTargetMapsEnrolledMachinesAndIgnoresHumans() {
        let handles = HubDisplayNames.enrolledMachineHandles(
            machines: ["nd_1", "nd_2"],
            machineHandles: ["nd_1": "mito-mac.local", "nd_2": "mito-mba.local"]
        )
        XCTAssertEqual(handles, ["mito-mac.local", "mito-mba.local"])
        XCTAssertEqual(
            HubDisplayNames.resolveMessageTarget(
                explicitTarget: "agent@mito-mac.local",
                body: "@mito-mba hi",
                enrolledHandles: handles
            ),
            "agent@mito-mac.local"
        )
        XCTAssertEqual(
            HubDisplayNames.resolveMessageTarget(
                explicitTarget: nil,
                body: "@machine 状況は？",
                enrolledHandles: handles
            ),
            "agent@machine"
        )
        XCTAssertEqual(
            HubDisplayNames.resolveMessageTarget(
                explicitTarget: nil,
                body: "@mito-mac.local ビルドして",
                enrolledHandles: handles
            ),
            "agent@mito-mac.local"
        )
        XCTAssertEqual(
            HubDisplayNames.resolveMessageTarget(
                explicitTarget: nil,
                body: "@mito-mba バッテリーは？",
                enrolledHandles: handles
            ),
            "agent@mito-mba.local"
        )
        XCTAssertNil(
            HubDisplayNames.resolveMessageTarget(
                explicitTarget: nil,
                body: "@carol こんにちは",
                enrolledHandles: handles
            )
        )
    }

    func testMemberPrefersHandleThenMeThenId() {
        XCTAssertEqual(HubDisplayNames.member(member("usr_a", handle: "alice"), me: nil), "@alice")
        XCTAssertEqual(HubDisplayNames.member(member("usr_me", handle: nil), me: me("usr_me", handle: "mako")), "@mako")
        XCTAssertEqual(HubDisplayNames.member(member("usr_x", handle: nil), me: nil), "usr_x")
    }

    func testInviteTrayPrefersOrgHandleAndRoomNameWithInviter() {
        let org = invite(orgUser: "usr_org", orgHandle: "studio", inviterHandle: "alice")
        XCTAssertEqual(HubDisplayNames.orgInvite(org), "@studio")
        XCTAssertEqual(HubDisplayNames.inviter(org), "@alice")
        let room = invite(roomId: "rm_1", roomName: "Studio")
        XCTAssertEqual(HubDisplayNames.roomInvite(room), "Studio")
        XCTAssertNil(HubDisplayNames.inviter(room))
    }

    func testInviteTrayFallsBackToIdsOnOlderServers() {
        XCTAssertEqual(HubDisplayNames.orgInvite(invite(orgUser: "usr_org")), "usr_org")
        XCTAssertEqual(HubDisplayNames.roomInvite(invite(roomId: "rm_1", roomName: "")), "rm_1")
    }

    func testInviteePrefersHandleThenId() {
        // 管理カードの「招待中」一覧。相手の ID は取消コマンドにだけ使う。
        XCTAssertEqual(HubDisplayNames.invitee(invite(orgUser: "usr_org", inviteeHandle: "bob")), "@bob")
        XCTAssertEqual(HubDisplayNames.invitee(invite(orgUser: "usr_org", inviteeHandle: "")), "usr_me")
        XCTAssertEqual(HubDisplayNames.invitee(invite(orgUser: "usr_org")), "usr_me")
    }

    func testDeletedHumanSenderShowsLocalizedPlaceholder() {
        let deleted = message(senderId: "deleted", kind: .human)
        let expected = Bundle.main.localizedString(forKey: "Deleted user", value: "Deleted user", table: nil)
        XCTAssertEqual(HubDisplayNames.sender(deleted, me: nil, members: []), expected)
        let machine = message(senderId: "deleted", kind: .machine)
        XCTAssertEqual(HubDisplayNames.sender(machine, me: nil, members: []), "deleted")
    }

    func testRoleLocalizesKnownRolesAndPassesThroughUnknown() {
        let loc = { (key: String) in Bundle.main.localizedString(forKey: key, value: key, table: nil) }
        XCTAssertEqual(HubDisplayNames.role("owner"), loc("Owner"))
        XCTAssertEqual(HubDisplayNames.role("ADMIN"), loc("Admin"))
        XCTAssertEqual(HubDisplayNames.role("member"), loc("Member"))
        XCTAssertEqual(HubDisplayNames.role("guest"), "guest")
    }
}
