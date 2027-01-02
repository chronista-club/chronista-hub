import CreoUI
import Foundation
import SwiftUI

struct MachineDetailView: View {
    @ObservedObject var store: HubStore
    @Environment(\.creoTheme) private var theme

    var body: some View {
        if let machine = store.activeMachineView {
            VStack(spacing: 0) {
                header(machine)
                Divider().overlay(theme.surfaceBorderSubtle)
                ScrollView {
                    VStack(alignment: .leading, spacing: CreoUITokens.spacingM) {
                        agentAddressesCard(machine)
                        metaCard(machine)
                        lanesCard(machine)
                        channelsCard(machine)
                        endpointsCard(machine)
                    }
                    .padding(CreoUITokens.spacingM)
                }
            }
            .background(theme.surfaceBgBase)
        }
    }

    private func header(_ m: HubStore.MachineInspectorView) -> some View {
        HStack(spacing: CreoUITokens.spacingS) {
            PresenceDotView(state: m.dotState, visibility: m.visibility)
            Text(m.displayName)
                .creoText(.titleCard)
                .foregroundStyle(theme.textPrimary)
                .lineLimit(1)

            if let handle = m.handle {
                CreoBadge("@\(handle)", variant: .neutral, size: .s)
            }
            if m.hasMachineAgent {
                CreoBadge("Machine Agent", variant: .brand, size: .s)
            }

            Spacer()

            CreoButton(String(localized: "Close"), variant: .ghost, size: .s) {
                store.selectMachine(nil)
            }
        }
        .padding(.horizontal, CreoUITokens.spacingM)
        .padding(.vertical, CreoUITokens.spacingS)
        .background(theme.surfaceSurface)
    }

    private func agentAddressesCard(_ m: HubStore.MachineInspectorView) -> some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                Text("Agent Addresses")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)

                if let direct = m.directAgentAddress {
                    HStack(alignment: .center, spacing: CreoUITokens.spacingS) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Direct to this machine")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textSecondary)
                            Text(verbatim: direct)
                                .font(.system(size: CreoUITokens.typographySizeS, design: .monospaced))
                                .foregroundStyle(theme.textPrimary)
                            if let mention = m.mentionAddress {
                                Text("You can also start a message with \(mention)")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                            }
                        }
                        Spacer()
                        CreoButton(
                            store.copiedMachineToken == "direct" ? String(localized: "Copied") : String(localized: "Copy"),
                            variant: .secondary,
                            size: .s
                        ) {
                            store.copyMachineValue(direct, key: "direct")
                        }
                    }
                    .padding(CreoUITokens.spacingS)
                    .background(theme.surfaceBgBase)
                    .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
                } else {
                    Text("No direct address yet because no nodes handle is registered (you can still reach it via agent@machine).")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                }

                HStack(alignment: .center, spacing: CreoUITokens.spacingS) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("All machines in the Channel")
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                        Text(verbatim: m.broadcastAgentAddress)
                            .font(.system(size: CreoUITokens.typographySizeS, design: .monospaced))
                            .foregroundStyle(theme.textPrimary)
                    }
                    Spacer()
                    CreoButton(
                        store.copiedMachineToken == "broadcast" ? String(localized: "Copied") : String(localized: "Copy"),
                        variant: .secondary,
                        size: .s
                    ) {
                        store.copyMachineValue(m.broadcastAgentAddress, key: "broadcast")
                    }
                }
                .padding(CreoUITokens.spacingS)
                .background(theme.surfaceBgBase)
                .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
            }
        }
    }

    private func metaCard(_ m: HubStore.MachineInspectorView) -> some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                Text("Identity & Connection")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)
                    .padding(.bottom, 2)

                metaRow(String(localized: "Presence"), value: m.livenessLabel)
                metaRow("QUIC Relay", value: m.relayConnected ? String(localized: "Connected (direct relay available)") : String(localized: "Offline"))

                HStack(alignment: .center) {
                    Text(verbatim: "Node ID")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                        .frame(width: 96, alignment: .leading)
                    Text(verbatim: m.nodeId)
                        .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                        .foregroundStyle(theme.textPrimary)
                    Spacer()
                    CreoButton(
                        store.copiedMachineToken == "nodeId" ? String(localized: "Copied") : String(localized: "Copy"),
                        variant: .ghost,
                        size: .s
                    ) {
                        store.copyMachineValue(m.nodeId, key: "nodeId")
                    }
                }

                if let handle = m.handle {
                    metaRow("Handle", value: "@\(handle)")
                }
                if let owner = m.ownerLabel {
                    metaRow(String(localized: "Owner"), value: owner)
                }
                metaRow(String(localized: "Visibility"), value: m.visibilityLabel)
                if let ts = m.updatedAt {
                    let date = Date(timeIntervalSince1970: Double(ts) / 1000.0)
                    metaRow(String(localized: "Last Updated"), value: date.formatted(date: .numeric, time: .standard))
                }
                if let reg = m.registeredAt {
                    metaRow(String(localized: "Registered"), value: reg)
                }
            }
        }
    }

    private func metaRow(_ label: String, value: String) -> some View {
        HStack(alignment: .top) {
            Text(verbatim: label)
                .creoText(.bodyCaption)
                .foregroundStyle(theme.textSecondary)
                .frame(width: 96, alignment: .leading)
            Text(verbatim: value)
                .creoText(.bodyHelper)
                .foregroundStyle(theme.textPrimary)
            Spacer(minLength: 0)
        }
    }

    private func lanesCard(_ m: HubStore.MachineInspectorView) -> some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                Text("Active Lanes (\(m.laneCount))")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)

                if m.lanes.isEmpty {
                    Text(
                        m.laneCount > 0
                            ? String(localized: "\(m.laneCount) lanes active (details unavailable)")
                            : String(localized: "No active lanes")
                    )
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(m.lanes, id: \.self) { lane in
                        Text(verbatim: lane)
                            .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                            .foregroundStyle(theme.textPrimary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, CreoUITokens.spacingS)
                            .padding(.vertical, 6)
                            .background(theme.surfaceBgBase)
                            .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
                    }
                }
            }
        }
    }

    private func channelsCard(_ m: HubStore.MachineInspectorView) -> some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingS) {
                Text("Joined Channels (\(m.enrolledRooms.count))")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)

                if m.enrolledRooms.isEmpty {
                    Text("No joined Channels")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(m.enrolledRooms, id: \.roomId) { room in
                        Button {
                            store.openChannelForMachine(roomId: room.roomId, handle: m.handle)
                        } label: {
                            HStack {
                                Text(verbatim: "# \(room.name)")
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                Spacer()
                                CreoBadge(
                                    m.handle.map { String(localized: "→ Open with @\($0)") } ?? String(localized: "→ Open with Machine Agent"),
                                    variant: .brand,
                                    size: .s
                                )
                            }
                            .padding(.horizontal, CreoUITokens.spacingS)
                            .padding(.vertical, 8)
                            .background(theme.surfaceBgBase)
                            .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
                        }
                        .buttonStyle(.plain)
                    }
                }

                if !m.unenrolledStandardRooms.isEmpty {
                    let selectedRoomId = store.machineEnrollRoomDraft.isEmpty
                        ? (m.unenrolledStandardRooms.first?.roomId ?? "")
                        : store.machineEnrollRoomDraft
                    HStack(spacing: CreoUITokens.spacingXs) {
                        Picker(
                            "Target Channel",
                            selection: Binding(
                                get: { selectedRoomId },
                                set: { store.machineEnrollRoomDraft = $0 }
                            )
                        ) {
                            ForEach(m.unenrolledStandardRooms, id: \.roomId) { room in
                                Text(verbatim: "# \(room.name)").tag(room.roomId)
                            }
                        }
                        .pickerStyle(.menu)

                        Spacer()

                        CreoButton(String(localized: "Add to Channel"), variant: .secondary, size: .s) {
                            store.enrollMachineInRoom(nodeId: m.nodeId, roomId: selectedRoomId)
                        }
                    }
                }
            }
        }
    }

    private func endpointsCard(_ m: HubStore.MachineInspectorView) -> some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                Text("Endpoints (\(m.endpoints.count))")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)

                if m.endpoints.isEmpty {
                    Text("No direct endpoints published (via Hub Relay)")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(m.endpoints, id: \.self) { ep in
                        Text(verbatim: ep)
                            .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                            .foregroundStyle(theme.textPrimary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, CreoUITokens.spacingS)
                            .padding(.vertical, 6)
                            .background(theme.surfaceBgBase)
                            .clipShape(RoundedRectangle(cornerRadius: CreoUITokens.radiusXs))
                    }
                }
            }
        }
    }
}
