import CreoUI
import SwiftUI

public enum PresenceDotState: Equatable, Sendable {
    case connected
    case grace
    case offline
}

public struct PresenceDotView: View {
    public let state: PresenceDotState

    @Environment(\.creoTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pulsing: Bool = false

    public init(state: PresenceDotState) {
        self.state = state
    }

    public init(liveness: AppleLiveness) {
        switch liveness {
        case .connected:
            self.state = .connected
        case .grace:
            self.state = .grace
        }
    }

    public init(connection: AppleConnectionState) {
        switch connection {
        case .connected:
            self.state = .connected
        case .reconnecting:
            self.state = .grace
        case .connecting, .disconnected:
            self.state = .offline
        }
    }

    public var body: some View {
        Group {
            switch state {
            case .connected:
                Circle()
                    .fill(theme.semanticSuccess)
                    .frame(width: 9, height: 9)
                    .shadow(color: theme.semanticSuccess.opacity(0.55), radius: 3)
            case .grace:
                if reduceMotion {
                    // Static hollow warning ring when Reduce Motion is enabled
                    Circle()
                        .strokeBorder(theme.semanticWarning, lineWidth: 2)
                        .frame(width: 10, height: 10)
                } else {
                    Circle()
                        .fill(theme.semanticWarning)
                        .frame(width: 9, height: 9)
                        .opacity(pulsing ? 0.4 : 1.0)
                        .onAppear {
                            withAnimation(.easeInOut(duration: 1.2).repeatForever(autoreverses: true)) {
                                pulsing = true
                            }
                        }
                        .onDisappear {
                            pulsing = false
                        }
                }
            case .offline:
                Circle()
                    .fill(theme.textTertiary.opacity(0.6))
                    .frame(width: 8, height: 8)
            }
        }
        .accessibilityLabel(accessibilityText)
    }

    private var accessibilityText: String {
        switch state {
        case .connected: return "接続中"
        case .grace: return "猶予中"
        case .offline: return "未接続"
        }
    }
}
