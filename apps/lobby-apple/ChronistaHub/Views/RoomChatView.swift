import CreoUI
import SwiftUI

struct RoomChatView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    var body: some View {
        if let active = store.activeRoom {
            VStack(spacing: 0) {
                roomHeader(active)
                Divider().overlay(theme.surfaceBorderSubtle)
                messagesTimeline(active)
                Divider().overlay(theme.surfaceBorderSubtle)
                composerBar
            }
            .background(theme.surfaceBgBase)
            .sheet(isPresented: $store.showRoomDetail) {
                RoomDetailSheet(store: store)
                    .hubTheme(store.currentThemeSelection)
            }
            .confirmationDialog(
                "Delete this message?",
                isPresented: Binding(
                    get: { store.pendingDeleteMessage != nil },
                    set: { if !$0 { store.pendingDeleteMessage = nil } }
                ),
                titleVisibility: .visible
            ) {
                if let target = store.pendingDeleteMessage {
                    Button("Delete", role: .destructive) {
                        store.deleteMessage(target)
                        store.pendingDeleteMessage = nil
                    }
                }
                Button("Cancel", role: .cancel) {
                    store.pendingDeleteMessage = nil
                }
            } message: {
                Text("Deleting removes the message text and target from all participants' devices.")
            }
            .confirmationDialog(
                "Block this user?",
                isPresented: Binding(
                    get: { store.pendingBlockTarget != nil },
                    set: { if !$0 { store.pendingBlockTarget = nil } }
                ),
                titleVisibility: .visible
            ) {
                if let candidate = store.pendingBlockTarget {
                    Button("Block \(candidate.label)", role: .destructive) {
                        store.blockUser(usrId: candidate.usrId, label: candidate.label)
                    }
                }
                Button("Cancel", role: .cancel) {
                    store.pendingBlockTarget = nil
                }
            } message: {
                Text("This mutually blocks messages, DMs, invites, and presence visibility.")
            }
        } else {
            VStack {
                Spacer()
                Text("Select a Channel or Machine")
                    .creoText(.body)
                    .foregroundStyle(theme.textSecondary)
                Spacer()
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(theme.surfaceBgBase)
        }
    }

    private func roomHeader(_ active: AppleActiveRoom) -> some View {
        HStack(spacing: CreoUITokens.spacingS) {
            Text(verbatim: "# \(store.activeRoomObj?.name ?? active.roomId)")
                .creoText(.titleCard)
                .foregroundStyle(theme.textPrimary)
                .lineLimit(1)

            if !active.subscribed {
                Text("Syncing…")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
            }

            Spacer()

            CreoButton(String(localized: "Details"), variant: .ghost, size: .s) {
                store.openRoomDetail()
            }
            CreoButton(String(localized: "Close"), variant: .ghost, size: .s) {
                store.selectRoom(nil)
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingS)
        .background(theme.surfaceSurface)
    }

    private func messagesTimeline(_ active: AppleActiveRoom) -> some View {
        let visible = store.visibleMessages(for: active)
        return ScrollViewReader { proxy in
            ScrollView {
                if visible.isEmpty {
                    VStack {
                        Text("No messages yet")
                            .creoText(.bodyHelper)
                            .foregroundStyle(theme.textTertiary)
                            .padding(.top, CreoUITokens.spacingXl)
                    }
                    .frame(maxWidth: .infinity)
                } else {
                    LazyVStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                        ForEach(visible, id: \.seq) { msg in
                            messageRow(msg)
                                .id(msg.seq)
                        }
                    }
                    .padding(CreoUITokens.spacingM)
                }
            }
            .onChange(of: visible.last?.seq) { _, lastSeq in
                guard let lastSeq else { return }
                withAnimation(.easeOut(duration: 0.2)) {
                    proxy.scrollTo(lastSeq, anchor: .bottom)
                }
            }
            .onAppear {
                if let lastSeq = visible.last?.seq {
                    proxy.scrollTo(lastSeq, anchor: .bottom)
                }
            }
        }
    }

    private func messageRow(_ msg: AppleRoomMessage) -> some View {
        let label = senderDisplay(for: msg)
        let canModerate = store.canModerateMessage(msg)
        let blockTarget = store.blockCandidate(for: msg, senderLabel: label)
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: CreoUITokens.spacingXs) {
                Text(verbatim: "#\(msg.seq)")
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textTertiary)

                if msg.senderKind == .machine {
                    CreoBadge("Machine", variant: .info, size: .s)
                }

                Text(verbatim: label)
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)

                if !msg.deleted, let target = msg.target, !target.isEmpty {
                    CreoBadge("→ \(target)", variant: .brand, size: .s)
                }

                Spacer()

                if store.canDeleteMessage(msg) {
                    CreoButton(String(localized: "Delete"), variant: .ghost, size: .s) {
                        store.pendingDeleteMessage = msg
                    }
                }

                if canModerate {
                    CreoMenu {
                        Image(systemName: "ellipsis")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(theme.textTertiary)
                            .frame(minWidth: 32, minHeight: 32)
                            .accessibilityLabel("Message actions")
                    } content: {
                        CreoMenuItem(String(localized: "Report")) {
                            store.openReportMessage(msg, senderLabel: label)
                        }
                        if let blockTarget {
                            CreoMenuItem(String(localized: "Block"), variant: .destructive) {
                                store.pendingBlockTarget = blockTarget
                            }
                        }
                    }
                }
            }

            if msg.deleted {
                Text("Deleted message")
                    .creoText(.bodyHelper)
                    .italic()
                    .foregroundStyle(theme.textTertiary)
            } else {
                Text(verbatim: msg.body ?? "")
                    .creoText(.body)
                    .foregroundStyle(theme.textPrimary)
                    .textSelection(.enabled)
            }
        }
        .padding(CreoUITokens.spacingS)
        .background(msg.deleted ? theme.surfaceBgSubtle.opacity(0.5) : theme.surfaceSurface)
        .overlay(
            RoundedRectangle(cornerRadius: CreoUITokens.radiusS)
                .stroke(theme.surfaceBorderSubtle, lineWidth: 1)
        )
        .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))
        .contextMenu {
            if canModerate {
                Button {
                    store.openReportMessage(msg, senderLabel: label)
                } label: {
                    Label("Report", systemImage: "flag")
                }
                if let blockTarget {
                    Button(role: .destructive) {
                        store.pendingBlockTarget = blockTarget
                    } label: {
                        Label("Block", systemImage: "hand.raised")
                    }
                }
            }
        }
    }

    private func senderDisplay(for msg: AppleRoomMessage) -> String {
        let detail = store.hostState.activeRoomDetail
        let sameRoom = detail?.room.roomId == msg.roomId
        let members = sameRoom ? detail?.members ?? [] : []
        let machineHandles = sameRoom ? detail?.machineHandles ?? [:] : [:]
        return HubDisplayNames.sender(
            msg,
            me: store.me,
            members: members,
            machineHandles: machineHandles
        )
    }

    private var composerBar: some View {
        VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: CreoUITokens.spacingXs) {
                    targetChip(label: "→ Machine Agent", active: store.targetAgentMachine) {
                        store.targetAgentMachine.toggle()
                        if store.targetAgentMachine {
                            store.selectedMachineHandle = nil
                            store.showCustomTarget = false
                        }
                    }

                    ForEach(store.activeRoomMachineHandles, id: \.self) { handle in
                        targetChip(
                            label: "→ @\(handle)",
                            active: store.selectedMachineHandle == handle
                        ) {
                            if store.selectedMachineHandle == handle {
                                store.selectedMachineHandle = nil
                            } else {
                                store.selectedMachineHandle = handle
                                store.targetAgentMachine = false
                                store.showCustomTarget = false
                            }
                        }
                    }

                    targetChip(label: String(localized: "Target…"), active: store.showCustomTarget) {
                        store.showCustomTarget.toggle()
                        if store.showCustomTarget {
                            store.targetAgentMachine = false
                            store.selectedMachineHandle = nil
                        }
                    }
                }
            }

            if store.showCustomTarget {
                CreoTextField("agent@...", text: $store.customTargetDraft, size: .s)
                    .frame(maxWidth: 220)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
            }

            HStack(alignment: .bottom, spacing: CreoUITokens.spacingS) {
                TextField("Write a message", text: $store.messageDraft, axis: .vertical)
                    .lineLimit(1...5)
                    .font(.system(size: CreoUITokens.typographySizeM))
                    .foregroundStyle(theme.textPrimary)
                    .padding(.horizontal, CreoUITokens.spacingM)
                    .padding(.vertical, 10)
                    .frame(minHeight: composerMinHeight)
                    .background(theme.surfaceBgSubtle)
                    .overlay(
                        RoundedRectangle(cornerRadius: CreoUITokens.radiusS)
                            .stroke(theme.surfaceBorder, lineWidth: 1)
                    )
                    .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusS))

                CreoButton(String(localized: "Send"), variant: .primary, size: .m) {
                    store.sendCurrentMessage()
                }
                .disabled(
                    store.isSendingMessage
                        || store.messageDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                )
            }
        }
        .padding(CreoUITokens.spacingM)
        .background(theme.surfaceSurface)
    }

    private func targetChip(label: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(verbatim: label)
                .font(.system(size: CreoUITokens.typographySizeXs, weight: active ? .semibold : .medium))
                .foregroundStyle(active ? theme.brandPrimary : theme.textSecondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(active ? theme.brandPrimarySubtle : theme.surfaceBgSubtle)
                .overlay(
                    Capsule()
                        .stroke(active ? theme.brandPrimary : theme.surfaceBorder, lineWidth: 1)
                )
                .clipShape(Capsule())
        }
        .buttonStyle(.plain)
    }

    private var composerMinHeight: CGFloat {
        #if os(visionOS)
        return 52
        #else
        return 44
        #endif
    }
}
