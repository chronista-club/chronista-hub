import CreoUI
import SwiftUI

public enum PresenceDotState: Equatable, Sendable {
    case connected
    case grace
    case offline
}

public struct PresenceDotView: View {
    public let state: PresenceDotState
    public let visibility: AppleVisibility?

    @Environment(\.creoTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pulsing: Bool = false

    public init(state: PresenceDotState, visibility: AppleVisibility? = .public) {
        self.visibility = visibility
        self.state = state
    }

    public init(liveness: AppleLiveness, visibility: AppleVisibility) {
        self.visibility = visibility
        switch liveness {
        case .connected:
            self.state = .connected
        case .grace:
            self.state = .grace
        }
    }

    public init(connection: AppleConnectionState, visibility: AppleVisibility?) {
        self.visibility = visibility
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
        ZStack {
            Circle()
                .stroke(ringColor, style: StrokeStyle(
                    lineWidth: visibility == .shared || visibility == .public ? 2 : 1,
                    lineCap: .round,
                    dash: visibility == .shared ? [3, 3] : []
                ))
                .frame(width: 18, height: 18)
            if visibility != nil {
                centerDot
            }
        }
        .frame(width: 20, height: 20)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityText)
    }

    private var ringColor: Color {
        switch visibility {
        case nil: return theme.textTertiary.opacity(0.5)
        case .private: return theme.textSecondary.opacity(0.5)
        case .shared, .public: return theme.brandPrimary
        }
    }

    private var centerDot: some View {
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
    }

    var accessibilityText: String {
        guard let visibility else { return "在席表示オフ" }
        let scope: String
        switch visibility {
        case .private: scope = "自分のみ"
        case .shared: scope = "指定公開"
        case .public: scope = "全体公開"
        }
        let connection: String
        switch state {
        case .connected: connection = "接続中"
        case .grace: connection = "猶予中"
        case .offline: connection = "未接続"
        }
        return "\(scope)、\(connection)"
    }
}
