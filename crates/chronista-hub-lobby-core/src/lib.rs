//! Chronista Hub ロビーの共通クライアント頭脳（段 3-2 デスクトップ / 段 3-3 Apple アプリ共通）。
//!
//! - [`auth`]: Creo ID OAuth2 + PKCE（Hub 通信のうち唯一の HTTP）とトークン保存。
//! - [`cursor`]: `(usr_id, room_id)` ごとの既読カーソルの永続化（後退しない）。
//! - [`LobbyEngine`]: Unison（QUIC）1 本での接続・自動再接続・自己気配・気配ロスター・Room 郵便受け。
//!
//! Related: `mem_1ChrGL9eBVKgCicPsq64Lx`（spec `docs/spec/03-unison-lobby.md`）。

pub mod auth;
pub mod cursor;
mod engine;
mod persist;
pub mod presence;
mod snapshot;

pub use engine::{LobbyConfig, LobbyEngine, LobbyError, ReconnectPolicy};
pub use persist::StoreError;
pub use snapshot::{
    ActiveRoom, ConnectionStatus, DesiredPresence, FieldEntry, HumanEntry, LobbyEvent,
    LobbySnapshot, MAX_BUFFERED_MESSAGES, MachineEntry,
};

pub use chronista_hub_sdk::{
    Audience, BlockedUser, ClubFieldSummary, CreateFieldRequest, DiscoveredNode, FieldEndpoint,
    FieldJoinRole, FieldJoinTicket, FieldLiveness, FieldRecord, FieldUpdate, HumanSummary, Invite,
    Liveness, MachineSummary, MeProfile, Organization, OrganizationDetail, ReportInput,
    ReportReason, ReportReceipt, ReservedHandle, Room, RoomDetail, RoomMessage, SenderKind,
    Visibility,
};
pub use unison::network::TrustAnchors;
