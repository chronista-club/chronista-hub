use std::collections::BTreeSet;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::rooms::{ROOM_CONTEXT, ROOM_CONTEXT_READ};
use super::{RoomFault, Storage, new_usr_id, retry_on_conflict_with_limit};
use crate::presence::Caller;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoomMessage {
    pub msg_id: String,
    pub room_id: String,
    pub seq: u64,
    pub sender_kind: String,
    pub sender_id: String,
    pub body: Option<String>,
    pub target: Option<String>,
    pub deleted: bool,
    pub created_at: String,
    pub deleted_at: Option<String>,
    /// 表示用。人は `user.handle`、Machine は `hub_resource`（`vp-node`）の `handle` から一括解決して添える（`senderId` が正本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_handle: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageInput {
    pub body: String,
    pub target: Option<String>,
    pub as_machine: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    pub messages: Vec<RoomMessage>,
    pub has_more: bool,
    pub last_seq: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailboxSnapshot {
    pub room_id: String,
    pub last_seq: u64,
    pub messages: Vec<RoomMessage>,
    #[serde(skip)]
    pub deleted_ids: BTreeSet<String>,
}

impl MailboxSnapshot {
    pub(crate) fn cursor(&self, after: Option<u64>) -> u64 {
        match after {
            None => self.last_seq,
            Some(after) => self.messages.last().map_or(after, |message| message.seq),
        }
    }
}

const FIELDS: &str = "msg_id AS msgId, room_id AS roomId, seq,
 sender_kind AS senderKind, sender_id AS senderId,
 IF deleted_at = NONE { body } ELSE { NULL } AS body,
 IF deleted_at = NONE { target } ELSE { NULL } AS target,
 deleted_at != NONE AS deleted, <string> created_at AS createdAt,
 IF deleted_at = NONE { NULL } ELSE { <string> deleted_at } AS deletedAt";
// 公開 standard Room は読取系（$public_read = true）だけ誰にでも開く。非公開 Room は常に active membership が必要。
const ACCESS: &str = "
LET $public_access = $public_read = true AND ($room.is_public ?? false) = true AND ($room.kind ?? 'standard') = 'standard';
IF NOT ($active OR $public_access) { THROW 'rooms:forbidden' };
";

/// 読取系か書込系か。公開 Room の匿名・非メンバー読取は `Read` だけで許す。
#[derive(Clone, Copy)]
enum Mode {
    Read,
    Write,
}

impl Storage {
    // All mailbox operations share the membership writers' Org -> Room conflict boundary.
    async fn mailbox_transaction<T: DeserializeOwned>(
        &self,
        mode: Mode,
        operation: &str,
        mut binds: Value,
    ) -> anyhow::Result<T> {
        binds["public_read"] = json!(matches!(mode, Mode::Read));
        // 未ログイン（Caller::guest、actor が空）の読取は行に書き込まない文脈を使う。
        // メンバーの読取は従来どおり membership 書き込みと同じ競合境界で直列化する。
        let guest = binds["actor"].as_str() == Some("");
        let context = if guest && matches!(mode, Mode::Read) {
            ROOM_CONTEXT_READ
        } else {
            ROOM_CONTEXT
        };
        let sql = format!("BEGIN TRANSACTION; {context} {ACCESS} {operation} COMMIT TRANSACTION;");
        retry_on_conflict_with_limit("mailbox_transaction", 32, || async {
            let mut response = self.db().conn().query(&sql).bind(binds.clone()).await?;
            let errors = response.take_errors();
            if !errors.is_empty() {
                let message = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                for (tag, fault) in [
                    ("rooms:forbidden", RoomFault::Forbidden),
                    ("rooms:not_found", RoomFault::NotFound),
                ] {
                    if message.contains(tag) {
                        return Err(fault.into());
                    }
                }
                anyhow::bail!("{message}");
            }
            // SDK/server versions differ on whether COMMIT contributes a NONE result.
            // Every operation ends in a non-null RETURN; skip transaction delimiters only.
            for index in (0..response.num_statements()).rev() {
                let value: surrealdb::types::Value = response.take(index)?;
                if matches!(
                    value,
                    surrealdb::types::Value::None | surrealdb::types::Value::Null
                ) {
                    continue;
                }
                return Ok(serde_json::from_value(value.into_json_value())?);
            }
            anyhow::bail!("empty mailbox result")
        })
        .await
    }

    pub async fn authorize_room(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
    ) -> anyhow::Result<u64> {
        self.mailbox_transaction(
            Mode::Read,
            "RETURN $room.last_seq ?? 0;",
            json!({"scope":room,"actor":caller.usr_id,"machines":machines}),
        )
        .await
    }

    pub async fn send_room_message(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        input: &MessageInput,
    ) -> anyhow::Result<RoomMessage> {
        let body = input.body.trim();
        let target = input.target.as_deref().map(str::trim);
        if !(1..=4000).contains(&body.chars().count())
            || target.is_some_and(|s| {
                !(1..=128).contains(&s.chars().count()) || s.chars().any(char::is_control)
            })
        {
            return Err(RoomFault::BadRequest.into());
        }
        let (kind, sender) = match input.as_machine.as_deref() {
            Some(machine) if machines.contains(machine) => ("machine", machine),
            Some(_) => return Err(RoomFault::Forbidden.into()),
            None => ("human", caller.usr_id.as_str()),
        };
        let msg = new_usr_id().replacen("usr_", "msg_", 1);
        let message = self.mailbox_transaction(Mode::Write, &format!("
            LET $caller_orgs = IF $kind = 'machine' {{
                (SELECT VALUE org_user FROM org_membership WHERE member_user = $actor AND role IN ['owner', 'admin', 'member'])
            }} ELSE {{ [] }};
            LET $enrolled = IF $kind = 'machine' {{
                (SELECT owner_user, added_by FROM room_machine
                 WHERE room_id = $scope
                   AND node_id = $sender
                   AND node_id IN $machines
                   AND (owner_user = $actor OR owner_user IN $caller_orgs OR (owner_user = NONE AND added_by = $actor))
                 LIMIT 1)[0]
            }} ELSE {{ NONE }};
            IF $kind = 'human' {{
                IF NOT ($active) {{ THROW 'rooms:forbidden' }};
            }} ELSE {{
                IF NOT ($active) OR $enrolled = NONE {{ THROW 'rooms:forbidden' }};
            }};
            LET $sender_owner = IF $kind = 'machine' {{
                $enrolled.owner_user ?? $enrolled.added_by ?? $actor
            }} ELSE {{ NONE }};
            LET $next = ($room.last_seq ?? 0) + 1;
            UPDATE type::record('room', $scope) SET last_seq = $next;
            CREATE type::record('room_message', $msg) CONTENT {{msg_id: $msg, room_id: $scope, seq: $next, sender_kind: $kind, sender_id: $sender, sender_owner: $sender_owner, body: $body, target: IF $target = NULL {{ NONE }} ELSE {{ $target }} }};
            RETURN (SELECT {FIELDS} FROM ONLY type::record('room_message', $msg));
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"kind":kind,"sender":sender,"msg":msg,"body":body,"target":target})).await?;
        self.with_sender_handle(message).await
    }

    pub async fn list_room_messages(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        after_seq: u64,
        limit: usize,
    ) -> anyhow::Result<MessagePage> {
        if !(1..=200).contains(&limit) || after_seq > i64::MAX as u64 {
            return Err(RoomFault::BadRequest.into());
        }
        let mut page: MessagePage = self.mailbox_transaction(Mode::Read, &format!("
            LET $messages = (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND seq > $after ORDER BY seq LIMIT $cap);
            RETURN {{ messages: $messages, hasMore: false, lastSeq: $room.last_seq ?? 0 }};
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"after":after_seq,"cap":limit+1})).await?;
        page.has_more = page.messages.len() > limit;
        page.messages.truncate(limit);
        self.attach_sender_handles(&mut page.messages).await?;
        Ok(page)
    }

    pub async fn room_message(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        msg: &str,
    ) -> anyhow::Result<RoomMessage> {
        // `senderHandle` は解決しない。呼び出し元は削除前の所有者確認と購読の読み直しだけで、
        // 購読は一括解決済みの handle を引き継ぐ（1 件ずつ user を引かない）。
        self.mailbox_transaction(Mode::Read, &format!("
            LET $message = (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND msg_id = $msg)[0];
            IF $message = NONE {{ THROW 'rooms:not_found' }};
            RETURN $message;
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"msg":msg})).await
    }

    pub async fn delete_room_message(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        deletion: MessageDeletion<'_>,
    ) -> anyhow::Result<RoomMessage> {
        if deletion.as_machine.is_some_and(|w| !machines.contains(w)) {
            return Err(RoomFault::Forbidden.into());
        }
        let message = self.mailbox_transaction(Mode::Write, &format!("
            LET $message = (SELECT * FROM room_message WHERE room_id = $scope AND msg_id = $msg)[0];
            IF $message = NONE {{ THROW 'rooms:not_found' }};
            LET $persisted = (SELECT VALUE owner FROM hub_resource WHERE rid = 'vp-node:' + $message.sender_id)[0];
            LET $owners = array::filter([$persisted, $active_owner], |$o| $o != NONE AND $o != NULL);
            LET $rev_targets = array::filter([$persisted, $active_owner, $message.sender_owner], |$o| $o != NONE AND $o != NULL);
            UPDATE user SET membership_revision = (membership_revision ?? 0) + 1 WHERE usr_id IN $rev_targets AND account_type = 'organization';
            LET $orgs = (SELECT VALUE org_user FROM org_membership WHERE member_user = $actor AND role IN ['owner','admin','member']);
            LET $owns_node = array::len(array::filter($owners, |$o| $o = $actor OR $o = $sub OR $o IN $orgs)) > 0;
            LET $owns_message = $message.sender_owner != NONE AND $message.sender_owner != NULL
                AND ($message.sender_owner = $actor OR $message.sender_owner IN $orgs);
            IF $as_machine != NULL {{
                IF $message.sender_kind != 'machine'
                    OR $message.sender_id != $as_machine
                    OR $as_machine NOT IN $machines
                    OR NOT ($owns_message OR ($manager AND ($message.sender_owner = NONE OR $message.sender_owner = NULL)))
                    OR NOT ($owns_node)
                    OR array::len((SELECT VALUE node_id FROM room_machine WHERE room_id = $scope AND node_id = $as_machine AND (owner_user = $actor OR owner_user IN $orgs OR (owner_user = NONE AND added_by = $actor)))) = 0 {{ THROW 'rooms:forbidden' }};
            }} ELSE {{
                IF NOT ($manager OR ($message.sender_kind = 'human' AND $message.sender_id = $actor) OR ($message.sender_kind = 'machine' AND $owns_message)) {{ THROW 'rooms:forbidden' }};
            }};
            UPDATE room_message SET body = '', target = NONE, deleted_at = deleted_at ?? time::now() WHERE room_id = $scope AND msg_id = $msg;
            RETURN (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND msg_id = $msg)[0];
        "), json!({"scope":room,"actor":caller.usr_id,"sub":caller.sub,"machines":machines,"msg":deletion.msg_id,"as_machine":deletion.as_machine,"active_owner":deletion.active_owner})).await?;
        self.with_sender_handle(message).await
    }

    pub async fn mailbox_snapshot(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        after: Option<u64>,
    ) -> anyhow::Result<MailboxSnapshot> {
        if after.is_some_and(|s| s > i64::MAX as u64) {
            return Err(RoomFault::BadRequest.into());
        }
        #[derive(Deserialize)]
        struct Raw {
            snapshot: MailboxSnapshot,
            deleted: BTreeSet<String>,
        }
        let raw: Raw = self.mailbox_transaction(Mode::Read, &format!("
            LET $messages = IF $after = NULL {{ [] }} ELSE {{ (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND seq > $after ORDER BY seq LIMIT 200) }};
            LET $cursor = IF $after = NULL {{ $room.last_seq ?? 0 }} ELSE {{ array::last($messages).seq ?? $after }};
            RETURN {{ snapshot: {{ roomId: $scope, lastSeq: $room.last_seq ?? 0, messages: $messages }}, deleted: (SELECT VALUE msg_id FROM room_message WHERE room_id = $scope AND deleted_at != NONE AND seq <= $cursor) }};
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"after":after})).await?;
        let mut snapshot = MailboxSnapshot {
            deleted_ids: raw.deleted,
            ..raw.snapshot
        };
        self.attach_sender_handles(&mut snapshot.messages).await?;
        Ok(snapshot)
    }

    pub async fn mailbox_changes(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        cursor: u64,
        deleted: &BTreeSet<String>,
    ) -> anyhow::Result<Vec<RoomMessage>> {
        let mut messages: Vec<RoomMessage> = self.mailbox_transaction(Mode::Read, &format!("
            RETURN (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND (seq > $cursor OR (deleted_at != NONE AND msg_id NOT IN $deleted)) ORDER BY seq LIMIT 200);
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"cursor":cursor,"deleted":deleted})).await?;
        self.attach_sender_handles(&mut messages).await?;
        Ok(messages)
    }

    async fn with_sender_handle(&self, mut message: RoomMessage) -> anyhow::Result<RoomMessage> {
        self.attach_sender_handles(std::slice::from_mut(&mut message))
            .await?;
        Ok(message)
    }
}

pub struct MessageDeletion<'a> {
    pub msg_id: &'a str,
    pub as_machine: Option<&'a str>,
    pub active_owner: Option<&'a str>,
}
