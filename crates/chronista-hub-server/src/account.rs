//! 本人プロフィールの共有ロジック。HTTP（`/v1/me`）と Unison（`account` チャネル）が同じ検証を通る。
//! Related: `mem_1ChrGL9eBVKgCicPsq64Lx`。

use serde_json::{Value, json};

use crate::model::{UserEntry, canonical_handle};
use crate::storage::Storage;

pub const MAX_DISPLAY_NAME_CHARS: usize = 80;
pub const HANDLE_RULE: &str = "handle must match ^[a-z0-9][a-z0-9-]{0,30}$";
pub const HANDLE_TAKEN: &str = "handle is taken or reserved";
pub const HANDLE_ALREADY_SET: &str = "handle already set; use /settings to rename";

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
