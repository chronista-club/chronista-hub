use std::collections::{BTreeSet, VecDeque};

use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{
    presence::{Caller, PresenceHub},
    storage::{MailboxSnapshot, RoomFault, RoomMessage, Storage},
};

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
    ) -> anyhow::Result<RoomEvent> {
        if event.name == "revoked" {
            return Ok(event);
        }
        loop {
            let version = self.hub.membership_version();
            let result = if event.name == "snapshot" {
                self.storage
                    .mailbox_snapshot(&self.room, &self.caller, machines, self.snapshot_after)
                    .await
                    .map(|snapshot| {
                        self.cursor = snapshot.cursor(self.snapshot_after);
                        self.deleted.clone_from(&snapshot.deleted_ids);
                        RoomEvent {
                            name: "snapshot",
                            data: json!(snapshot),
                        }
                    })
            } else {
                let id = event.data["msgId"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing message id"))?;
                let sender_handle = event.data["senderHandle"].as_str().map(str::to_string);
                self.storage
                    .room_message(&self.room, &self.caller, machines, id)
                    .await
                    .map(|mut message| {
                        // 同じ msg_id の送信者は変わらない。一括解決済みの handle を引き継ぐ。
                        message.sender_handle = sender_handle;
                        let name = if message.deleted {
                            self.deleted.insert(message.msg_id.clone());
                            "message_deleted"
                        } else {
                            "message"
                        };
                        RoomEvent {
                            name,
                            data: json!(message),
                        }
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
                    Ok(self.revoke())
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
                self.initial = None;
                return Ok(Some(RoomEvent {
                    name: "snapshot",
                    data: serde_json::to_value(snapshot)?,
                }));
            }
            if let Some(message) = self.pending.front() {
                // Re-read before emitting: a queued body may have been erased since notification.
                let mut latest = match self
                    .storage
                    .room_message(&self.room, &self.caller, machines, &message.msg_id)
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
                // 送信者は msg_id ごとに不変。`mailbox_changes` で一括解決した handle を引き継ぐ。
                if let Some(queued) = self.pending.pop_front() {
                    latest.sender_handle = queued.sender_handle;
                }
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
                Ok(messages) => self.pending.extend(messages),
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
            if !self.pending.is_empty() {
                continue;
            }
            self.watch.changed().await?;
        }
    }
}
