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
                Text("No one is online")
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
                                Text(verbatim: store.humanLabel(entry))
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let st = entry.statusText, !st.isEmpty {
                                    Text(verbatim: st)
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
                Text("No active Machines")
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
                                Text(verbatim: machine.name ?? machine.id)
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                Text(verbatim: handle.map { "@\($0)" } ?? machine.id)
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                            }
                            Spacer()
                            HStack(spacing: 4) {
                                if laneCount > 0 {
                                    CreoBadge(String(localized: "\(laneCount) lanes"), variant: .neutral, size: .s)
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
                        CreoTextField(String(localized: "Field name (e.g. Midnight Burst)"), text: $store.fieldTitleDraft, size: .s)
                        HStack(spacing: CreoUITokens.spacingXs) {
                            Text(verbatim: "~")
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
                            Picker("Field Owner", selection: $store.fieldOwnerDraft) {
                                Text(verbatim: "@\(myHandle)").tag("")
                                ForEach(store.manageableOrgs, id: \.handle) { org in
                                    Text(verbatim: "@\(org.handle)").tag(org.handle)
                                }
                            }
                            .pickerStyle(.menu)
                        }
                        Picker("Visibility", selection: $store.fieldVisibilityDraft) {
                            Text(String(localized: "field.visibility.private", defaultValue: "Private")).tag(AppleVisibility.private)
                            Text(String(localized: "field.visibility.shared", defaultValue: "Shared")).tag(AppleVisibility.shared)
                            Text(String(localized: "field.visibility.public", defaultValue: "Public")).tag(AppleVisibility.public)
                        }
                        .pickerStyle(.menu)
                        if !store.eligibleFieldRooms.isEmpty {
                            Picker("Linked Channel", selection: $store.fieldRoomDraft) {
                                Text("No linked Channel").tag("")
                                ForEach(store.eligibleFieldRooms, id: \.roomId) { room in
                                    Text(verbatim: "# \(room.name)").tag(room.roomId)
                                }
                            }
                            .pickerStyle(.menu)
                        }
                        CreoButton(String(localized: "Create Field"), variant: .primary, size: .s) {
                            store.submitCreateField()
                        }
                    }
                }
            }

            if store.totalFieldsCount == 0 {
                Text("No Fields yet")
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
                                Text(verbatim: field.title ?? field.id)
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let performer = field.performer, !performer.isEmpty {
                                    Text(verbatim: performer)
                                        .creoText(.bodyCaption)
                                        .foregroundStyle(theme.textSecondary)
                                }
                            }
                            Spacer()
                            if let occ = field.occupancy {
                                CreoBadge(String(localized: "\(occ) people"), variant: .info, size: .s)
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
        case .connected: String(localized: "LIVE")
        case .grace: String(localized: "Grace period")
        case .offline: String(localized: "Standby")
        }

        return HStack(spacing: CreoUITokens.spacingS) {
            PresenceDotView(state: dotState, visibility: rec.visibility)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: rec.title)
                    .creoText(.bodyHelper)
                    .foregroundStyle(theme.textPrimary)
                Text(verbatim: subtitle)
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
            }
            Spacer()
            HStack(spacing: 4) {
                if let occ = rec.occupancy {
                    CreoBadge(String(localized: "\(occ) people"), variant: .info, size: .s)
                } else {
                    CreoBadge(
                        statusLabel,
                        variant: rec.liveness == .connected ? .info : .neutral,
                        size: .s
                    )
                }
                CreoButton(String(localized: "Venue"), variant: .ghost, size: .s) {
                    store.openFieldInBrowser(rec.canonicalAddress)
                }
                if store.canManageField(rec) {
                    CreoButton(String(localized: "Delete"), variant: .ghost, size: .s) {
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
                                Text("Channel invite: \(HubDisplayNames.roomInvite(inv))")
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let inviter = HubDisplayNames.inviter(inv) {
                                    Text("from \(inviter)")
                                        .creoText(.bodyCaption)
                                        .foregroundStyle(theme.textSecondary)
                                }
                            }
                            Spacer()
                            CreoButton(String(localized: "Join"), variant: .primary, size: .s) {
                                store.acceptRoomInvite(roomId)
                            }
                            CreoButton(String(localized: "Decline"), variant: .secondary, size: .s) {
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
                        CreoTextField(String(localized: "Channel name"), text: $store.roomNameDraft, size: .s)
                        if !store.snapshot.orgs.isEmpty {
                            Picker("Organization", selection: $store.roomOrgDraft) {
                                Text("Independent Channel").tag("")
                                ForEach(store.snapshot.orgs, id: \.handle) { org in
                                    Text(verbatim: "@\(org.handle)").tag(org.handle)
                                }
                            }
                            .pickerStyle(.menu)
                        }
                        CreoButton(String(localized: "Create Channel"), variant: .primary, size: .s) {
                            store.submitCreateRoom()
                        }
                    }
                }
            }

            if store.snapshot.rooms.isEmpty {
                Text("No joined Channels")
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
                                Text("Org invite: \(HubDisplayNames.orgInvite(inv))")
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                if let inviter = HubDisplayNames.inviter(inv) {
                                    Text("from \(inviter)")
                                        .creoText(.bodyCaption)
                                        .foregroundStyle(theme.textSecondary)
                                }
                            }
                            Spacer()
                            CreoButton(String(localized: "Join"), variant: .primary, size: .s) {
                                store.acceptOrgInvite(orgRef)
                            }
                            CreoButton(String(localized: "Decline"), variant: .secondary, size: .s) {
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
                        CreoTextField(String(localized: "org handle (e.g. studio-team)"), text: $store.orgHandleDraft, size: .s)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        CreoTextField(String(localized: "Display name (optional)"), text: $store.orgNameDraft, size: .s)
                        CreoButton(String(localized: "Create Org"), variant: .primary, size: .s) {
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
                Text("No joined Organizations")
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
                Text("Members of @\(orgHandle)")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)

                if let detail {
                    ForEach(detail.members, id: \.memberUser) { member in
                        HStack {
                            Text(verbatim: HubDisplayNames.member(member, me: store.me))
                                .creoText(.bodyHelper)
                                .foregroundStyle(theme.textPrimary)
                                .lineLimit(1)
                            Spacer()
                            CreoBadge(HubDisplayNames.role(member.role), variant: .neutral, size: .s)
                        }
                    }

                    if !detail.invites.isEmpty {
                        Text("Pending Invites")
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                        ForEach(detail.invites, id: \.inviteeUser) { inv in
                            HStack {
                                Text(verbatim: HubDisplayNames.invitee(inv))
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                    .lineLimit(1)
                                Spacer()
                                if canManage {
                                    CreoButton(String(localized: "Cancel"), variant: .ghost, size: .s) {
                                        store.cancelOrgInvite(orgHandle: orgHandle, user: inv.inviteeUser)
                                    }
                                }
                            }
                        }
                    }
                } else {
                    Text("Loading…")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textTertiary)
                }

                if canManage {
                    Text("Invite member to @\(orgHandle)")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                    HStack(spacing: CreoUITokens.spacingXs) {
                        CreoTextField("@handle", text: $store.orgInviteUserDraft, size: .s)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        CreoButton(String(localized: "Invite"), variant: .secondary, size: .s) {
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
                Text(verbatim: "# \(room.name)")
                    .font(.system(size: CreoUITokens.typographySizeM, weight: selected ? .semibold : .regular))
                    .foregroundStyle(theme.textPrimary)
                    .lineLimit(1)

                if let org {
                    CreoBadge("@\(org.handle)", variant: .neutral, size: .s)
                }

                Spacer()

                if unread > 0 {
                    Text(verbatim: "\(unread)")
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
