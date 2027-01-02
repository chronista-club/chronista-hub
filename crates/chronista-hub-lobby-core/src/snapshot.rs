//! UI（WebView IPC / SwiftUI）へ渡す値型。すべて `Clone + Debug + PartialEq + Eq + Serialize + Deserialize`。

use std::collections::BTreeMap;

use chronista_hub_sdk::{
    Audience, BlockedUser, ClubFieldSummary, DiscoveredNode, FieldLiveness, FieldRecord,
    HumanSummary, Invite, Liveness, MachineSummary, MeProfile, Organization, PresenceCard,
    PresenceKind, PresenceSummary, Room, RoomMessage, Visibility,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ConnectionStatus {
    Disconnected,
    #[default]
    Connecting,
    Connected,
    Reconnecting {
        attempt: u32,
    },
}

/// 利用者が望む自分の在席（扉）。接続中は即 Upsert、再接続のたびに再送する。`None` は扉を閉じた状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesiredPresence {
    pub summary: HumanSummary,
    pub visibility: Visibility,
    /// `Visibility::Shared` のときだけ使う。
    pub audience: Option<Audience>,
}

macro_rules! roster_entry {
    ($name:ident, $summary:ty $(, $(#[$meta:meta])* $extra:ident)*) => {
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct $name {
            pub id: String,
            pub owner: String,
            pub visibility: Visibility,
            pub audience: Option<Audience>,
            pub liveness: Liveness,
            pub grace_until: Option<i64>,
            pub updated_at: i64,
            pub summary: $summary,
            $(
                $(#[$meta])*
                #[serde(default, skip_serializing_if = "Option::is_none")]
                pub $extra: Option<String>,
            )*
        }
    };
}

roster_entry!(
    HumanEntry,
    HumanSummary,
    /// 表示用の `@handle`（`@` なし）。旧 Hub では `None`。
    handle,
    /// 表示名。旧 Hub では `None`。
    display_name
);
roster_entry!(MachineEntry, MachineSummary);
roster_entry!(FieldEntry, ClubFieldSummary);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRoom {
    pub room_id: String,
    /// seq 昇順・重複なし。削除は tombstone で置き換わる。
    pub messages: Vec<RoomMessage>,
    pub last_seq: u64,
    pub read_seq: u64,
    pub subscribed: bool,
}

impl ActiveRoom {
    pub fn unread(&self) -> u64 {
        self.last_seq.saturating_sub(self.read_seq)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbySnapshot {
    pub connection: ConnectionStatus,
    pub me: Option<MeProfile>,
    pub orgs: Vec<Organization>,
    pub org_invites: Vec<Invite>,
    pub rooms: Vec<Room>,
    pub room_invites: Vec<Invite>,
    pub humans: Vec<HumanEntry>,
    pub machines: Vec<MachineEntry>,
    #[serde(default)]
    pub discovered_nodes: Vec<DiscoveredNode>,
    #[serde(default)]
    pub room_machines: BTreeMap<String, Vec<String>>,
    pub fields: Vec<FieldEntry>,
    #[serde(default)]
    pub field_records: Vec<FieldRecord>,
    #[serde(default)]
    pub blocked_users: Vec<BlockedUser>,
    pub my_presence: Option<DesiredPresence>,
    #[serde(default)]
    pub front_door_show_presence: Option<bool>,
    pub active_room: Option<ActiveRoom>,
}

pub(crate) fn merge_field_liveness(
    ledger: &[FieldRecord],
    live: &[FieldEntry],
) -> Vec<FieldRecord> {
    ledger
        .iter()
        .map(|record| {
            let mut out = record.clone();
            match live
                .iter()
                .find(|entry| entry.id == record.canonical_address)
            {
                Some(entry) => {
                    out.liveness = match entry.liveness {
                        Liveness::Connected => FieldLiveness::Connected,
                        Liveness::Grace => FieldLiveness::Grace,
                    };
                    out.grace_until = entry.grace_until;
                    out.occupancy = entry.summary.occupancy;
                    out.performer = entry.summary.performer.clone();
                }
                None => {
                    out.liveness = FieldLiveness::Offline;
                    out.grace_until = None;
                    out.occupancy = None;
                    out.performer = None;
                }
            }
            out
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LobbyEvent {
    Connected,
    Reconnected,
    Disconnected {
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    MessageReceived {
        room_id: String,
        message: RoomMessage,
    },
    #[serde(rename_all = "camelCase")]
    MessageDeleted {
        room_id: String,
        message: RoomMessage,
    },
    #[serde(rename_all = "camelCase")]
    RoomRevoked {
        room_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AuthenticationFailed {
        message: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        login_required: bool,
    },
    Error {
        message: String,
    },
}

/// Presence の 3 セクション。キーは (表示名の小文字, id) で、更新で並びが揺れない。
#[derive(Debug, Default, Clone)]
pub(crate) struct Roster {
    humans: BTreeMap<String, HumanEntry>,
    machines: BTreeMap<String, MachineEntry>,
    fields: BTreeMap<String, FieldEntry>,
}

fn sort_key(label: Option<&str>, id: &str) -> String {
    format!("{}\u{0}{id}", label.unwrap_or("").to_lowercase())
}

impl Roster {
    pub(crate) fn replace(&mut self, cards: Vec<PresenceCard>) {
        *self = Self::default();
        for card in cards {
            self.upsert(card);
        }
    }

    pub(crate) fn upsert(&mut self, card: PresenceCard) {
        self.remove(card.kind, &card.id);
        let PresenceCard {
            id,
            owner,
            visibility,
            audience,
            summary,
            liveness,
            grace_until,
            updated_at,
            handle,
            display_name,
            ..
        } = card;
        macro_rules! entry {
            ($ty:ident, $s:expr $(, $extra:ident)*) => {
                $ty {
                    id,
                    owner,
                    visibility,
                    audience,
                    liveness,
                    grace_until,
                    updated_at,
                    summary: $s,
                    $($extra,)*
                }
            };
        }
        match summary {
            PresenceSummary::Human(s) => {
                // 改名や表示名の変更で行が動かないよう、id 順で固定する。
                let key = sort_key(None, &id);
                self.humans
                    .insert(key, entry!(HumanEntry, s, handle, display_name));
            }
            PresenceSummary::Machine(s) => {
                let key = sort_key(s.name.as_deref(), &id);
                self.machines.insert(key, entry!(MachineEntry, s));
            }
            PresenceSummary::ClubField(s) => {
                let key = sort_key(s.title.as_deref(), &id);
                self.fields.insert(key, entry!(FieldEntry, s));
            }
        }
    }

    pub(crate) fn remove(&mut self, kind: PresenceKind, id: &str) {
        match kind {
            PresenceKind::Human => self.humans.retain(|_, e| e.id != id),
            PresenceKind::Machine => self.machines.retain(|_, e| e.id != id),
            PresenceKind::ClubField => self.fields.retain(|_, e| e.id != id),
        }
    }

    pub(crate) fn remove_by_owner(&mut self, owner: &str) {
        self.humans.retain(|_, e| e.owner != owner);
        self.machines.retain(|_, e| e.owner != owner);
        self.fields.retain(|_, e| e.owner != owner);
    }

    pub(crate) fn humans(&self) -> Vec<HumanEntry> {
        self.humans.values().cloned().collect()
    }
    pub(crate) fn machines(&self) -> Vec<MachineEntry> {
        self.machines.values().cloned().collect()
    }
    pub(crate) fn fields(&self) -> Vec<FieldEntry> {
        self.fields.values().cloned().collect()
    }
}

/// アクティブ Room の受信バッファに保持する最新メッセージ上限。
pub const MAX_BUFFERED_MESSAGES: usize = 500;

/// アクティブ Room の受信バッファ。seq をキーにして重複を落とし、同じ seq は新しい内容（tombstone）で置き換える。
#[derive(Debug, Clone)]
pub(crate) struct RoomBuffer {
    pub(crate) room_id: String,
    pub(crate) messages: BTreeMap<u64, RoomMessage>,
    pub(crate) last_seq: u64,
    pub(crate) read_seq: u64,
    pub(crate) subscribed: bool,
}

impl RoomBuffer {
    pub(crate) fn new(room_id: String, read_seq: u64) -> Self {
        Self {
            room_id,
            messages: BTreeMap::new(),
            last_seq: read_seq,
            read_seq,
            subscribed: false,
        }
    }

    pub(crate) fn merge(&mut self, message: RoomMessage) {
        self.last_seq = self.last_seq.max(message.seq);
        self.messages.insert(message.seq, message);
        while self.messages.len() > MAX_BUFFERED_MESSAGES {
            self.messages.pop_first();
        }
    }

    pub(crate) fn observe_last_seq(&mut self, last_seq: u64) {
        self.last_seq = self.last_seq.max(last_seq);
    }

    pub(crate) fn view(&self) -> ActiveRoom {
        ActiveRoom {
            room_id: self.room_id.clone(),
            messages: self.messages.values().cloned().collect(),
            last_seq: self.last_seq,
            read_seq: self.read_seq,
            subscribed: self.subscribed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chronista_hub_sdk::SenderKind;

    fn card(kind: PresenceKind, id: &str, summary: PresenceSummary) -> PresenceCard {
        PresenceCard {
            kind,
            id: id.into(),
            owner: "usr_o".into(),
            visibility: Visibility::Public,
            audience: None,
            summary,
            liveness: Liveness::Connected,
            grace_until: None,
            updated_at: 1,
            handle: None,
            display_name: None,
        }
    }

    fn machine(id: &str, name: &str) -> PresenceCard {
        card(
            PresenceKind::Machine,
            id,
            PresenceSummary::Machine(MachineSummary {
                name: Some(name.into()),
                ..Default::default()
            }),
        )
    }

    fn human(id: &str, status: &str) -> PresenceCard {
        card(
            PresenceKind::Human,
            id,
            PresenceSummary::Human(HumanSummary {
                status_text: Some(status.into()),
                app: None,
            }),
        )
    }

    #[test]
    fn roster_classifies_sorts_stably_and_replaces_without_ghosts() {
        let mut roster = Roster::default();
        roster.replace(vec![
            machine("nd_b", "beta"),
            human("usr_2", "zzz"),
            machine("nd_a", "Alpha"),
            human("usr_1", "aaa"),
            card(
                PresenceKind::ClubField,
                "cf_1",
                PresenceSummary::ClubField(ClubFieldSummary {
                    title: Some("Stage".into()),
                    ..Default::default()
                }),
            ),
        ]);
        let ids = |v: Vec<String>| v;
        assert_eq!(
            ids(roster.machines().into_iter().map(|w| w.id).collect()),
            vec!["nd_a", "nd_b"]
        );
        assert_eq!(
            ids(roster.humans().into_iter().map(|h| h.id).collect()),
            vec!["usr_1", "usr_2"],
            "humans are ordered by id, independent of status text"
        );
        assert_eq!(roster.fields().len(), 1);
        roster.upsert(human("usr_1", "changed status"));
        assert_eq!(roster.humans()[0].id, "usr_1", "update keeps position");
        assert_eq!(roster.humans().len(), 2);
        roster.upsert(machine("nd_a", "zeta"));
        assert_eq!(
            ids(roster.machines().into_iter().map(|w| w.id).collect()),
            vec!["nd_b", "nd_a"],
            "renaming re-sorts without duplicating"
        );
        roster.remove(PresenceKind::Machine, "nd_b");
        assert_eq!(roster.machines().len(), 1);
        roster.replace(vec![human("usr_3", "x")]);
        assert!(roster.machines().is_empty() && roster.fields().is_empty());
        assert_eq!(roster.humans()[0].id, "usr_3");
    }

    #[test]
    fn roster_carries_human_identity_without_reordering() {
        let named = |id: &str, handle: &str, name: &str| PresenceCard {
            handle: Some(handle.into()),
            display_name: Some(name.into()),
            ..human(id, "s")
        };
        let mut roster = Roster::default();
        roster.replace(vec![named("usr_1", "zed", "Zed"), human("usr_2", "s")]);
        roster.upsert(named("usr_2", "amy", "Amy"));
        let humans = roster.humans();
        assert_eq!(
            humans
                .iter()
                .map(|h| (
                    h.id.as_str(),
                    h.handle.as_deref(),
                    h.display_name.as_deref()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("usr_1", Some("zed"), Some("Zed")),
                ("usr_2", Some("amy"), Some("Amy"))
            ],
            "names never change the id order"
        );
        let json = serde_json::to_value(&humans[1]).unwrap();
        assert_eq!(json["handle"], "amy");
        assert_eq!(json["displayName"], "Amy");

        roster.upsert(human("usr_2", "s"));
        let old = serde_json::to_value(&roster.humans()[1]).unwrap();
        assert!(old.get("handle").is_none() && old.get("displayName").is_none());
        let parsed: HumanEntry = serde_json::from_value(old).unwrap();
        assert_eq!((parsed.handle, parsed.display_name), (None, None));
    }

    fn msg(seq: u64, body: Option<&str>) -> RoomMessage {
        RoomMessage {
            msg_id: format!("msg_{seq}"),
            room_id: "rm_1".into(),
            seq,
            sender_kind: SenderKind::Human,
            sender_id: "usr_1".into(),
            body: body.map(str::to_string),
            target: None,
            deleted: body.is_none(),
            created_at: "t".into(),
            deleted_at: body.is_none().then(|| "t2".into()),
            sender_handle: None,
        }
    }

    #[test]
    fn buffer_is_ascending_unique_and_tombstones_replace() {
        let mut b = RoomBuffer::new("rm_1".into(), 2);
        for m in [msg(5, Some("e")), msg(3, Some("c")), msg(4, Some("d"))] {
            b.merge(m);
        }
        b.merge(msg(4, Some("d")));
        b.merge(msg(4, None));
        let view = b.view();
        assert_eq!(
            view.messages.iter().map(|m| m.seq).collect::<Vec<_>>(),
            vec![3, 4, 5]
        );
        assert!(view.messages[1].deleted && view.messages[1].body.is_none());
        assert_eq!(view.last_seq, 5);
        assert_eq!(view.unread(), 3);
        b.observe_last_seq(9);
        b.observe_last_seq(1);
        assert_eq!(b.view().last_seq, 9);
    }

    #[test]
    fn buffer_caps_retained_messages_without_rewinding_last_seq() {
        let mut b = RoomBuffer::new("rm_cap".into(), 0);
        for seq in 1..=600u64 {
            b.merge(msg(seq, Some("m")));
        }
        let view = b.view();
        assert_eq!(view.messages.len(), MAX_BUFFERED_MESSAGES);
        assert_eq!(view.messages.first().unwrap().seq, 101);
        assert_eq!(view.messages.last().unwrap().seq, 600);
        assert_eq!(view.last_seq, 600);
    }

    #[test]
    fn merge_field_liveness_overlays_live_presence_on_ledger_records() {
        use chronista_hub_sdk::{FieldLiveness, FieldRecord};

        let ledger = vec![FieldRecord {
            field_id: "fld_1".into(),
            owner_user: "usr_o".into(),
            owner_handle: "anycreative".into(),
            slug: "party2027".into(),
            canonical_address: "@anycreative~party2027".into(),
            title: "Midnight Burst".into(),
            description: Some("Open floor".into()),
            visibility: Visibility::Public,
            room_id: None,
            liveness: FieldLiveness::Offline,
            grace_until: None,
            occupancy: None,
            performer: None,
            created_by: "usr_o".into(),
            created_at: "t".into(),
            updated_at: "t".into(),
            audience: None,
            performer_users: None,
        }];
        let mut roster = Roster::default();
        assert_eq!(
            merge_field_liveness(&ledger, &roster.fields())[0].liveness,
            FieldLiveness::Offline
        );

        roster.upsert(card(
            PresenceKind::ClubField,
            "@anycreative~party2027",
            PresenceSummary::ClubField(ClubFieldSummary {
                title: Some("Midnight Burst".into()),
                occupancy: Some(9),
                performer: Some("DJ Mako".into()),
                endpoint: None,
            }),
        ));
        let lit = merge_field_liveness(&ledger, &roster.fields());
        assert_eq!(lit[0].liveness, FieldLiveness::Connected);
        assert_eq!(lit[0].occupancy, Some(9));
        assert_eq!(lit[0].performer.as_deref(), Some("DJ Mako"));

        let mut grace_card = card(
            PresenceKind::ClubField,
            "@anycreative~party2027",
            PresenceSummary::ClubField(ClubFieldSummary {
                title: Some("Midnight Burst".into()),
                occupancy: Some(4),
                performer: Some("DJ Mako".into()),
                endpoint: None,
            }),
        );
        grace_card.liveness = Liveness::Grace;
        grace_card.grace_until = Some(1700000060);
        roster.upsert(grace_card);
        let gr = merge_field_liveness(&ledger, &roster.fields());
        assert_eq!(gr[0].liveness, FieldLiveness::Grace);
        assert_eq!(gr[0].grace_until, Some(1700000060));
        assert_eq!(gr[0].occupancy, Some(4));

        roster.remove(PresenceKind::ClubField, "@anycreative~party2027");
        let off = merge_field_liveness(&ledger, &roster.fields());
        assert_eq!(off[0].liveness, FieldLiveness::Offline);
        assert_eq!(off[0].grace_until, None);
        assert_eq!(off[0].occupancy, None);
        assert_eq!(off[0].performer, None);
    }

    #[test]
    fn authentication_failed_event_serde_keeps_wire_compatibility() {
        let transient = LobbyEvent::AuthenticationFailed {
            message: "rate limited".into(),
            login_required: false,
        };
        let transient_json = serde_json::to_string(&transient).unwrap();
        assert!(!transient_json.contains("loginRequired"));

        let legacy: LobbyEvent =
            serde_json::from_str(r#"{"type":"authenticationFailed","message":"err"}"#).unwrap();
        assert_eq!(
            legacy,
            LobbyEvent::AuthenticationFailed {
                message: "err".into(),
                login_required: false,
            }
        );

        let required = LobbyEvent::AuthenticationFailed {
            message: "revoked".into(),
            login_required: true,
        };
        let required_json = serde_json::to_string(&required).unwrap();
        assert!(required_json.contains(r#""loginRequired":true"#));
        let roundtrip: LobbyEvent = serde_json::from_str(&required_json).unwrap();
        assert_eq!(roundtrip, required);
    }
}
