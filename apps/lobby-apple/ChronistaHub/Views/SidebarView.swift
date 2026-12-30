import CreoUI
import SwiftUI

public enum SidebarSection: String, CaseIterable, Equatable, Sendable {
    case people
    case machines
    case fields
    case channels
    case organizations

    public var systemImage: String {
        switch self {
        case .people: return "person.2"
        case .machines: return "cpu"
        case .fields: return "cube.transparent"
        case .channels: return "bubble.left"
        case .organizations: return "person.2.circle"
        }
    }

    public var title: String {
        switch self {
        case .people: return "People"
        case .machines: return "Machines"
        case .fields: return "Fields"
        case .channels: return "Channels"
        case .organizations: return "Organizations"
        }
    }

    public func headerTitle(count: Int) -> String {
        "\(title) (\(count))"
    }

    public static func visibleSections(fieldsEnabled: Bool) -> [SidebarSection] {
        if fieldsEnabled {
            return [.people, .machines, .fields, .channels, .organizations]
        }
        return [.people, .machines, .channels, .organizations]
    }
}

struct SidebarView: View {
    @ObservedObject var store: HubStore
    var scrollable: Bool = true
    @Environment(\.creoTheme) private var theme

    var body: some View {
        Group {
            if scrollable {
                ScrollView {
                    contentStack
                }
            } else {
                contentStack
            }
        }
        .background(theme.surfaceBgSubtle.opacity(0.55))
    }

    private var contentStack: some View {
        VStack(alignment: .leading, spacing: CreoUITokens.spacingM) {
            ForEach(store.visibleSidebarSections, id: \.self) { section in
                sectionView(for: section)
            }
        }
        .padding(CreoUITokens.spacingM)
    }

    @ViewBuilder
    private func sectionView(for section: SidebarSection) -> some View {
        switch section {
        case .people:
            peopleSection
        case .machines:
            machinesSection
        case .fields:
            fieldsSection
        case .channels:
            channelsSection
        case .organizations:
            organizationsSection
        }
    }

    private func sectionHeaderLabel(_ section: SidebarSection, count: Int) -> some View {
        HStack(spacing: 6) {
            Image(systemName: section.systemImage)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(theme.textSecondary)
                .frame(width: 16, height: 16)
                .accessibilityHidden(true)
            Text(section.headerTitle(count: count))
                .creoText(.bodyEmphasis)
                .foregroundStyle(theme.textSecondary)
        }
    }

    // MARK: - 1. Ambient Presence Roster

    private var peopleSection: some View {
        VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
            sectionHeaderLabel(.people, count: store.snapshot.humans.count)

            if store.snapshot.humans.isEmpty {
                Text("オンラインのユーザーはいません")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
            } else {
                ForEach(store.snapshot.humans, id: \.id) { entry in
                    Button {
                        store.openHumanProfile(entry)
                    } label: {
                        HStack(spacing: CreoUITokens.spacingS) {
                            PresenceDotView(liveness: entry.liveness, visibility: entry.visibility)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(store.humanLabel(entry))
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let st = entry.statusText, !st.isEmpty {
                                    Text(st)
                                        .creoText(.bodyCaption)
                                        .foregroundStyle(theme.textSecondary)
                                }
                            }
                            Spacer()
                            if let app = entry.app, !app.isEmpty {
                                CreoBadge(app, variant: .neutral, size: .s)
                            }
                        }
                        .padding(.horizontal, CreoUITokens.spacingXs)
                        .padding(.vertical, 6)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private var machinesSection: some View {
        VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
            sectionHeaderLabel(.machines, count: store.snapshot.machines.count)

            if store.snapshot.machines.isEmpty {
                Text("稼働中の Machine はありません")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
            } else {
                ForEach(store.snapshot.machines, id: \.id) { machine in
                    let laneCount = Int(machine.activeLanes ?? UInt32(machine.lanes.count))
                    let handle = store.nodeHandleByNodeId[machine.id]
                    let isSelected = store.activeMachineId == machine.id
                    Button {
                        store.selectMachine(machine.id)
                    } label: {
                        HStack(spacing: CreoUITokens.spacingS) {
                            PresenceDotView(liveness: machine.liveness, visibility: machine.visibility)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(machine.name ?? machine.id)
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                Text(handle.map { "@\($0)" } ?? machine.id)
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                            }
                            Spacer()
                            HStack(spacing: 4) {
                                if laneCount > 0 {
                                    CreoBadge("\(laneCount) lanes", variant: .neutral, size: .s)
                                }
                                if machine.hasMachineAgent == true {
                                    CreoBadge("Machine Agent", variant: .brand, size: .s)
                                }
                            }
                        }
                        .padding(.horizontal, CreoUITokens.spacingXs)
                        .padding(.vertical, 6)
                        .background(isSelected ? theme.brandPrimarySubtle : Color.clear)
                        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
                        .overlay(
                            RoundedRectangle(cornerRadius: CreoUITokens.radiusXs)
                                .stroke(isSelected ? theme.brandPrimary : Color.clear, lineWidth: 1)
                        )
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private var fieldsSection: some View {
        VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
            HStack {
                sectionHeaderLabel(.fields, count: store.totalFieldsCount)
                Spacer()
                if store.me?.handle != nil {
                    CreoButton("+ Field", variant: .ghost, size: .s) {
                        store.showNewField.toggle()
                    }
                }
            }

            if store.showNewField {
                CreoCard(variant: .default, padding: .s) {
                    VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                        CreoTextField("Field 名 (例: Midnight Burst)", text: $store.fieldTitleDraft, size: .s)
                        HStack(spacing: CreoUITokens.spacingXs) {
                            Text("~")
                                .font(.system(size: CreoUITokens.typographySizeM, weight: .semibold, design: .monospaced))
                                .foregroundStyle(theme.textSecondary)
                                .padding(.leading, 4)
                            CreoTextField(
                                HubStore.fieldSlugPlaceholder(
                                    title: store.fieldTitleDraft,
                                    visibility: store.fieldVisibilityDraft
                                ),
                                text: $store.fieldSlugDraft,
                                size: .s
                            )
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        }
                        if !store.manageableOrgs.isEmpty, let myHandle = store.me?.handle {
                            Picker("Field 名義", selection: $store.fieldOwnerDraft) {
                                Text("@\(myHandle)").tag("")
                                ForEach(store.manageableOrgs, id: \.handle) { org in
                                    Text("@\(org.handle)").tag(org.handle)
                                }
                            }
                            .pickerStyle(.menu)
                        }
                        Picker("公開範囲", selection: $store.fieldVisibilityDraft) {
                            Text("非公開").tag(AppleVisibility.private)
                            Text("限定公開").tag(AppleVisibility.shared)
                            Text("公開").tag(AppleVisibility.public)
                        }
                        .pickerStyle(.menu)
                        if !store.eligibleFieldRooms.isEmpty {
                            Picker("関連 Channel", selection: $store.fieldRoomDraft) {
                                Text("関連 Channel なし").tag("")
                                ForEach(store.eligibleFieldRooms, id: \.roomId) { room in
                                    Text("# \(room.name)").tag(room.roomId)
                                }
                            }
                            .pickerStyle(.menu)
                        }
                        CreoButton("Field を作成", variant: .primary, size: .s) {
                            store.submitCreateField()
                        }
                    }
                }
            }

            if store.totalFieldsCount == 0 {
                Text("Field はまだありません")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
            } else {
                VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                    ForEach(store.snapshot.fieldRecords, id: \.fieldId) { rec in
                        fieldRecordRow(rec)
                    }
                    ForEach(store.unmatchedLiveFields, id: \.id) { field in
                        HStack(spacing: CreoUITokens.spacingS) {
                            PresenceDotView(liveness: field.liveness, visibility: field.visibility)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(field.title ?? field.id)
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let performer = field.performer, !performer.isEmpty {
                                    Text(performer)
                                        .creoText(.bodyCaption)
                                        .foregroundStyle(theme.textSecondary)
                                }
                            }
                            Spacer()
                            if let occ = field.occupancy {
                                CreoBadge("\(occ) 人", variant: .info, size: .s)
                            }
                        }
                        .padding(.vertical, 4)
                    }
                }
            }
        }
    }

    private func fieldRecordRow(_ rec: AppleFieldRecord) -> some View {
        let dotState: PresenceDotState = switch rec.liveness {
        case .connected: .connected
        case .grace: .grace
        case .offline: .offline
        }
        let subtitle: String = if let performer = rec.performer, !performer.isEmpty {
            "\(rec.canonicalAddress) · \(performer)"
        } else {
            rec.canonicalAddress
        }
        let statusLabel: String = switch rec.liveness {
        case .connected: "LIVE"
        case .grace: "猶予中"
        case .offline: "待機中"
        }

        return HStack(spacing: CreoUITokens.spacingS) {
            PresenceDotView(state: dotState, visibility: rec.visibility)
            VStack(alignment: .leading, spacing: 2) {
                Text(rec.title)
                    .creoText(.bodyHelper)
                    .foregroundStyle(theme.textPrimary)
                Text(subtitle)
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
            }
            Spacer()
            HStack(spacing: 4) {
                if let occ = rec.occupancy {
                    CreoBadge("\(occ) 人", variant: .info, size: .s)
                } else {
                    CreoBadge(
                        statusLabel,
                        variant: rec.liveness == .connected ? .info : .neutral,
                        size: .s
                    )
                }
                CreoButton("会場", variant: .ghost, size: .s) {
                    store.openFieldInBrowser(rec.canonicalAddress)
                }
                if store.canManageField(rec) {
                    CreoButton("削除", variant: .ghost, size: .s) {
                        store.deleteField(rec.fieldId)
                    }
                }
            }
        }
        .padding(.vertical, 4)
    }

    // MARK: - 4. Channels & 5. Organizations

    private var channelsSection: some View {
        VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
            HStack {
                sectionHeaderLabel(.channels, count: store.snapshot.rooms.count)
                Spacer()
                CreoButton("+ Channel", variant: .ghost, size: .s) {
                    store.showNewRoom.toggle()
                }
            }

            if !store.snapshot.roomInvites.isEmpty {
                VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                    ForEach(Array(store.snapshot.roomInvites.enumerated()), id: \.offset) { _, inv in
                        // コマンドの引数は従来どおり roomId。表示だけ Channel 名を優先する。
                        let roomId = inv.roomId ?? ""
                        HStack {
                            VStack(alignment: .leading, spacing: 0) {
                                Text("Channel 招待: \(HubDisplayNames.roomInvite(inv))")
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let inviter = HubDisplayNames.inviter(inv) {
                                    Text("from \(inviter)")
                                        .creoText(.bodyCaption)
                                        .foregroundStyle(theme.textSecondary)
                                }
                            }
                            Spacer()
                            CreoButton("参加", variant: .primary, size: .s) {
                                store.acceptRoomInvite(roomId)
                            }
                            CreoButton("辞退", variant: .secondary, size: .s) {
                                store.declineRoomInvite(inv)
                            }
                        }
                        .padding(CreoUITokens.spacingXs)
                        .background(theme.surfaceSurface)
                        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
                    }
                }
            }

            if store.showNewRoom {
                CreoCard(variant: .default, padding: .s) {
                    VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                        CreoTextField("Channel 名", text: $store.roomNameDraft, size: .s)
                        if !store.snapshot.orgs.isEmpty {
                            Picker("所属 Organization", selection: $store.roomOrgDraft) {
                                Text("独立 Channel").tag("")
                                ForEach(store.snapshot.orgs, id: \.handle) { org in
                                    Text("@\(org.handle)").tag(org.handle)
                                }
                            }
                            .pickerStyle(.menu)
                        }
                        CreoButton("Channel を作成", variant: .primary, size: .s) {
                            store.submitCreateRoom()
                        }
                    }
                }
            }

            if store.snapshot.rooms.isEmpty {
                Text("参加中の Channel はありません")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
            } else {
                VStack(spacing: 6) {
                    ForEach(store.snapshot.rooms, id: \.roomId) { room in
                        roomRow(room)
                    }
                }
            }
        }
    }

    private var organizationsSection: some View {
        VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
            HStack {
                sectionHeaderLabel(.organizations, count: store.snapshot.orgs.count)
                Spacer()
                if store.me?.handle != nil {
                    CreoButton("+ Org", variant: .ghost, size: .s) {
                        store.showNewOrg.toggle()
                    }
                }
            }

            if !store.snapshot.orgInvites.isEmpty {
                VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                    ForEach(Array(store.snapshot.orgInvites.enumerated()), id: \.offset) { _, inv in
                        // コマンドの引数は従来どおり ID（orgUser）。表示だけ @orgHandle を優先する。
                        let orgRef = inv.orgUser ?? ""
                        HStack {
                            VStack(alignment: .leading, spacing: 0) {
                                Text("Org 招待: \(HubDisplayNames.orgInvite(inv))")
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let inviter = HubDisplayNames.inviter(inv) {
                                    Text("from \(inviter)")
                                        .creoText(.bodyCaption)
                                        .foregroundStyle(theme.textSecondary)
                                }
                            }
                            Spacer()
                            CreoButton("参加", variant: .primary, size: .s) {
                                store.acceptOrgInvite(orgRef)
                            }
                            CreoButton("辞退", variant: .secondary, size: .s) {
                                store.declineOrgInvite(inv)
                            }
                        }
                        .padding(CreoUITokens.spacingXs)
                        .background(theme.surfaceSurface)
                        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
                    }
                }
            }

            if store.showNewOrg {
                CreoCard(variant: .default, padding: .s) {
                    VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                        CreoTextField("org handle (例: studio-team)", text: $store.orgHandleDraft, size: .s)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        CreoTextField("表示名 (任意)", text: $store.orgNameDraft, size: .s)
                        CreoButton("Org を作成", variant: .primary, size: .s) {
                            store.submitCreateOrg()
                        }
                    }
                }
            }

            if !store.snapshot.orgs.isEmpty {
                FlowChipsView {
                    ForEach(store.snapshot.orgs, id: \.handle) { org in
                        chipButton(
                            label: "@\(org.handle)",
                            active: store.activeOrgManage == org.handle
                        ) {
                            store.toggleManageOrg(org.handle)
                        }
                    }
                }
            } else if store.snapshot.orgInvites.isEmpty {
                Text("所属している Organization はありません")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)
            }

            if let orgHandle = store.activeOrgManage {
                orgManageCard(orgHandle)
            }
        }
    }

    /// `@org` 管理カード: メンバー一覧・招待中一覧（管理者は取消）・招待フォーム（管理者のみ）。
    /// 権限は `snapshot.orgs` の role で決める（詳細の取得中にフォームがチラつかない）。
    private func orgManageCard(_ orgHandle: String) -> some View {
        let detail = store.hostState.orgDetails[orgHandle]
        let canManage = store.canManageOrg(orgHandle)

        return CreoCard(variant: .default, padding: .s) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                Text("@\(orgHandle) のメンバー")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)

                if let detail {
                    ForEach(detail.members, id: \.memberUser) { member in
                        HStack {
                            Text(HubDisplayNames.member(member, me: store.me))
                                .creoText(.bodyHelper)
                                .foregroundStyle(theme.textPrimary)
                                .lineLimit(1)
                            Spacer()
                            CreoBadge(member.role, variant: .neutral, size: .s)
                        }
                    }

                    if !detail.invites.isEmpty {
                        Text("招待中")
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                        ForEach(detail.invites, id: \.inviteeUser) { inv in
                            HStack {
                                Text(HubDisplayNames.invitee(inv))
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                    .lineLimit(1)
                                Spacer()
                                if canManage {
                                    CreoButton("取消", variant: .ghost, size: .s) {
                                        store.cancelOrgInvite(orgHandle: orgHandle, user: inv.inviteeUser)
                                    }
                                }
                            }
                        }
                    }
                } else {
                    Text("読み込み中…")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textTertiary)
                }

                if canManage {
                    Text("@\(orgHandle) にメンバーを招待")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                    HStack(spacing: CreoUITokens.spacingXs) {
                        CreoTextField("@handle", text: $store.orgInviteUserDraft, size: .s)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        CreoButton("招待", variant: .secondary, size: .s) {
                            store.inviteOrgMember(orgHandle: orgHandle)
                        }
                    }
                }
            }
        }
    }

    private func roomRow(_ room: AppleRoom) -> some View {
        let selected = store.activeRoom?.roomId == room.roomId
        let unread = store.roomUnread(room)
        let org = room.orgUser.flatMap { store.orgByUsrId[$0] }

        return Button {
            store.selectRoom(room.roomId)
        } label: {
            HStack(spacing: CreoUITokens.spacingS) {
                Text("# \(room.name)")
                    .font(.system(size: CreoUITokens.typographySizeM, weight: selected ? .semibold : .regular))
                    .foregroundStyle(theme.textPrimary)
                    .lineLimit(1)

                if let org {
                    CreoBadge("@\(org.handle)", variant: .neutral, size: .s)
                }

                Spacer()

                if unread > 0 {
                    Text("\(unread)")
                        .font(.system(size: CreoUITokens.typographySizeXs, weight: .bold))
                        .foregroundStyle(theme.surfaceBgBase)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(theme.brandSecondary)
                        .clipShape(Capsule())
                }
            }
            .padding(.horizontal, CreoUITokens.spacingM)
            .frame(minHeight: spatialRowHeight)
            .background(selected ? theme.brandPrimarySubtle : theme.surfaceSurface)
            .overlay(
                RoundedRectangle(cornerRadius: CreoUITokens.radiusS)
                    .stroke(selected ? theme.brandPrimary : theme.surfaceBorderSubtle, lineWidth: 1)
            )
            .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
        }
        .buttonStyle(.plain)
    }

    private func chipButton(label: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(label)
                .font(.system(size: CreoUITokens.typographySizeXs, weight: active ? .semibold : .medium))
                .foregroundStyle(active ? theme.brandPrimary : theme.textSecondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(active ? theme.brandPrimarySubtle : theme.surfaceSurface)
                .overlay(
                    Capsule()
                        .stroke(active ? theme.brandPrimary : theme.surfaceBorder, lineWidth: 1)
                )
                .clipShape(Capsule())
        }
        .buttonStyle(.plain)
    }

    private var spatialRowHeight: CGFloat {
        #if os(visionOS)
        return 56
        #else
        return 46
        #endif
    }
}

/// Horizontal wrapping layout for Org / Audience / Machine quick-action chips.
struct FlowChipsView<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                content
            }
        }
    }
}
