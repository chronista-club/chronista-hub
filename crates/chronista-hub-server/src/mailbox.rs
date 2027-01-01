use std::collections::{BTreeSet, VecDeque};

use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{
    presence::{Caller, PresenceHub},
    storage::{MailboxSnapshot, RoomFault, RoomMessage, RoomMessageWithOwner, Storage},
};

fn is_sender_blocked(blocked: &BTreeSet<String>, fetched: &RoomMessageWithOwner) -> bool {
    if blocked.is_empty() {
        return false;
    }
    if fetched.message.sender_kind == "human" {
        blocked.contains(&fetched.message.sender_id)
    } else {
        fetched
            .sender_owner
            .as_deref()
            .is_some_and(|owner| blocked.contains(owner))
    }
}

pub struct RoomEvent {
    pub name: &'static str,
    pub data: Value,
}

pub struct RoomSubscription {
    storage: Storage,
    hub: PresenceHub,
    pub room: String,
    caller: Caller,
    watch: watch::Receiver<u64>,
    initial: Option<Option<u64>>,
    snapshot_after: Option<u64>,
    cursor: u64,
    deleted: BTreeSet<String>,
    pending: VecDeque<RoomMessage>,
    last_blocked: BTreeSet<String>,
    last_membership_version: u64,
    finished: bool,
}

impl RoomSubscription {
    pub async fn open(
        storage: Storage,
        hub: PresenceHub,
        room: String,
        caller: Caller,
        machines: &BTreeSet<String>,
        after: Option<u64>,
    ) -> anyhow::Result<Self> {
        let watch = hub.mailbox_watch();
        storage.authorize_room(&room, &caller, machines).await?;
        let last_membership_version = hub.membership_version();
        let last_blocked = if caller.is_guest() {
            BTreeSet::new()
        } else {
            storage.blocked_peer_ids(&caller.usr_id).await?
        };
        Ok(Self {
            storage,
            hub,
            room,
            caller,
            watch,
            initial: Some(after),
            snapshot_after: after,
            cursor: 0,
            deleted: BTreeSet::new(),
            pending: VecDeque::new(),
            last_blocked,
            last_membership_version,
            finished: false,
        })
    }

    fn revoke(&mut self) -> RoomEvent {
        self.finished = true;
        self.pending.clear();
        RoomEvent {
            name: "revoked",
            data: json!({"roomId":self.room}),
        }
    }

    pub async fn refresh_event(
        &mut self,
        event: RoomEvent,
        machines: &BTreeSet<String>,
    ) -> anyhow::Result<Option<RoomEvent>> {
        if event.name == "revoked" {
            return Ok(Some(event));
        }
        loop {
            let version = self.hub.membership_version();
            let result = if event.name == "visibility_changed" {
                self.storage
                    .authorize_room(&self.room, &self.caller, machines)
                    .await
                    .map(|_| {
                        Some(RoomEvent {
                            name: "visibility_changed",
                            data: event.data.clone(),
                        })
                    })
            } else if event.name == "snapshot" {
                let blocked = if self.caller.is_guest() {
                    BTreeSet::new()
                } else {
                    self.storage.blocked_peer_ids(&self.caller.usr_id).await?
                };
                match self
                    .storage
                    .mailbox_snapshot(&self.room, &self.caller, machines, self.snapshot_after)
                    .await
                {
                    Ok(snapshot) => {
                        if version != self.hub.membership_version() {
                            continue;
                        }
                        self.cursor = snapshot.cursor(self.snapshot_after);
                        self.deleted.clone_from(&snapshot.deleted_ids);
                        self.last_blocked = blocked;
                        self.last_membership_version = version;
                        Ok(Some(RoomEvent {
                            name: "snapshot",
                            data: json!(snapshot),
                        }))
                    }
                    Err(e) => Err(e),
                }
            } else {
                let id = event.data["msgId"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing message id"))?;
                let sender_handle = event.data["senderHandle"].as_str().map(str::to_string);
                let blocked = if self.caller.is_guest() {
                    BTreeSet::new()
                } else {
                    match self.storage.blocked_peer_ids(&self.caller.usr_id).await {
                        Ok(b) => b,
                        Err(e) => return Err(e),
                    }
                };
                self.storage
                    .room_message_with_owner(&self.room, &self.caller, machines, id)
                    .await
                    .map(|mut fetched| {
                        if is_sender_blocked(&blocked, &fetched) {
                            self.cursor = self.cursor.max(fetched.message.seq);
                            if fetched.message.deleted {
                                self.deleted.insert(fetched.message.msg_id);
                            }
                            return None;
                        }
                        // 同じ msg_id の送信者は変わらない。一括解決済みの handle を引き継ぐ。
                        fetched.message.sender_handle = sender_handle;
                        let name = if fetched.message.deleted {
                            self.deleted.insert(fetched.message.msg_id.clone());
                            "message_deleted"
                        } else {
                            "message"
                        };
                        Some(RoomEvent {
                            name,
                            data: json!(fetched.message),
                        })
                    })
            };
            if version != self.hub.membership_version() {
                continue;
            }
            return match result {
                Ok(e) => Ok(e),
                Err(e)
                    if matches!(
                        e.downcast_ref::<RoomFault>(),
                        Some(RoomFault::Forbidden | RoomFault::NotFound)
                    ) =>
                {
                    Ok(Some(self.revoke()))
                }
                Err(e) => Err(e),
            };
        }
    }

    pub async fn next_event(
        &mut self,
        machines: &BTreeSet<String>,
    ) -> anyhow::Result<Option<RoomEvent>> {
        loop {
            if self.finished {
                return Ok(None);
            }
            let version = self.hub.membership_version();
            if let Err(e) = self
                .storage
                .authorize_room(&self.room, &self.caller, machines)
                .await
            {
                return if matches!(
                    e.downcast_ref::<RoomFault>(),
                    Some(RoomFault::Forbidden | RoomFault::NotFound)
                ) {
                    Ok(Some(self.revoke()))
                } else {
                    Err(e)
                };
            }
            if let Some(after) = self.initial {
                self.watch.borrow_and_update();
                let snapshot: MailboxSnapshot = match self
                    .storage
                    .mailbox_snapshot(&self.room, &self.caller, machines, after)
                    .await
                {
                    Ok(snapshot) => snapshot,
                    Err(e)
                        if matches!(
                            e.downcast_ref::<RoomFault>(),
                            Some(RoomFault::Forbidden | RoomFault::NotFound)
                        ) =>
                    {
                        return Ok(Some(self.revoke()));
                    }
                    Err(e) => return Err(e),
                };
                if version != self.hub.membership_version() {
                    continue;
                }
                self.cursor = snapshot.cursor(self.snapshot_after);
                self.deleted.clone_from(&snapshot.deleted_ids);
                self.last_blocked = if self.caller.is_guest() {
                    BTreeSet::new()
                } else {
                    self.storage.blocked_peer_ids(&self.caller.usr_id).await?
                };
                if version != self.hub.membership_version() {
                    continue;
                }
                self.last_membership_version = version;
                self.initial = None;
                return Ok(Some(RoomEvent {
                    name: "snapshot",
                    data: serde_json::to_value(snapshot)?,
                }));
            }
            if version != self.last_membership_version {
                let current_blocked = if self.caller.is_guest() {
                    BTreeSet::new()
                } else {
                    self.storage.blocked_peer_ids(&self.caller.usr_id).await?
                };
                if version != self.hub.membership_version() {
                    continue;
                }
                // 全 await の後に同期更新する。select! キャンセルや世代更新競合で通知が落ちない。
                let changed = current_blocked != self.last_blocked;
                self.last_blocked = current_blocked;
                self.last_membership_version = version;
                if changed {
                    return Ok(Some(RoomEvent {
                        name: "visibility_changed",
                        data: json!({ "roomId": self.room, "reason": "block_changed" }),
                    }));
                }
            }
            if let Some(message) = self.pending.front() {
                // Re-read before emitting: a queued body may have been erased or sender blocked since notification.
                let blocked = if self.caller.is_guest() {
                    BTreeSet::new()
                } else {
                    self.storage.blocked_peer_ids(&self.caller.usr_id).await?
                };
                let mut fetched = match self
                    .storage
                    .room_message_with_owner(&self.room, &self.caller, machines, &message.msg_id)
                    .await
                {
                    Ok(m) => m,
                    Err(e)
                        if matches!(
                            e.downcast_ref::<RoomFault>(),
                            Some(RoomFault::Forbidden | RoomFault::NotFound)
                        ) =>
                    {
                        return Ok(Some(self.revoke()));
                    }
                    Err(e) => return Err(e),
                };
                if version != self.hub.membership_version() {
                    continue;
                }
                let queued = self.pending.pop_front();
                if is_sender_blocked(&blocked, &fetched) {
                    self.cursor = self.cursor.max(fetched.message.seq);
                    if fetched.message.deleted {
                        self.deleted.insert(fetched.message.msg_id);
                    }
                    continue;
                }
                // 送信者は msg_id ごとに不変。`mailbox_changes` で一括解決した handle を引き継ぐ。
                if let Some(queued) = queued {
                    fetched.message.sender_handle = queued.sender_handle;
                }
                let latest = fetched.message;
                self.cursor = self.cursor.max(latest.seq);
                let name = if latest.deleted {
                    self.deleted.insert(latest.msg_id.clone());
                    "message_deleted"
                } else {
                    "message"
                };
                return Ok(Some(RoomEvent {
                    name,
                    data: serde_json::to_value(latest)?,
                }));
            }
            self.watch.borrow_and_update();
            let prev_cursor = self.cursor;
            match self
                .storage
                .mailbox_changes(
                    &self.room,
                    &self.caller,
                    machines,
                    self.cursor,
                    &self.deleted,
                )
                .await
            {
                Ok(changes) => {
                    self.cursor = self.cursor.max(changes.next_cursor);
                    for id in changes.skipped_deleted_ids {
                        self.deleted.insert(id);
                    }
                    self.pending.extend(changes.messages);
                }
                Err(e)
                    if matches!(
                        e.downcast_ref::<RoomFault>(),
                        Some(RoomFault::Forbidden | RoomFault::NotFound)
                    ) =>
                {
                    return Ok(Some(self.revoke()));
                }
                Err(e) => return Err(e),
            }
            if !self.pending.is_empty() || self.cursor > prev_cursor {
                continue;
            }
            self.watch.changed().await?;
        }
    }
}
