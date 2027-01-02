//! UniFFI Rust bridge for the Chronista Hub iOS & visionOS native SwiftUI app (`apps/lobby-apple`).
//!
//! Wraps `chronista-hub-lobby-core` (`Authenticator` + `LobbyEngine`) behind an internal
//! multi-thread Tokio runtime and typed UniFFI Records / Enums / Callback interfaces.

pub mod config;
pub mod controller;
pub mod types;

use std::sync::Once;

pub use config::{
    ALLOWED_THEMES, AppleHubConfig, DEFAULT_CALLBACK_PORT, DEFAULT_CONNECT_TIMEOUT_SECS,
    DEFAULT_LOGIN_TIMEOUT_SECS, DEFAULT_OIDC_CLIENT_ID, DEFAULT_PUBLIC_WEB_URL, DEFAULT_THEME,
    DEFAULT_UNISON_ENDPOINT, UiPrefs, is_loopback_endpoint, normalize_theme, validate_external_url,
};
pub use controller::AppleHubController;
pub use types::{
    AppleActiveRoom, AppleAudience, AppleAuthStatus, AppleAuthView, AppleBlockedUser,
    AppleConnectionState, AppleDesiredPresence, AppleDiscoveredNode, AppleFfiError,
    AppleFieldEntry, AppleFieldLiveness, AppleFieldRecord, AppleHostEvent, AppleHostState,
    AppleHubInfo, AppleHubListener, AppleHumanEntry, AppleInvite, AppleLiveness, AppleLoginStart,
    AppleMachineEntry, AppleMeProfile, AppleMember, AppleOrganization, AppleOrganizationDetail,
    AppleReportReason, AppleReportReceipt, AppleReservedHandle, AppleRoom, AppleRoomDetail,
    AppleRoomMessage, AppleRoomProgress, AppleSecretStore, AppleSenderKind, AppleSnapshot,
    AppleVisibility,
};

uniffi::setup_scaffolding!();

static TRACING_INIT: Once = Once::new();

#[uniffi::export]
pub fn init_apple_tracing() {
    TRACING_INIT.call_once(|| {
        let filter = tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    });
}

#[uniffi::export]
pub fn default_apple_hub_config(data_dir: String) -> AppleHubConfig {
    AppleHubConfig::with_data_dir(data_dir)
}

#[uniffi::export]
pub fn normalize_apple_theme(theme: String) -> String {
    normalize_theme(&theme).to_string()
}

#[uniffi::export]
pub fn allowed_apple_themes() -> Vec<String> {
    ALLOWED_THEMES.iter().map(|s| (*s).to_string()).collect()
}

#[uniffi::export]
pub fn check_apple_external_url(url: String) -> Result<String, AppleFfiError> {
    validate_external_url(&url).map(|u| u.into())
}
