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

            CreoButton("閉じる", variant: .ghost, size: .s) {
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
                Text("Agent 宛先・呼び出し")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)

                if let direct = m.directAgentAddress {
                    HStack(alignment: .center, spacing: CreoUITokens.spacingS) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("このマシン単体宛て")
                                .creoText(.bodyCaption)
                                .foregroundStyle(theme.textSecondary)
                            Text(direct)
                                .font(.system(size: CreoUITokens.typographySizeS, design: .monospaced))
                                .foregroundStyle(theme.textPrimary)
                            if let mention = m.mentionAddress {
                                Text("チャット先頭 \(mention) でも送信可")
                                    .creoText(.bodyCaption)
                                    .foregroundStyle(theme.textTertiary)
                            }
                        }
                        Spacer()
                        CreoButton(
                            store.copiedMachineToken == "direct" ? "コピー済み" : "コピー",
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
                    Text("nodes handle 未登録のため個別宛先はまだありません（全体宛て agent@machine で呼び出せます）。")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                }

                HStack(alignment: .center, spacing: CreoUITokens.spacingS) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Channel 内の全参加マシン宛て")
                            .creoText(.bodyCaption)
                            .foregroundStyle(theme.textSecondary)
                        Text(m.broadcastAgentAddress)
                            .font(.system(size: CreoUITokens.typographySizeS, design: .monospaced))
                            .foregroundStyle(theme.textPrimary)
                    }
                    Spacer()
                    CreoButton(
                        store.copiedMachineToken == "broadcast" ? "コピー済み" : "コピー",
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
                Text("識別・接続ステータス")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)
                    .padding(.bottom, 2)

                metaRow("在席状態", value: m.livenessLabel)
                metaRow("QUIC Relay", value: m.relayConnected ? "直結オンライン（即時到達可）" : "オフライン")

                HStack(alignment: .center) {
                    Text("Node ID")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                        .frame(width: 96, alignment: .leading)
                    Text(m.nodeId)
                        .font(.system(size: CreoUITokens.typographySizeXs, design: .monospaced))
                        .foregroundStyle(theme.textPrimary)
                    Spacer()
                    CreoButton(
                        store.copiedMachineToken == "nodeId" ? "コピー済み" : "コピー",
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
                    metaRow("オーナー", value: owner)
                }
                metaRow("公開範囲", value: m.visibilityLabel)
                if let ts = m.updatedAt {
                    let date = Date(timeIntervalSince1970: Double(ts) / 1000.0)
                    metaRow("最終更新", value: date.formatted(date: .numeric, time: .standard))
                }
                if let reg = m.registeredAt {
                    metaRow("初回登録", value: reg)
                }
            }
        }
    }

    private func metaRow(_ label: String, value: String) -> some View {
        HStack(alignment: .top) {
            Text(label)
                .creoText(.bodyCaption)
                .foregroundStyle(theme.textSecondary)
                .frame(width: 96, alignment: .leading)
            Text(value)
                .creoText(.bodyHelper)
                .foregroundStyle(theme.textPrimary)
            Spacer(minLength: 0)
        }
    }

    private func lanesCard(_ m: HubStore.MachineInspectorView) -> some View {
        CreoCard(variant: .default, padding: .m) {
            VStack(alignment: .leading, spacing: CreoUITokens.spacingXs) {
                Text("稼働中 Lanes (\(m.laneCount))")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)

                if m.lanes.isEmpty {
                    Text(
                        m.laneCount > 0
                            ? "\(m.laneCount) lanes 稼働中（詳細リスト未通知）"
                            : "稼働中の lane はありません"
                    )
                    .creoText(.bodyCaption)
                    .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(m.lanes, id: \.self) { lane in
                        Text(lane)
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
                Text("参加中の Channels (\(m.enrolledRooms.count))")
                    .creoText(.bodyEmphasis)
                    .foregroundStyle(theme.textPrimary)

                if m.enrolledRooms.isEmpty {
                    Text("参加中の Channel はありません")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(m.enrolledRooms, id: \.roomId) { room in
                        Button {
                            store.openChannelForMachine(roomId: room.roomId, handle: m.handle)
                        } label: {
                            HStack {
                                Text("# \(room.name)")
                                    .creoText(.bodyHelper)
                                    .foregroundStyle(theme.textPrimary)
                                Spacer()
                                CreoBadge(
                                    m.handle.map { "→ @\($0) で開く" } ?? "→ Machine Agent で開く",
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
                            "追加先 Channel",
                            selection: Binding(
                                get: { selectedRoomId },
                                set: { store.machineEnrollRoomDraft = $0 }
                            )
                        ) {
                            ForEach(m.unenrolledStandardRooms, id: \.roomId) { room in
                                Text("# \(room.name)").tag(room.roomId)
                            }
                        }
                        .pickerStyle(.menu)

                        Spacer()

                        CreoButton("Channel に追加", variant: .secondary, size: .s) {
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
                    Text("直接公開されている endpoint はありません（Hub Relay 経由）")
                        .creoText(.bodyCaption)
                        .foregroundStyle(theme.textSecondary)
                } else {
                    ForEach(m.endpoints, id: \.self) { ep in
                        Text(ep)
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
