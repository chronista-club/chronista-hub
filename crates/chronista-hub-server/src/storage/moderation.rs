//! UGC モデレーション永続層: 利用規約同意・ユーザーブロック・通報管理（STORE-2 / Guideline 1.2）。
//! SurrealDB 3.3.4 / 4.0.0 互換のため、複合 UNIQUE 索引列への `OR` / `IN $let` は使わず
//! `type::record(...)` 直引きと単一等価 `DELETE` だけで構成する。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{RoomFault, Storage, new_usr_id, retry_on_conflict_with_limit};
use crate::model::UserEntry;
use crate::moderation::{CURRENT_TERMS_VERSION, contains_disallowed_char};
use crate::presence::Caller;

pub const REPORT_REASONS: &[&str] = &[
    "spam",
    "harassment",
    "hate_speech",
    "inappropriate",
    "illegal",
    "other",
];

pub const REPORT_STATUSES: &[&str] = &["open", "reviewing", "resolved", "dismissed"];
pub const MAX_REPORT_DETAIL_CHARS: usize = 1000;
pub const MAX_REPORTS_PER_HOUR: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlockedUser {
    pub usr_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AbuseReport {
    pub report_id: String,
    pub reporter_user: String,
    pub target_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msg_id: Option<String>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_snapshot: Option<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct ReportInput {
    pub target_kind: String,
    pub room_id: Option<String>,
    pub msg_id: Option<String>,
    pub target_user: Option<String>,
    pub reason: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ReportUpdate {
    pub status: Option<String>,
    pub resolution_note: Option<Option<String>>,
    pub delete_message: bool,
}

const REPORT_FIELDS: &str = "
    report_id AS reportId,
    reporter_user AS reporterUser,
    target_kind AS targetKind,
    target_user AS targetUser,
    room_id AS roomId,
    msg_id AS msgId,
    reason,
    detail,
    message_snapshot AS messageSnapshot,
    status,
    resolution_note AS resolutionNote,
    IF resolved_at = NONE { NULL } ELSE { <string> resolved_at } AS resolvedAt,
    <string> created_at AS createdAt
";

fn validate_optional_text(
    raw: Option<&str>,
    max_chars: usize,
) -> Result<Option<String>, RoomFault> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if s.chars().count() > max_chars || contains_disallowed_char(s) {
        return Err(RoomFault::BadRequest);
    }
    Ok(Some(s.to_string()))
}

impl Storage {
    pub async fn accept_terms(
        &self,
        usr_id: &str,
        version: &str,
    ) -> anyhow::Result<Option<UserEntry>> {
        if version != CURRENT_TERMS_VERSION {
            return Err(RoomFault::BadRequest.into());
        }
        self.db()
            .conn()
            .query(
                "UPDATE type::record('user', $usr)
                 SET terms_accepted_at = time::now(), terms_version = $ver
                 WHERE account_type = 'user'",
            )
            .bind(("usr", usr_id.to_string()))
            .bind(("ver", version.to_string()))
            .await?
            .check()?;
        self.get_user_by_id(usr_id).await
    }

    pub async fn block_user(&self, blocker: &str, target: &str) -> anyhow::Result<BlockedUser> {
        if blocker == target {
            return Err(RoomFault::BadRequest.into());
        }
        let (blocker_s, target_s) = (blocker.to_string(), target.to_string());
        retry_on_conflict_with_limit("block_user", 8, || async {
            let mut resp = self
                .db()
                .conn()
                .query(
                    "BEGIN TRANSACTION;
                    UPDATE type::record('user', $blocker) SET membership_revision = (membership_revision ?? 0) + 1;
                    UPDATE type::record('user', $target) SET membership_revision = (membership_revision ?? 0) + 1;
                    LET $b_row = (SELECT usr_id, account_type FROM ONLY type::record('user', $blocker));
                    LET $t_row = (SELECT usr_id, account_type, handle, display_name FROM ONLY type::record('user', $target));
                    IF $b_row = NONE OR $b_row.account_type != 'user' { THROW 'rooms:forbidden' };
                    IF $t_row = NONE OR $t_row.account_type != 'user' { THROW 'rooms:not_found' };
                    UPSERT type::record('user_block', [$blocker, $target]) SET
                        blocker_user = $blocker,
                        blocked_user = $target,
                        created_at = created_at ?? time::now();
                    DELETE hub_follow WHERE follower_user = $blocker AND target_user = $target;
                    DELETE hub_follow WHERE follower_user = $target AND target_user = $blocker;
                    DELETE room_invite WHERE inviter_user = $blocker AND invitee_user = $target;
                    DELETE room_invite WHERE inviter_user = $target AND invitee_user = $blocker;
                    DELETE org_invite WHERE inviter_user = $blocker AND invitee_user = $target;
                    DELETE org_invite WHERE inviter_user = $target AND invitee_user = $blocker;
                    LET $c = (SELECT VALUE <string> created_at FROM ONLY type::record('user_block', [$blocker, $target]));
                    RETURN {
                        usrId: $target,
                        handle: IF $t_row.handle = NONE OR $t_row.handle = NULL { NONE } ELSE { $t_row.handle },
                        displayName: IF $t_row.display_name = NONE OR $t_row.display_name = NULL { NONE } ELSE { $t_row.display_name },
                        createdAt: $c
                    };
                    COMMIT TRANSACTION;",
                )
                .bind(("blocker", blocker_s.clone()))
                .bind(("target", target_s.clone()))
                .await?;
            let errors = resp.take_errors();
            if !errors.is_empty() {
                let message = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                if message.contains("rooms:forbidden") {
                    return Err(RoomFault::Forbidden.into());
                }
                if message.contains("rooms:not_found") {
                    return Err(RoomFault::NotFound.into());
                }
                anyhow::bail!("{message}");
            }
            for index in (0..resp.num_statements()).rev() {
                let value: surrealdb::types::Value = resp.take(index)?;
                if matches!(
                    value,
                    surrealdb::types::Value::None | surrealdb::types::Value::Null
                ) {
                    continue;
                }
                return Ok(serde_json::from_value(value.into_json_value())?);
            }
            anyhow::bail!("empty block_user result")
        })
        .await
    }

    pub async fn unblock_user(&self, blocker: &str, target: &str) -> anyhow::Result<bool> {
        let (blocker_s, target_s) = (blocker.to_string(), target.to_string());
        retry_on_conflict_with_limit("unblock_user", 8, || async {
            let mut resp = self
                .db()
                .conn()
                .query(
                    "BEGIN TRANSACTION;
                    UPDATE type::record('user', $blocker) SET membership_revision = (membership_revision ?? 0) + 1;
                    UPDATE type::record('user', $target) SET membership_revision = (membership_revision ?? 0) + 1;
                    LET $existed = array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$blocker, $target]))) > 0;
                    DELETE type::record('user_block', [$blocker, $target]);
                    RETURN $existed;
                    COMMIT TRANSACTION;",
                )
                .bind(("blocker", blocker_s.clone()))
                .bind(("target", target_s.clone()))
                .await?;
            let errors = resp.take_errors();
            if !errors.is_empty() {
                let message = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                anyhow::bail!("{message}");
            }
            for index in (0..resp.num_statements()).rev() {
                let value: surrealdb::types::Value = resp.take(index)?;
                if matches!(
                    value,
                    surrealdb::types::Value::None | surrealdb::types::Value::Null
                ) {
                    continue;
                }
                return Ok(serde_json::from_value(value.into_json_value())?);
            }
            anyhow::bail!("empty unblock_user result")
        })
        .await
    }

    pub async fn list_blocked_users(&self, blocker: &str) -> anyhow::Result<Vec<BlockedUser>> {
        #[derive(Deserialize)]
        struct Row {
            blocked_user: String,
            created_at: String,
        }
        let rows: Vec<Row> = self
            .room_query(
                "SELECT blocked_user, <string> created_at AS created_at
                 FROM user_block WHERE blocker_user = $blocker ORDER BY created_at DESC",
                json!({ "blocker": blocker }),
            )
            .await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let ids: BTreeSet<String> = rows.iter().map(|r| r.blocked_user.clone()).collect();
        #[derive(Deserialize)]
        struct UserMeta {
            usr_id: Option<String>,
            handle: Option<String>,
            display_name: Option<String>,
        }
        let metas: Vec<UserMeta> = self
            .room_query(
                "SELECT usr_id, handle, display_name
                 FROM array::map($ids, |$i| type::record('user', $i))",
                json!({ "ids": ids }),
            )
            .await?;
        let map: BTreeMap<String, (Option<String>, Option<String>)> = metas
            .into_iter()
            .filter_map(|m| Some((m.usr_id?, (m.handle, m.display_name))))
            .collect();
        Ok(rows
            .into_iter()
            .map(|r| {
                let (handle, display_name) = map.get(&r.blocked_user).cloned().unwrap_or_default();
                BlockedUser {
                    usr_id: r.blocked_user,
                    handle,
                    display_name,
                    created_at: r.created_at,
                }
            })
            .collect())
    }

    pub async fn blocked_peer_ids(&self, usr_id: &str) -> anyhow::Result<BTreeSet<String>> {
        if usr_id.is_empty() {
            return Ok(BTreeSet::new());
        }
        // 双方向を同一トランザクションのスナップショットで読み、方向切替競合での漏れを防ぐ。
        let mut resp = self
            .db()
            .conn()
            .query(
                "BEGIN TRANSACTION;
                LET $out = (SELECT VALUE blocked_user FROM user_block WHERE blocker_user = $u);
                LET $in = (SELECT VALUE blocker_user FROM user_block WHERE blocked_user = $u);
                RETURN array::distinct(array::concat($out, $in));
                COMMIT TRANSACTION;",
            )
            .bind(("u", usr_id.to_string()))
            .await?;
        let errors = resp.take_errors();
        if !errors.is_empty() {
            anyhow::bail!(
                "{}",
                errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
        for index in (0..resp.num_statements()).rev() {
            let value: surrealdb::types::Value = resp.take(index)?;
            if matches!(
                value,
                surrealdb::types::Value::None | surrealdb::types::Value::Null
            ) {
                continue;
            }
            let peers: Vec<String> = serde_json::from_value(value.into_json_value())?;
            return Ok(peers.into_iter().collect());
        }
        Ok(BTreeSet::new())
    }

    pub async fn create_abuse_report(
        &self,
        caller: &Caller,
        machines: &BTreeSet<String>,
        input: ReportInput,
    ) -> anyhow::Result<(AbuseReport, bool)> {
        if !REPORT_REASONS.contains(&input.reason.as_str()) {
            return Err(RoomFault::BadRequest.into());
        }
        let detail = validate_optional_text(input.detail.as_deref(), MAX_REPORT_DETAIL_CHARS)?;

        let (target_kind, target_user, room_id, msg_id, snapshot) = match input.target_kind.as_str()
        {
            "message" => {
                let rid = input
                    .room_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or(RoomFault::BadRequest)?
                    .to_string();
                let mid = input
                    .msg_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or(RoomFault::BadRequest)?
                    .to_string();
                let fetched = self
                    .room_message_with_owner(&rid, caller, machines, &mid)
                    .await?;
                if fetched.message.deleted {
                    return Err(RoomFault::BadRequest.into());
                }
                let target_u = if fetched.message.sender_kind == "human" {
                    if fetched.message.sender_id == caller.usr_id {
                        return Err(RoomFault::BadRequest.into());
                    }
                    (fetched.message.sender_id != "deleted").then_some(fetched.message.sender_id)
                } else {
                    if fetched.sender_owner.as_deref() == Some(caller.usr_id.as_str()) {
                        return Err(RoomFault::BadRequest.into());
                    }
                    fetched.sender_owner
                };
                (
                    "message",
                    target_u,
                    Some(rid),
                    Some(mid),
                    fetched.message.body,
                )
            }
            "user" => {
                let raw_target = input
                    .target_user
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or(RoomFault::BadRequest)?;
                let target = self
                    .resolve_room_account(raw_target, &caller.usr_id)
                    .await?
                    .filter(|u| u.account_type == "user")
                    .ok_or(RoomFault::NotFound)?;
                if target.usr_id == caller.usr_id {
                    return Err(RoomFault::BadRequest.into());
                }
                ("user", Some(target.usr_id), None, None, None)
            }
            _ => return Err(RoomFault::BadRequest.into()),
        };

        let report_id = new_usr_id().replacen("usr_", "rpt_", 1);
        let reporter = caller.usr_id.clone();
        let reason = input.reason.clone();
        let kind_s = target_kind.to_string();
        let sql = format!(
            "BEGIN TRANSACTION;
            UPDATE type::record('user', $reporter) SET membership_revision = (membership_revision ?? 0) + 1;
            LET $existing = IF $kind = 'message' {{
                (SELECT {REPORT_FIELDS} FROM abuse_report
                 WHERE reporter_user = $reporter AND target_kind = 'message'
                   AND room_id = $room_id AND msg_id = $msg_id AND status = 'open'
                 LIMIT 1)[0]
            }} ELSE {{
                (SELECT {REPORT_FIELDS} FROM abuse_report
                 WHERE reporter_user = $reporter AND target_kind = 'user'
                   AND target_user = $target_user AND status = 'open'
                 LIMIT 1)[0]
            }};
            IF $existing = NONE {{
                IF $kind = 'user' {{
                    UPDATE type::record('user', $target_user) SET membership_revision = (membership_revision ?? 0) + 1;
                    LET $t_row = (SELECT usr_id, account_type FROM ONLY type::record('user', $target_user));
                    IF $t_row = NONE OR $t_row.account_type != 'user' {{
                        THROW 'rooms:not_found';
                    }};
                }};
                LET $recent = (SELECT VALUE report_id FROM abuse_report
                    WHERE reporter_user = $reporter AND created_at > time::now() - 1h);
                IF array::len($recent) >= $max_per_hour {{
                    THROW 'moderation:rate_limited';
                }};
                CREATE type::record('abuse_report', $id) CONTENT {{
                    report_id: $id,
                    reporter_user: $reporter,
                    target_kind: $kind,
                    target_user: IF $target_user = NULL {{ NONE }} ELSE {{ $target_user }},
                    room_id: IF $room_id = NULL {{ NONE }} ELSE {{ $room_id }},
                    msg_id: IF $msg_id = NULL {{ NONE }} ELSE {{ $msg_id }},
                    reason: $reason,
                    detail: IF $detail = NULL {{ NONE }} ELSE {{ $detail }},
                    message_snapshot: IF $snapshot = NULL {{ NONE }} ELSE {{ $snapshot }},
                    status: 'open'
                }};
            }};
            LET $final_report = IF $existing != NONE {{
                $existing
            }} ELSE {{
                (SELECT {REPORT_FIELDS} FROM ONLY type::record('abuse_report', $id))
            }};
            RETURN {{ report: $final_report, created: $existing = NONE }};
            COMMIT TRANSACTION;"
        );

        #[derive(Deserialize)]
        struct Out {
            report: AbuseReport,
            created: bool,
        }

        let out = retry_on_conflict_with_limit("create_abuse_report", 8, || async {
            let mut resp = self
                .db()
                .conn()
                .query(&sql)
                .bind(("id", report_id.clone()))
                .bind(("reporter", reporter.clone()))
                .bind(("kind", kind_s.clone()))
                .bind(("target_user", target_user.clone()))
                .bind(("room_id", room_id.clone()))
                .bind(("msg_id", msg_id.clone()))
                .bind(("reason", reason.clone()))
                .bind(("detail", detail.clone()))
                .bind(("snapshot", snapshot.clone()))
                .bind(("max_per_hour", MAX_REPORTS_PER_HOUR))
                .await?;
            let errors = resp.take_errors();
            if !errors.is_empty() {
                let message = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                if message.contains("moderation:rate_limited") {
                    anyhow::bail!("report rate limit exceeded");
                }
                if message.contains("rooms:not_found") {
                    return Err(RoomFault::NotFound.into());
                }
                anyhow::bail!("{message}");
            }
            for index in (0..resp.num_statements()).rev() {
                let value: surrealdb::types::Value = resp.take(index)?;
                if matches!(
                    value,
                    surrealdb::types::Value::None | surrealdb::types::Value::Null
                ) {
                    continue;
                }
                let parsed: Out = serde_json::from_value(value.into_json_value())?;
                return Ok(parsed);
            }
            anyhow::bail!("empty create_abuse_report result")
        })
        .await?;
        Ok((out.report, out.created))
    }

    pub async fn list_abuse_reports(
        &self,
        status: Option<&str>,
        limit: usize,
    ) -> anyhow::Result<Vec<AbuseReport>> {
        let cap = limit.clamp(1, 200);
        match status.map(str::trim).filter(|s| !s.is_empty()) {
            Some(st) if REPORT_STATUSES.contains(&st) => {
                self.room_query(
                    &format!(
                        "SELECT {REPORT_FIELDS} FROM abuse_report
                         WHERE status = $st ORDER BY created_at DESC LIMIT $cap"
                    ),
                    json!({ "st": st, "cap": cap }),
                )
                .await
            }
            Some(_) => Err(RoomFault::BadRequest.into()),
            None => {
                self.room_query(
                    &format!(
                        "SELECT {REPORT_FIELDS} FROM abuse_report
                         ORDER BY created_at DESC LIMIT $cap"
                    ),
                    json!({ "cap": cap }),
                )
                .await
            }
        }
    }

    pub async fn update_abuse_report(
        &self,
        report_id: &str,
        update: ReportUpdate,
    ) -> anyhow::Result<(AbuseReport, bool)> {
        if let Some(st) = update.status.as_deref()
            && !REPORT_STATUSES.contains(&st)
        {
            return Err(RoomFault::BadRequest.into());
        }
        let set_note = update.resolution_note.is_some();
        let note = match &update.resolution_note {
            Some(opt) => validate_optional_text(opt.as_deref(), MAX_REPORT_DETAIL_CHARS)?,
            None => None,
        };
        let report_id_s = report_id.to_string();
        let status_opt = update.status.clone();
        let delete_message = update.delete_message;
        retry_on_conflict_with_limit("update_abuse_report", 8, || async {
            let mut resp = self
                .db()
                .conn()
                .query(format!(
                    "BEGIN TRANSACTION;
                    LET $existing = (SELECT * FROM ONLY type::record('abuse_report', $id));
                    IF $existing = NONE {{ THROW 'rooms:not_found' }};
                    LET $next_status = IF $status = NONE OR $status = NULL {{ $existing.status }} ELSE {{ $status }};
                    LET $has_msg = $del_msg = true
                        AND $existing.room_id != NONE
                        AND $existing.msg_id != NONE
                        AND array::len((SELECT VALUE msg_id FROM room_message WHERE room_id = $existing.room_id AND msg_id = $existing.msg_id)) > 0;
                    IF $has_msg {{
                        UPDATE room_message
                            SET body = '', target = NONE, deleted_at = deleted_at ?? time::now()
                            WHERE room_id = $existing.room_id AND msg_id = $existing.msg_id;
                    }};
                    UPDATE type::record('abuse_report', $id) SET
                        status = $next_status,
                        resolution_note = IF $set_note {{ IF $note = NONE OR $note = NULL {{ NONE }} ELSE {{ $note }} }} ELSE {{ resolution_note }},
                        resolved_at = IF $next_status IN ['resolved', 'dismissed'] {{ resolved_at ?? time::now() }} ELSE {{ NONE }};
                    LET $updated = (SELECT {REPORT_FIELDS} FROM ONLY type::record('abuse_report', $id));
                    RETURN {{ report: $updated, messageDeleted: $has_msg }};
                    COMMIT TRANSACTION;"
                ))
                .bind(("id", report_id_s.clone()))
                .bind(("status", status_opt.clone()))
                .bind(("set_note", set_note))
                .bind(("note", note.clone()))
                .bind(("del_msg", delete_message))
                .await?;
            let errors = resp.take_errors();
            if !errors.is_empty() {
                let message = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                if message.contains("rooms:not_found") {
                    return Err(RoomFault::NotFound.into());
                }
                anyhow::bail!("{message}");
            }
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Out {
                report: AbuseReport,
                message_deleted: bool,
            }
            for index in (0..resp.num_statements()).rev() {
                let value: surrealdb::types::Value = resp.take(index)?;
                if matches!(
                    value,
                    surrealdb::types::Value::None | surrealdb::types::Value::Null
                ) {
                    continue;
                }
                let out: Out = serde_json::from_value(value.into_json_value())?;
                return Ok((out.report, out.message_deleted));
            }
            anyhow::bail!("empty update_abuse_report result")
        })
        .await
    }
}
