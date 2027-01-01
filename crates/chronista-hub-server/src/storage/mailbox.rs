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
    #[serde(skip)]
    pub(crate) cursor_seq: Option<u64>,
}

#[derive(Debug, Clone)]
pub(crate) struct RoomMessageWithOwner {
    pub message: RoomMessage,
    pub sender_owner: Option<String>,
}

#[derive(Debug)]
pub(crate) struct MailboxChanges {
    pub messages: Vec<RoomMessage>,
    pub next_cursor: u64,
    pub skipped_deleted_ids: Vec<String>,
}

impl MailboxSnapshot {
    pub(crate) fn cursor(&self, after: Option<u64>) -> u64 {
        match after {
            None => self.last_seq,
            Some(after) => self.cursor_seq.unwrap_or(after),
        }
    }
}

const FIELDS: &str = "msg_id AS msgId, room_id AS roomId, seq,
 sender_kind AS senderKind, sender_id AS senderId,
 IF deleted_at = NONE { body } ELSE { NULL } AS body,
 IF deleted_at = NONE { target } ELSE { NULL } AS target,
 deleted_at != NONE AS deleted, <string> created_at AS createdAt,
 IF deleted_at = NONE { NULL } ELSE { <string> deleted_at } AS deletedAt";
const BLOCKED_PEERS: &str = "
LET $blocked_out = IF $actor = '' { [] } ELSE { (SELECT VALUE blocked_user FROM user_block WHERE blocker_user = $actor) };
LET $blocked_in = IF $actor = '' { [] } ELSE { (SELECT VALUE blocker_user FROM user_block WHERE blocked_user = $actor) };
LET $blocked = array::distinct(array::concat($blocked_out, $blocked_in));
";
const NOT_BLOCKED: &str = "NOT (array::len($blocked) > 0 AND ((sender_kind = 'human' AND sender_id IN $blocked) OR (sender_kind = 'machine' AND sender_owner != NONE AND sender_owner != NULL AND sender_owner IN $blocked)))";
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
            IF ($room.kind ?? 'standard') = 'direct' AND $room.org_user = NONE {{
                LET $peer = IF $room.direct_user = $actor {{ $room.created_by }} ELSE {{ $room.direct_user }};
                IF $peer != NONE AND $peer != NULL {{
                    IF array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$actor, $peer]))) > 0
                       OR array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$peer, $actor]))) > 0 {{
                        THROW 'rooms:forbidden';
                    }};
                }};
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
            {BLOCKED_PEERS}
            LET $messages = (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND seq > $after AND {NOT_BLOCKED} ORDER BY seq LIMIT $cap);
            LET $visible_last = IF array::len($blocked) = 0 {{
                $room.last_seq ?? 0
            }} ELSE {{
                (SELECT VALUE seq FROM room_message WHERE room_id = $scope AND {NOT_BLOCKED} ORDER BY seq DESC LIMIT 1)[0] ?? 0
            }};
            RETURN {{ messages: $messages, hasMore: false, lastSeq: $visible_last }};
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
        Ok(self
            .room_message_with_owner(room, caller, machines, msg)
            .await?
            .message)
    }

    pub(crate) async fn room_message_with_owner(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        msg: &str,
    ) -> anyhow::Result<RoomMessageWithOwner> {
        // `senderHandle` は解決しない。呼び出し元は削除前の所有者確認・通報検証・購読の読み直しだけで、
        // 購読は一括解決済みの handle を引き継ぐ（1 件ずつ user を引かない）。
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            message: RoomMessage,
            sender_owner: Option<String>,
        }
        let raw: Raw = self.mailbox_transaction(Mode::Read, &format!("
            LET $meta = (SELECT sender_owner FROM room_message WHERE room_id = $scope AND msg_id = $msg)[0];
            IF $meta = NONE {{ THROW 'rooms:not_found' }};
            LET $message = (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND msg_id = $msg)[0];
            RETURN {{ message: $message, senderOwner: IF $meta.sender_owner = NULL {{ NONE }} ELSE {{ $meta.sender_owner }} }};
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"msg":msg})).await?;
        Ok(RoomMessageWithOwner {
            message: raw.message,
            sender_owner: raw.sender_owner,
        })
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
        #[serde(rename_all = "camelCase")]
        struct Raw {
            snapshot: MailboxSnapshot,
            deleted: BTreeSet<String>,
            cursor_seq: Option<u64>,
        }
        let raw: Raw = self.mailbox_transaction(Mode::Read, &format!("
            {BLOCKED_PEERS}
            LET $raw_seqs = IF $after = NULL {{ [] }} ELSE {{ (SELECT VALUE seq FROM room_message WHERE room_id = $scope AND seq > $after ORDER BY seq LIMIT 200) }};
            LET $cursor = IF $after = NULL {{ $room.last_seq ?? 0 }} ELSE {{ array::last($raw_seqs) ?? $after }};
            LET $messages = IF $after = NULL {{ [] }} ELSE {{ (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND seq > $after AND seq <= $cursor AND {NOT_BLOCKED} ORDER BY seq) }};
            LET $visible_last = IF array::len($blocked) = 0 {{
                $room.last_seq ?? 0
            }} ELSE {{
                (SELECT VALUE seq FROM room_message WHERE room_id = $scope AND {NOT_BLOCKED} ORDER BY seq DESC LIMIT 1)[0] ?? 0
            }};
            RETURN {{ snapshot: {{ roomId: $scope, lastSeq: $visible_last, messages: $messages }}, deleted: (SELECT VALUE msg_id FROM room_message WHERE room_id = $scope AND deleted_at != NONE AND seq <= $cursor), cursorSeq: $cursor }};
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"after":after})).await?;
        let mut snapshot = MailboxSnapshot {
            deleted_ids: raw.deleted,
            cursor_seq: raw.cursor_seq,
            ..raw.snapshot
        };
        self.attach_sender_handles(&mut snapshot.messages).await?;
        Ok(snapshot)
    }

    pub(crate) async fn mailbox_changes(
        &self,
        room: &str,
        caller: &Caller,
        machines: &BTreeSet<String>,
        cursor: u64,
        deleted: &BTreeSet<String>,
    ) -> anyhow::Result<MailboxChanges> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            messages: Vec<RoomMessage>,
            next_cursor: u64,
            skipped_deleted_ids: Vec<String>,
        }
        let mut raw: Raw = self.mailbox_transaction(Mode::Read, &format!("
            {BLOCKED_PEERS}
            LET $raw_new = (SELECT VALUE seq FROM room_message WHERE room_id = $scope AND seq > $cursor ORDER BY seq LIMIT 200);
            LET $next_cursor = array::last($raw_new) ?? $cursor;
            LET $new_msgs = IF $next_cursor > $cursor {{
                (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND seq > $cursor AND seq <= $next_cursor AND {NOT_BLOCKED} ORDER BY seq)
            }} ELSE {{ [] }};
            LET $del_msgs = (SELECT {FIELDS} FROM room_message WHERE room_id = $scope AND deleted_at != NONE AND seq <= $cursor AND msg_id NOT IN $deleted AND {NOT_BLOCKED} ORDER BY seq LIMIT 200);
            LET $skipped_del = IF array::len($blocked) > 0 {{
                (SELECT VALUE msg_id FROM room_message WHERE room_id = $scope AND deleted_at != NONE AND seq <= $cursor AND msg_id NOT IN $deleted AND NOT ({NOT_BLOCKED}) LIMIT 200)
            }} ELSE {{ [] }};
            RETURN {{ messages: array::concat($del_msgs, $new_msgs), nextCursor: $next_cursor, skippedDeletedIds: $skipped_del }};
        "), json!({"scope":room,"actor":caller.usr_id,"machines":machines,"cursor":cursor,"deleted":deleted})).await?;
        self.attach_sender_handles(&mut raw.messages).await?;
        Ok(MailboxChanges {
            messages: raw.messages,
            next_cursor: raw.next_cursor,
            skipped_deleted_ids: raw.skipped_deleted_ids,
        })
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
