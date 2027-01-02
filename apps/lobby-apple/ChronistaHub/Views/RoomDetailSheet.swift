import CreoUI
import SwiftUI

struct RoomDetailSheet: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme
    @Environment(\.dismiss) private var dismiss
    @State private var showLeaveConfirm = false

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if let item = store.notice {
                    noticeBanner(item)
                    Divider().overlay(theme.surfaceBorderSubtle)
                }

                ScrollView {
                    VStack(alignment: .leading, spacing: CreoUITokens.spacingL) {
                        membersSection
                        machinesSection
                        if store.me != nil {
                            leaveSection
                        }
                    }
                    .padding(CreoUITokens.spacingM)
                }
            }
            .background(theme.surfaceBgBase)
            .navigationTitle("Details")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") {
                        dismiss()
                    }
                }
            }
        }
    }

    private func noticeBanner(_ item: HubNotice) -> some View {
        let isError = item.tone == .error
        return HStack(spacing: CreoUITokens.spacingS) {
            Text(verbatim: item.text)
                .creoText(.bodyHelper)
                .foregroundStyle(isError ? theme.semanticErrorText : theme.semanticInfoText)
            Spacer()
            CreoButton(String(localized: "Close"), variant: .ghost, size: .s) {
                store.notice = nil
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingXs)
        .background(isError ? theme.semanticErrorSubtle : theme.semanticInfoSubtle)
    }

    private var membersSection: some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                Text("Members")
                    .creoText(.titleCard)
                    .foregroundStyle(theme.textPrimary)

                let members = store.hostState.activeRoomDetail?.members ?? []
                if members.isEmpty {
                    Text("Loading…")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(members, id: \.memberUser) { member in
                        HStack {
                            Text(verbatim: HubDisplayNames.member(member, me: store.me))
                                .creoText(.bodyHelper)
                                .foregroundStyle(theme.textPrimary)
                            Spacer()
                            CreoBadge(HubDisplayNames.role(member.role), variant: .neutral, size: .s)
                        }
                    }
                }

                HStack(spacing: CreoUITokens.spacingXs) {
                    CreoTextField(String(localized: "Invite @handle"), text: $store.roomInviteDraft, size: .s)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    CreoButton(String(localized: "Invite"), variant: .secondary, size: .s) {
                        store.inviteRoomMember()
                    }
                }
            }
        }
    }

    private var machinesSection: some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                Text("Enrolled Machines")
                    .creoText(.titleCard)
                    .foregroundStyle(theme.textPrimary)

                let machines = store.hostState.activeRoomDetail?.machines ?? []
                let machineHandles = store.hostState.activeRoomDetail?.machineHandles ?? [:]
                if machines.isEmpty {
                    Text("No enrolled Machines")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(machines, id: \.self) { nodeId in
                        HStack {
                            Text(verbatim: HubDisplayNames.enrolledMachine(nodeId, machineHandles: machineHandles))
                                .creoText(.bodyHelper)
                                .foregroundStyle(theme.textPrimary)
                            Spacer()
                            CreoButton(String(localized: "Remove"), variant: .ghost, size: .s) {
                                store.removeMachineFromActiveRoom(nodeId)
                            }
                        }
                    }
                }

                if !store.ownedMachines.isEmpty {
                    FlowChipsView {
                        ForEach(store.ownedMachines, id: \.id) { machine in
                            Button {
                                store.addMachineToActiveRoom(machine.id)
                            } label: {
                                Text(verbatim: "+ \(machine.name ?? machine.id)")
                                    .font(.system(size: CreoUITokens.typographySizeXs, weight: .medium))
                                    .foregroundStyle(theme.brandPrimary)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 6)
                                    .background(theme.brandPrimarySubtle)
                                    .clipShape(Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                HStack(spacing: CreoUITokens.spacingXs) {
                    CreoTextField("nd_...", text: $store.machineNodeDraft, size: .s)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    CreoButton(String(localized: "Add"), variant: .secondary, size: .s) {
                        store.addMachineToActiveRoom(store.machineNodeDraft)
                    }
                }
            }
        }
    }

    private var leaveSection: some View {
        let isSoleIndependent = HubStore.isSoleIndependentRoom(
            room: store.activeRoomObj,
            detail: store.hostState.activeRoomDetail
        )
        return Button(role: .destructive) {
            showLeaveConfirm = true
        } label: {
            Text("Leave Channel")
                .font(.system(size: CreoUITokens.typographySizeM, weight: .semibold))
                .foregroundStyle(theme.semanticErrorText)
                .frame(maxWidth: .infinity, minHeight: 46)
                .background(theme.semanticErrorSubtle)
                .overlay(
                    RoundedRectangle(cornerRadius: CreoUITokens.radiusS)
                        .stroke(theme.semanticError, lineWidth: 1)
                )
                .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
        }
        .buttonStyle(.plain)
        .confirmationDialog(
            isSoleIndependent
                ? String(localized: "Delete this Channel and all messages and leave?")
                : String(localized: "Leave this Channel?"),
            isPresented: $showLeaveConfirm,
            titleVisibility: .visible
        ) {
            Button(isSoleIndependent ? String(localized: "Delete & Leave") : String(localized: "Leave"), role: .destructive) {
                Task {
                    let left = await store.leaveActiveRoom()
                    if left {
                        dismiss()
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(
                isSoleIndependent
                    ? String(localized: "Because there are no other members, leaving will permanently delete this Channel and all its messages. This cannot be undone.")
                    : String(localized: "After leaving, you won't be able to view or post in this Channel until you are invited again.")
            )
        }
    }
}
