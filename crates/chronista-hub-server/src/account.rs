//! 本人プロフィールの共有ロジック。HTTP（`/v1/me`）と Unison（`account` チャネル）が同じ検証を通る。
//! Related: `mem_1ChrGL9eBVKgCicPsq64Lx`。

use serde_json::{Value, json};

use crate::model::{Publication, RenameOutcome, UserEntry, canonical_handle, role_can_publish};
use crate::presence::{PresenceHub, PresenceKind};
use crate::storage::{DeleteAccountOutcome, Storage};

pub const MAX_DISPLAY_NAME_CHARS: usize = 80;
pub const HANDLE_RULE: &str = "handle must match ^[a-z0-9][a-z0-9-]{0,30}$";
pub const HANDLE_TAKEN: &str = "handle is taken or reserved";
pub const HANDLE_ALREADY_SET: &str = "handle already set; use /settings to rename";

/// 改名後 30 日の固定中。再変更できる時刻を画面に出せるよう `reason` / `until` を添える（HTTP・Unison 共通）。
pub fn cooldown_json(until: &str) -> Value {
    json!({
        "error": "handle was changed less than 30 days ago",
        "reason": "cooldown",
        "until": until,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayNameTooLong;

impl std::fmt::Display for DisplayNameTooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "displayName must be {MAX_DISPLAY_NAME_CHARS} characters or fewer"
        )
    }
}

impl std::error::Error for DisplayNameTooLong {}

/// trim 後の空文字は「呼び名なし」として扱い、上限は Unicode scalar value 数で数える。
pub fn normalize_display_name(raw: Option<&str>) -> Result<Option<&str>, DisplayNameTooLong> {
    let name = raw.map(str::trim).filter(|d| !d.is_empty());
    if name.is_some_and(|d| d.chars().count() > MAX_DISPLAY_NAME_CHARS) {
        return Err(DisplayNameTooLong);
    }
    Ok(name)
}

pub async fn me_json(storage: &Storage, u: &UserEntry) -> anyhow::Result<Value> {
    let reserve = storage.get_reserve_of(&u.usr_id).await?;
    Ok(json!({
        "usrId": u.usr_id,
        "handle": u.handle,
        "displayName": u.display_name,
        "canonicalPath": u.canonical_path(),
        "creoSub": u.creo_sub,
        "handleChangedAt": u.handle_changed_at,
        "reservedHandle": reserve.map(|r| json!({ "handle": r.handle, "expiresAt": r.expires_at })),
        "termsAcceptedAt": u.terms_accepted_at,
        "termsVersion": u.terms_version,
        "requiredTermsVersion": crate::moderation::CURRENT_TERMS_VERSION,
    }))
}

pub async fn update_display_name(
    storage: &Storage,
    me: &UserEntry,
    raw: Option<&str>,
) -> anyhow::Result<UserEntry> {
    let name = normalize_display_name(raw)?;
    storage
        .set_display_name(&me.usr_id, name)
        .await?
        .ok_or_else(|| anyhow::anyhow!("user row vanished while updating displayName"))
}

#[derive(Debug)]
pub enum InitialClaim {
    Claimed(UserEntry),
    /// 同じ handle を既に持っている（再送に対する冪等な no-op）。
    Unchanged(UserEntry),
    AlreadySet,
    Taken,
    Invalid,
}

/// handle を持たない本人だけが初回 claim できる。改名（30 日クールダウン・100 日取り置き）は扱わない。
pub async fn claim_initial_handle(
    storage: &Storage,
    me: UserEntry,
    raw: Option<&str>,
) -> anyhow::Result<InitialClaim> {
    let Some(handle) = raw.and_then(canonical_handle) else {
        return Ok(InitialClaim::Invalid);
    };
    match me.handle.as_deref() {
        Some(current) if current == handle => return Ok(InitialClaim::Unchanged(me)),
        Some(_) => return Ok(InitialClaim::AlreadySet),
        None => {}
    }
    Ok(match storage.claim_handle(&me.usr_id, &handle).await? {
        Some(u) => InitialClaim::Claimed(u),
        None => InitialClaim::Taken,
    })
}

/// 改名の結果。`Cooldown` は 30 日の再変更不可（`until` に解除時刻）。
#[derive(Debug)]
pub enum HandleChange {
    Changed(UserEntry),
    Taken,
    Cooldown { until: String },
    Invalid,
}

/// handle の初回 claim と改名（旧 handle は 100 日取り置き、変えたあと 30 日は固定）。
/// HTTP `PUT /v1/me/handle` と Unison `account.ChangeHandle` が同じ規則を通る。
pub async fn change_handle(
    storage: &Storage,
    me: UserEntry,
    raw: Option<&str>,
) -> anyhow::Result<HandleChange> {
    let Some(handle) = raw.and_then(canonical_handle) else {
        return Ok(HandleChange::Invalid);
    };
    let Some(current) = me.handle.clone() else {
        return Ok(
            match claim_initial_handle(storage, me, Some(&handle)).await? {
                InitialClaim::Claimed(u) | InitialClaim::Unchanged(u) => HandleChange::Changed(u),
                InitialClaim::Taken => HandleChange::Taken,
                InitialClaim::AlreadySet | InitialClaim::Invalid => HandleChange::Invalid,
            },
        );
    };
    if current == handle {
        return Ok(HandleChange::Changed(me));
    }
    Ok(
        match storage.rename_handle(&me.usr_id, &current, &handle).await? {
            RenameOutcome::Renamed(u) => HandleChange::Changed(u),
            RenameOutcome::Taken => HandleChange::Taken,
            RenameOutcome::Cooldown { until } => HandleChange::Cooldown { until },
        },
    )
}

pub fn publication_view(handle: &str, p: &Publication) -> Value {
    json!({
        "slug": p.slug,
        "title": p.title,
        "url": p.url,
        "appId": p.app_id,
        "canonicalPath": format!("/@{handle}/{}", p.slug),
        "updatedAt": p.updated_at,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteAccountResult {
    Deleted { usr_id: String },
    AlreadyDeleted,
}

/// Hub アカウントと個人データを削除する（共通の Creo ID 本体は維持）。
/// 再送で幽霊行を作らないよう、`ensure_user` ではなく `get_user_by_sub` を使う。
/// 呼び出し側の切断で commit 後のメモリ掃除・失効フェンスが途中キャンセルされないよう、独立タスクで完了させる。
pub async fn delete_account(
    storage: &Storage,
    hub: &PresenceHub,
    sub: &str,
    caller_auth_epoch: Option<u64>,
) -> anyhow::Result<DeleteAccountResult> {
    let storage = storage.clone();
    let hub = hub.clone();
    let sub = sub.to_string();
    tokio::spawn(async move {
        let _identity = hub.identity_gate().write().await;
        let _fields_gate = hub.fields_live().lock_lifecycle().await;
        if let Some(epoch) = caller_auth_epoch
            && hub.is_connection_revoked_for_sub(&sub, epoch)
        {
            return Ok(DeleteAccountResult::AlreadyDeleted);
        }
        let Some(me) = storage.get_user_by_sub(&sub).await? else {
            return Ok(DeleteAccountResult::AlreadyDeleted);
        };
        match storage.delete_account(&me).await? {
            DeleteAccountOutcome::Deleted {
                usr_id,
                deleted_field_ids,
                deleted_node_ids,
                deleted_org_ids,
            } => {
                for fid in deleted_field_ids {
                    if let Some(card_id) = hub.fields_live().remove(&fid) {
                        hub.remove(PresenceKind::ClubField, &card_id);
                    }
                }
                for card_id in hub.fields_live().remove_by_performer(&usr_id) {
                    hub.remove(PresenceKind::ClubField, &card_id);
                }
                for nid in deleted_node_ids {
                    hub.remove(PresenceKind::Machine, &nid);
                }
                hub.remove_by_owner(&usr_id);
                for org_id in deleted_org_ids {
                    hub.remove_by_owner(&org_id);
                }
                hub.mark_sub_deleted(&sub);
                tracing::info!(usr_id = %usr_id, "hub account deleted (Creo ID preserved)");
                Ok(DeleteAccountResult::Deleted { usr_id })
            }
            DeleteAccountOutcome::AlreadyDeleted => Ok(DeleteAccountResult::AlreadyDeleted),
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("delete_account task failed: {e}"))?
}

/// 本人が使える名義（handle があれば自分、公開できる役割の団体）。`with_publications` で各名義の公開 URL も付ける。
pub async fn publishers_json(
    storage: &Storage,
    me: &UserEntry,
    with_publications: bool,
) -> anyhow::Result<Vec<Value>> {
    let mut names = Vec::new();
    if let Some(p) = me.public() {
        names.push((p, Value::Null));
    }
    for (org, role) in storage.orgs_of(&me.usr_id).await? {
        if !role_can_publish(&role) {
            continue;
        }
        if let Some(p) = org.public() {
            names.push((p, json!(role)));
        }
    }
    let mut list = Vec::with_capacity(names.len());
    for (p, role) in names {
        let mut v = json!({
            "usrId": p.usr_id, "handle": p.handle, "displayName": p.display_name,
            "accountType": p.account_type, "canonicalPath": p.canonical_path, "role": role,
        });
        if with_publications {
            let pubs = storage.list_publications(&p.usr_id).await?;
            v["publications"] = pubs
                .iter()
                .map(|x| publication_view(&p.handle, x))
                .collect();
        }
        list.push(v);
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_name_trims_and_counts_scalar_values() {
        assert_eq!(normalize_display_name(None), Ok(None));
        assert_eq!(normalize_display_name(Some("   ")), Ok(None));
        assert_eq!(normalize_display_name(Some(" Ann ")), Ok(Some("Ann")));
        let exact = "あ".repeat(MAX_DISPLAY_NAME_CHARS);
        assert_eq!(
            normalize_display_name(Some(&exact)),
            Ok(Some(exact.as_str()))
        );
        let long = "あ".repeat(MAX_DISPLAY_NAME_CHARS + 1);
        assert_eq!(normalize_display_name(Some(&long)), Err(DisplayNameTooLong));
    }
}
