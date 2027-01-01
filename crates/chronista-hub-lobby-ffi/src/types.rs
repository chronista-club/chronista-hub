//! UniFFI value types (Records, Enums, Errors, and Callback Interface) bridged to Swift.

use std::collections::HashMap;

use chronista_hub_lobby_core::{
    ActiveRoom, Audience, BlockedUser, ConnectionStatus, DesiredPresence, DiscoveredNode,
    FieldEntry, FieldLiveness, FieldRecord, HumanEntry, Invite, Liveness, LobbyEvent,
    LobbySnapshot, MachineEntry, MeProfile, Organization, OrganizationDetail, ReportReason,
    ReportReceipt, ReservedHandle, Room, RoomDetail, RoomMessage, SenderKind, Visibility,
};
use chronista_hub_sdk::Member;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum AppleFfiError {
    #[error("invalid configuration: {message}")]
    InvalidConfig { message: String },
    #[error("invalid URL: {message}")]
    InvalidUrl { message: String },
    #[error("invalid state: {message}")]
    InvalidState { message: String },
    #[error("authentication error: {message}")]
    Auth { message: String },
    #[error("{message}")]
    Rpc { message: String },
    #[error("storage error: {message}")]
    Storage { message: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for AppleFfiError {
    fn from(err: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Storage {
            message: format!("callback error: {}", err.reason),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppleAuthStatus {
    LoggedOut,
    LoggingIn,
    LoggedIn,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleAuthView {
    pub status: AppleAuthStatus,
    pub attempt_id: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleLoginStart {
    pub authorize_url: String,
    pub attempt_id: u64,
    pub uses_custom_redirect: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleHubInfo {
    pub unison_endpoint: String,
    pub public_web_url: String,
    pub fields_ui_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppleConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
}

impl From<ConnectionStatus> for AppleConnectionState {
    fn from(value: ConnectionStatus) -> Self {
        match value {
            ConnectionStatus::Disconnected => Self::Disconnected,
            ConnectionStatus::Connecting => Self::Connecting,
            ConnectionStatus::Connected => Self::Connected,
            ConnectionStatus::Reconnecting { attempt } => Self::Reconnecting { attempt },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleReservedHandle {
    pub handle: String,
    pub expires_at: String,
}

impl From<ReservedHandle> for AppleReservedHandle {
    fn from(v: ReservedHandle) -> Self {
        Self {
            handle: v.handle,
            expires_at: v.expires_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleMeProfile {
    pub usr_id: String,
    pub handle: Option<String>,
    pub display_name: Option<String>,
    pub canonical_path: Option<String>,
    pub creo_sub: Option<String>,
    pub handle_changed_at: Option<String>,
    pub reserved_handle: Option<AppleReservedHandle>,
    pub terms_accepted_at: Option<String>,
    pub terms_version: Option<String>,
    pub required_terms_version: Option<String>,
}

impl From<MeProfile> for AppleMeProfile {
    fn from(v: MeProfile) -> Self {
        Self {
            usr_id: v.usr_id,
            handle: v.handle,
            display_name: v.display_name,
            canonical_path: v.canonical_path,
            creo_sub: v.creo_sub,
            handle_changed_at: v.handle_changed_at,
            reserved_handle: v.reserved_handle.map(Into::into),
            terms_accepted_at: v.terms_accepted_at,
            terms_version: v.terms_version,
            required_terms_version: v.required_terms_version,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleBlockedUser {
    pub usr_id: String,
    pub handle: Option<String>,
    pub display_name: Option<String>,
    pub created_at: String,
}

impl From<BlockedUser> for AppleBlockedUser {
    fn from(v: BlockedUser) -> Self {
        Self {
            usr_id: v.usr_id,
            handle: v.handle,
            display_name: v.display_name,
            created_at: v.created_at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppleReportReason {
    Spam,
    Harassment,
    HateSpeech,
    Inappropriate,
    Illegal,
    Other,
}

impl From<AppleReportReason> for ReportReason {
    fn from(v: AppleReportReason) -> Self {
        match v {
            AppleReportReason::Spam => Self::Spam,
            AppleReportReason::Harassment => Self::Harassment,
            AppleReportReason::HateSpeech => Self::HateSpeech,
            AppleReportReason::Inappropriate => Self::Inappropriate,
            AppleReportReason::Illegal => Self::Illegal,
            AppleReportReason::Other => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleReportReceipt {
    pub report_id: String,
    pub status: String,
    pub created_at: String,
    pub duplicate: bool,
}

impl From<ReportReceipt> for AppleReportReceipt {
    fn from(v: ReportReceipt) -> Self {
        Self {
            report_id: v.report_id,
            status: v.status,
            created_at: v.created_at,
            duplicate: v.duplicate,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppleVisibility {
    Private,
    Shared,
    Public,
}

impl From<Visibility> for AppleVisibility {
    fn from(v: Visibility) -> Self {
        match v {
            Visibility::Private => Self::Private,
            Visibility::Shared => Self::Shared,
            Visibility::Public => Self::Public,
        }
    }
}

impl From<AppleVisibility> for Visibility {
    fn from(v: AppleVisibility) -> Self {
        match v {
            AppleVisibility::Private => Self::Private,
            AppleVisibility::Shared => Self::Shared,
            AppleVisibility::Public => Self::Public,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct AppleAudience {
    pub users: Vec<String>,
    pub machines: Vec<String>,
    pub groups: Vec<String>,
}

impl From<Audience> for AppleAudience {
    fn from(v: Audience) -> Self {
        Self {
            users: v.users,
            machines: v.machines,
            groups: v.groups,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppleLiveness {
    Connected,
    Grace,
}

impl From<Liveness> for AppleLiveness {
    fn from(v: Liveness) -> Self {
        match v {
            Liveness::Connected => Self::Connected,
            Liveness::Grace => Self::Grace,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleDesiredPresence {
    pub status_text: Option<String>,
    pub app: Option<String>,
    pub visibility: AppleVisibility,
    pub audience: Option<AppleAudience>,
}

impl From<DesiredPresence> for AppleDesiredPresence {
    fn from(v: DesiredPresence) -> Self {
        Self {
            status_text: v.summary.status_text,
            app: v.summary.app,
            visibility: v.visibility.into(),
            audience: v.audience.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleHumanEntry {
    pub id: String,
    pub owner: String,
    pub visibility: AppleVisibility,
    pub audience: Option<AppleAudience>,
    pub liveness: AppleLiveness,
    pub grace_until: Option<i64>,
    pub updated_at: i64,
    pub app: Option<String>,
    pub status_text: Option<String>,
    pub handle: Option<String>,
    pub display_name: Option<String>,
}

impl From<HumanEntry> for AppleHumanEntry {
    fn from(v: HumanEntry) -> Self {
        Self {
            id: v.id,
            owner: v.owner,
            visibility: v.visibility.into(),
            audience: v.audience.map(Into::into),
            liveness: v.liveness.into(),
            grace_until: v.grace_until,
            updated_at: v.updated_at,
            app: v.summary.app,
            status_text: v.summary.status_text,
            handle: v.handle,
            display_name: v.display_name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleMachineEntry {
    pub id: String,
    pub owner: String,
    pub visibility: AppleVisibility,
    pub audience: Option<AppleAudience>,
    pub liveness: AppleLiveness,
    pub grace_until: Option<i64>,
    pub updated_at: i64,
    pub name: Option<String>,
    pub active_lanes: Option<u32>,
    pub lanes: Vec<String>,
    pub has_machine_agent: Option<bool>,
    pub endpoints: Vec<String>,
}

impl From<MachineEntry> for AppleMachineEntry {
    fn from(v: MachineEntry) -> Self {
        Self {
            id: v.id,
            owner: v.owner,
            visibility: v.visibility.into(),
            audience: v.audience.map(Into::into),
            liveness: v.liveness.into(),
            grace_until: v.grace_until,
            updated_at: v.updated_at,
            name: v.summary.name,
            active_lanes: v.summary.active_lanes,
            lanes: v.summary.lanes,
            has_machine_agent: v.summary.has_machine_agent,
            endpoints: v.summary.endpoints,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleDiscoveredNode {
    pub node_id: Option<String>,
    pub handle: String,
    pub name: String,
    pub endpoints: Vec<String>,
    pub registered_at: String,
    pub visibility: AppleVisibility,
    pub connected: bool,
    pub audience: Option<AppleAudience>,
}

impl From<DiscoveredNode> for AppleDiscoveredNode {
    fn from(v: DiscoveredNode) -> Self {
        Self {
            node_id: v.node_id,
            handle: v.handle,
            name: v.name,
            endpoints: v.endpoints,
            registered_at: v.registered_at,
            visibility: v.visibility.into(),
            connected: v.connected,
            audience: v.audience.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleFieldEntry {
    pub id: String,
    pub owner: String,
    pub visibility: AppleVisibility,
    pub audience: Option<AppleAudience>,
    pub liveness: AppleLiveness,
    pub grace_until: Option<i64>,
    pub updated_at: i64,
    pub title: Option<String>,
    pub occupancy: Option<u32>,
    pub performer: Option<String>,
    pub endpoint: Option<String>,
}

impl From<FieldEntry> for AppleFieldEntry {
    fn from(v: FieldEntry) -> Self {
        Self {
            id: v.id,
            owner: v.owner,
            visibility: v.visibility.into(),
            audience: v.audience.map(Into::into),
            liveness: v.liveness.into(),
            grace_until: v.grace_until,
            updated_at: v.updated_at,
            title: v.summary.title,
            occupancy: v.summary.occupancy,
            performer: v.summary.performer,
            endpoint: v.summary.endpoint,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppleFieldLiveness {
    Offline,
    Connected,
    Grace,
}

impl From<FieldLiveness> for AppleFieldLiveness {
    fn from(v: FieldLiveness) -> Self {
        match v {
            FieldLiveness::Offline => Self::Offline,
            FieldLiveness::Connected => Self::Connected,
            FieldLiveness::Grace => Self::Grace,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleFieldRecord {
    pub field_id: String,
    pub owner_user: String,
    pub owner_handle: String,
    pub slug: String,
    pub canonical_address: String,
    pub title: String,
    pub description: Option<String>,
    pub visibility: AppleVisibility,
    pub room_id: Option<String>,
    pub liveness: AppleFieldLiveness,
    pub grace_until: Option<i64>,
    pub occupancy: Option<u32>,
    pub performer: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
    pub audience: Option<AppleAudience>,
    pub performer_users: Option<Vec<String>>,
}

impl From<FieldRecord> for AppleFieldRecord {
    fn from(v: FieldRecord) -> Self {
        Self {
            field_id: v.field_id,
            owner_user: v.owner_user,
            owner_handle: v.owner_handle,
            slug: v.slug,
            canonical_address: v.canonical_address,
            title: v.title,
            description: v.description,
            visibility: v.visibility.into(),
            room_id: v.room_id,
            liveness: v.liveness.into(),
            grace_until: v.grace_until,
            occupancy: v.occupancy,
            performer: v.performer,
            created_by: v.created_by,
            created_at: v.created_at,
            updated_at: v.updated_at,
            audience: v.audience.map(Into::into),
            performer_users: v.performer_users,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleOrganization {
    pub usr_id: String,
    pub handle: String,
    pub display_name: Option<String>,
    pub canonical_path: String,
    pub account_type: String,
    pub role: String,
}

impl From<Organization> for AppleOrganization {
    fn from(v: Organization) -> Self {
        Self {
            usr_id: v.usr_id,
            handle: v.handle,
            display_name: v.display_name,
            canonical_path: v.canonical_path,
            account_type: v.account_type,
            role: v.role,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleMember {
    pub member_user: String,
    pub role: String,
    pub joined_at: String,
    /// 表示用 `@handle`（handle 未取得・旧サーバーは `None`）。`member_user` が正本。
    pub member_handle: Option<String>,
}

impl From<Member> for AppleMember {
    fn from(v: Member) -> Self {
        Self {
            member_user: v.member_user,
            role: v.role,
            joined_at: v.joined_at,
            member_handle: v.member_handle,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleInvite {
    pub org_user: Option<String>,
    pub room_id: Option<String>,
    pub invitee_user: String,
    pub inviter_user: String,
    pub role: Option<String>,
    pub created_at: String,
    /// 表示用（旧サーバーは `None`）。参加・辞退のコマンドは ID を使う。
    pub org_handle: Option<String>,
    pub room_name: Option<String>,
    pub inviter_handle: Option<String>,
    pub invitee_handle: Option<String>,
}

impl From<Invite> for AppleInvite {
    fn from(v: Invite) -> Self {
        Self {
            org_user: v.org_user,
            room_id: v.room_id,
            invitee_user: v.invitee_user,
            inviter_user: v.inviter_user,
            role: v.role,
            created_at: v.created_at,
            org_handle: v.org_handle,
            room_name: v.room_name,
            inviter_handle: v.inviter_handle,
            invitee_handle: v.invitee_handle,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleOrganizationDetail {
    pub organization: AppleOrganization,
    pub members: Vec<AppleMember>,
    pub invites: Vec<AppleInvite>,
}

impl From<OrganizationDetail> for AppleOrganizationDetail {
    fn from(v: OrganizationDetail) -> Self {
        Self {
            organization: v.organization.into(),
            members: v.members.into_iter().map(Into::into).collect(),
            invites: v.invites.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleRoom {
    pub room_id: String,
    pub name: String,
    pub org_user: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub kind: String,
}

impl From<Room> for AppleRoom {
    fn from(v: Room) -> Self {
        Self {
            room_id: v.room_id,
            name: v.name,
            org_user: v.org_user,
            created_by: v.created_by,
            created_at: v.created_at,
            kind: v.kind,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleRoomDetail {
    pub room: AppleRoom,
    pub members: Vec<AppleMember>,
    pub machines: Vec<String>,
    pub machine_handles: HashMap<String, String>,
    pub invites: Vec<AppleInvite>,
}

impl From<RoomDetail> for AppleRoomDetail {
    fn from(v: RoomDetail) -> Self {
        Self {
            room: v.room.into(),
            members: v.members.into_iter().map(Into::into).collect(),
            machines: v.machines,
            machine_handles: v.machine_handles.into_iter().collect(),
            invites: v.invites.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppleSenderKind {
    Human,
    Machine,
}

impl From<SenderKind> for AppleSenderKind {
    fn from(v: SenderKind) -> Self {
        match v {
            SenderKind::Human => Self::Human,
            SenderKind::Machine => Self::Machine,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleRoomMessage {
    pub msg_id: String,
    pub room_id: String,
    pub seq: u64,
    pub sender_kind: AppleSenderKind,
    pub sender_id: String,
    pub body: Option<String>,
    pub target: Option<String>,
    pub deleted: bool,
    pub created_at: String,
    pub deleted_at: Option<String>,
    /// 表示用 handle（Human は `user.handle`、Machine は `nodes` の `handle`、未解決・旧サーバーは `None`）。`sender_id` が正本。
    pub sender_handle: Option<String>,
}

impl From<RoomMessage> for AppleRoomMessage {
    fn from(v: RoomMessage) -> Self {
        Self {
            msg_id: v.msg_id,
            room_id: v.room_id,
            seq: v.seq,
            sender_kind: v.sender_kind.into(),
            sender_id: v.sender_id,
            body: v.body,
            target: v.target,
            deleted: v.deleted,
            created_at: v.created_at,
            deleted_at: v.deleted_at,
            sender_handle: v.sender_handle,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleActiveRoom {
    pub room_id: String,
    pub messages: Vec<AppleRoomMessage>,
    pub last_seq: u64,
    pub read_seq: u64,
    pub subscribed: bool,
}

impl From<ActiveRoom> for AppleActiveRoom {
    fn from(v: ActiveRoom) -> Self {
        Self {
            room_id: v.room_id,
            messages: v.messages.into_iter().map(Into::into).collect(),
            last_seq: v.last_seq,
            read_seq: v.read_seq,
            subscribed: v.subscribed,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, uniffi::Record)]
pub struct AppleRoomProgress {
    pub last_seq: u64,
    pub read_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleSnapshot {
    pub connection: AppleConnectionState,
    pub me: Option<AppleMeProfile>,
    pub orgs: Vec<AppleOrganization>,
    pub org_invites: Vec<AppleInvite>,
    pub rooms: Vec<AppleRoom>,
    pub room_invites: Vec<AppleInvite>,
    pub humans: Vec<AppleHumanEntry>,
    pub machines: Vec<AppleMachineEntry>,
    pub discovered_nodes: Vec<AppleDiscoveredNode>,
    pub room_machines: HashMap<String, Vec<String>>,
    pub fields: Vec<AppleFieldEntry>,
    pub field_records: Vec<AppleFieldRecord>,
    pub blocked_users: Vec<AppleBlockedUser>,
    pub my_presence: Option<AppleDesiredPresence>,
    pub front_door_show_presence: Option<bool>,
    pub active_room: Option<AppleActiveRoom>,
}

impl Default for AppleSnapshot {
    fn default() -> Self {
        LobbySnapshot::default().into()
    }
}

impl From<LobbySnapshot> for AppleSnapshot {
    fn from(v: LobbySnapshot) -> Self {
        Self {
            connection: v.connection.into(),
            me: v.me.map(Into::into),
            orgs: v.orgs.into_iter().map(Into::into).collect(),
            org_invites: v.org_invites.into_iter().map(Into::into).collect(),
            rooms: v.rooms.into_iter().map(Into::into).collect(),
            room_invites: v.room_invites.into_iter().map(Into::into).collect(),
            humans: v.humans.into_iter().map(Into::into).collect(),
            machines: v.machines.into_iter().map(Into::into).collect(),
            discovered_nodes: v.discovered_nodes.into_iter().map(Into::into).collect(),
            room_machines: v.room_machines.into_iter().collect(),
            fields: v.fields.into_iter().map(Into::into).collect(),
            field_records: v.field_records.into_iter().map(Into::into).collect(),
            blocked_users: v.blocked_users.into_iter().map(Into::into).collect(),
            my_presence: v.my_presence.map(Into::into),
            front_door_show_presence: v.front_door_show_presence,
            active_room: v.active_room.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleHostState {
    pub auth: AppleAuthView,
    pub hub: AppleHubInfo,
    pub theme: String,
    pub snapshot: AppleSnapshot,
    pub active_room_detail: Option<AppleRoomDetail>,
    pub org_details: HashMap<String, AppleOrganizationDetail>,
    pub room_progress: HashMap<String, AppleRoomProgress>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AppleHostEvent {
    Connected,
    Reconnected,
    Disconnected {
        reason: String,
    },
    MessageReceived {
        room_id: String,
        message: AppleRoomMessage,
    },
    MessageDeleted {
        room_id: String,
        message: AppleRoomMessage,
    },
    RoomRevoked {
        room_id: String,
    },
    AuthenticationFailed {
        message: String,
    },
    Error {
        message: String,
    },
}

impl From<LobbyEvent> for AppleHostEvent {
    fn from(v: LobbyEvent) -> Self {
        match v {
            LobbyEvent::Connected => Self::Connected,
            LobbyEvent::Reconnected => Self::Reconnected,
            LobbyEvent::Disconnected { reason } => Self::Disconnected { reason },
            LobbyEvent::MessageReceived { room_id, message } => Self::MessageReceived {
                room_id,
                message: message.into(),
            },
            LobbyEvent::MessageDeleted { room_id, message } => Self::MessageDeleted {
                room_id,
                message: message.into(),
            },
            LobbyEvent::RoomRevoked { room_id } => Self::RoomRevoked { room_id },
            LobbyEvent::AuthenticationFailed { message, .. } => {
                Self::AuthenticationFailed { message }
            }
            LobbyEvent::Error { message } => Self::Error { message },
        }
    }
}

#[uniffi::export(callback_interface)]
pub trait AppleHubListener: Send + Sync {
    fn on_state(&self, state: AppleHostState);
    fn on_event(&self, event: AppleHostEvent);
}

#[uniffi::export(callback_interface)]
pub trait AppleSecretStore: Send + Sync + std::fmt::Debug {
    fn load_tokens_json(&self) -> Result<Option<String>, AppleFfiError>;
    fn save_tokens_json(&self, json: String) -> Result<(), AppleFfiError>;
    fn clear_tokens(&self) -> Result<(), AppleFfiError>;
}
