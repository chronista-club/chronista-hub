//! 自分の在席（扉）の永続化と、初回起動時の公開範囲デフォルト解決。
//!
//! 保存値（`usr_id` ごと）:
//! - キーなし（`Ok(None)`）: 未選択。初回起動時は参加中の全 Org / Channel への `指定公開`（未参加なら `自分のみ`）。
//! - `null`（`Ok(Some(None))`）: 明示的に「オフ」を選択済み。再起動・再接続しても自動点灯しない。
//! - オブジェクト（`Ok(Some(Some(d)))`）: 保存済みの公開範囲・公開先・サマリーを復元する。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chronista_hub_sdk::{Audience, HumanSummary, Organization, Room, Visibility};

use crate::persist::{
    StoreError, ensure_corrupt_marker, has_corrupt_backup, read_json, read_json_recovering,
    remove_corrupt_backups, write_json_atomic,
};
use crate::snapshot::DesiredPresence;

/// Hub サーバー（`REQ-PRESENCE-006`）の `audience.groups` 上限。
pub const MAX_AUDIENCE_GROUPS: usize = 32;

/// 初回デフォルト / `指定公開` クリック時に選ぶ参加グループ一覧（Org → standard Channel → direct Channel、最大 32 件）。
pub fn default_presence_groups(orgs: &[Organization], rooms: &[Room]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push = |id: &str| {
        if !id.is_empty() && out.len() < MAX_AUDIENCE_GROUPS && seen.insert(id.to_string()) {
            out.push(id.to_string());
        }
    };
    for org in orgs {
        push(&org.usr_id);
    }
    for room in rooms {
        if room.kind != "direct" {
            push(&room.room_id);
        }
    }
    for room in rooms {
        if room.kind == "direct" {
            push(&room.room_id);
        }
    }
    out
}

/// 現在の Org / Channel 所属状況から初回デフォルトの `DesiredPresence` を導出する。
pub fn default_desired_presence(orgs: &[Organization], rooms: &[Room]) -> DesiredPresence {
    let groups = default_presence_groups(orgs, rooms);
    if groups.is_empty() {
        DesiredPresence {
            summary: HumanSummary::default(),
            visibility: Visibility::Private,
            audience: None,
        }
    } else {
        DesiredPresence {
            summary: HumanSummary::default(),
            visibility: Visibility::Shared,
            audience: Some(Audience {
                groups,
                ..Default::default()
            }),
        }
    }
}

/// 保存済み `DesiredPresence` の `shared` 公開先から失効グループを取り除き、空になれば `private` に安全退避する。
pub fn sanitize_presence_for_membership(
    mut desired: DesiredPresence,
    orgs: &[Organization],
    rooms: &[Room],
) -> DesiredPresence {
    if desired.visibility != Visibility::Shared {
        desired.audience = None;
        return desired;
    }
    let valid: BTreeSet<&str> = orgs
        .iter()
        .map(|o| o.usr_id.as_str())
        .chain(rooms.iter().map(|r| r.room_id.as_str()))
        .collect();
    let mut aud = desired.audience.unwrap_or_default();
    aud.groups.retain(|g| valid.contains(g.as_str()));
    aud.groups.truncate(MAX_AUDIENCE_GROUPS);
    if aud.groups.is_empty() && aud.users.is_empty() && aud.machines.is_empty() {
        desired.visibility = Visibility::Private;
        desired.audience = None;
    } else {
        desired.audience = Some(aud);
    }
    desired
}

/// 実装はスレッド安全であること。
pub trait PresencePrefStore: Send + Sync {
    /// `Ok(None)` = 未選択、`Ok(Some(None))` = 明示オフ、`Ok(Some(Some(d)))` = 保存済み設定。
    fn get(&self, usr_id: &str) -> Result<Option<Option<DesiredPresence>>, StoreError>;
    fn set(&self, usr_id: &str, desired: Option<&DesiredPresence>) -> Result<(), StoreError>;
}

#[derive(Default)]
pub struct MemoryPresencePrefStore {
    map: Mutex<BTreeMap<String, Option<DesiredPresence>>>,
}

impl MemoryPresencePrefStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PresencePrefStore for MemoryPresencePrefStore {
    fn get(&self, usr_id: &str) -> Result<Option<Option<DesiredPresence>>, StoreError> {
        Ok(lock(&self.map).get(usr_id).cloned())
    }

    fn set(&self, usr_id: &str, desired: Option<&DesiredPresence>) -> Result<(), StoreError> {
        lock(&self.map).insert(usr_id.to_string(), desired.cloned());
        Ok(())
    }
}

struct PrefsState {
    map: BTreeMap<String, Option<DesiredPresence>>,
    fail_closed: bool,
}

/// JSON 1 ファイルに保存する。書き込みは一時ファイル + rename で原子的に置き換える。
pub struct FilePresencePrefStore {
    path: PathBuf,
    state: Mutex<PrefsState>,
}

impl FilePresencePrefStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        let map = read_json(&path)?.unwrap_or_default();
        Ok(Self {
            path,
            state: Mutex::new(PrefsState {
                map,
                fail_closed: false,
            }),
        })
    }

    /// 破損した JSON を `.corrupt.*` へ退避し、明示的に再設定されるまで fail-closed（オフ）で起動する。
    pub fn open_recovering(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        let (loaded, recovered) = read_json_recovering(&path)?;
        let fail_closed = recovered || has_corrupt_backup(&path);
        Ok(Self {
            path,
            state: Mutex::new(PrefsState {
                map: loaded.unwrap_or_default(),
                fail_closed,
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// アカウント削除時など、メモリ上の在席設定を空にし `presence-prefs.json` と `.corrupt.*` 退避も削除する。
    pub fn clear(&self) -> Result<(), StoreError> {
        let mut state = lock(&self.state);
        state.map.clear();
        let primary_err = match std::fs::remove_file(&self.path) {
            Ok(()) => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(StoreError(format!("remove {}: {e}", self.path.display()))),
        };
        let backup_err = remove_corrupt_backups(&self.path).err();
        state.fail_closed = backup_err.is_some() && has_corrupt_backup(&self.path);
        match primary_err.or(backup_err) {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

impl PresencePrefStore for FilePresencePrefStore {
    fn get(&self, usr_id: &str) -> Result<Option<Option<DesiredPresence>>, StoreError> {
        let state = lock(&self.state);
        if let Some(entry) = state.map.get(usr_id) {
            return Ok(Some(entry.clone()));
        }
        if state.fail_closed {
            // Fail closed: 破損復旧後は明示的な保存まで自動 Shared 公開へ倒さない。
            return Ok(Some(None));
        }
        Ok(None)
    }

    fn set(&self, usr_id: &str, desired: Option<&DesiredPresence>) -> Result<(), StoreError> {
        let mut state = lock(&self.state);
        if state.fail_closed {
            // 起動時の退避が権限不足などで失敗していても、上書き前に永続的な印を残す。
            ensure_corrupt_marker(&self.path)?;
        }
        let mut next = state.map.clone();
        next.insert(usr_id.to_string(), desired.cloned());
        write_json_atomic(&self.path, &next, false)?;
        state.map = next;
        Ok(())
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::test_dir;

    fn org(id: &str) -> Organization {
        Organization {
            usr_id: id.into(),
            handle: id.into(),
            display_name: None,
            canonical_path: format!("/@{id}"),
            account_type: "org".into(),
            role: "member".into(),
        }
    }

    fn room(id: &str, kind: &str) -> Room {
        Room {
            room_id: id.into(),
            name: id.into(),
            org_user: None,
            created_by: "usr_a".into(),
            created_at: "".into(),
            slug: None,
            is_public: false,
            kind: kind.into(),
        }
    }

    #[test]
    fn default_presence_prefers_shared_all_groups_capped_at_32_else_private() {
        assert_eq!(
            default_desired_presence(&[], &[]).visibility,
            Visibility::Private
        );

        let orgs = vec![org("org_1")];
        let mut rooms: Vec<Room> = (0..35)
            .map(|i| room(&format!("rm_{i}"), "standard"))
            .collect();
        rooms.push(room("dm_1", "direct"));
        let d = default_desired_presence(&orgs, &rooms);
        assert_eq!(d.visibility, Visibility::Shared);
        let groups = d.audience.unwrap().groups;
        assert_eq!(groups.len(), MAX_AUDIENCE_GROUPS);
        assert_eq!(groups[0], "org_1");
        assert_eq!(groups[1], "rm_0");
        assert!(!groups.contains(&"dm_1".to_string()));
    }

    #[test]
    fn default_presence_includes_direct_rooms_after_standard_when_under_cap() {
        let rooms = vec![room("dm_1", "direct"), room("rm_1", "standard")];
        let d = default_desired_presence(&[org("org_1")], &rooms);
        assert_eq!(d.audience.unwrap().groups, vec!["org_1", "rm_1", "dm_1"]);
    }

    #[test]
    fn sanitize_prunes_revoked_groups_and_falls_back_to_private_when_empty() {
        let saved = DesiredPresence {
            summary: HumanSummary {
                app: Some("hub".into()),
                status_text: Some("working".into()),
            },
            visibility: Visibility::Shared,
            audience: Some(Audience {
                groups: vec!["org_1".into(), "rm_old".into()],
                ..Default::default()
            }),
        };
        let kept = sanitize_presence_for_membership(saved.clone(), &[org("org_1")], &[]);
        assert_eq!(kept.visibility, Visibility::Shared);
        assert_eq!(kept.audience.unwrap().groups, vec!["org_1"]);

        let fallback = sanitize_presence_for_membership(saved, &[], &[]);
        assert_eq!(fallback.visibility, Visibility::Private);
        assert_eq!(fallback.audience, None);
        assert_eq!(fallback.summary.status_text.as_deref(), Some("working"));
    }

    #[test]
    fn file_store_distinguishes_unset_explicit_off_and_saved_presence() {
        let path = test_dir("presence-prefs").join("presence-prefs.json");
        let store = FilePresencePrefStore::open(&path).unwrap();
        assert_eq!(store.get("usr_a").unwrap(), None);

        let desired = DesiredPresence {
            summary: HumanSummary {
                app: Some("vp".into()),
                status_text: Some("coding".into()),
            },
            visibility: Visibility::Public,
            audience: None,
        };
        store.set("usr_a", Some(&desired)).unwrap();
        store.set("usr_b", None).unwrap();

        let reopened = FilePresencePrefStore::open(&path).unwrap();
        assert_eq!(reopened.get("usr_a").unwrap(), Some(Some(desired)));
        assert_eq!(reopened.get("usr_b").unwrap(), Some(None));
        assert_eq!(reopened.get("usr_c").unwrap(), None);

        reopened.clear().unwrap();
        assert!(!path.exists());
        assert_eq!(reopened.get("usr_a").unwrap(), None);
        assert_eq!(reopened.get("usr_b").unwrap(), None);
        reopened.clear().unwrap();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn clear_empties_memory_even_when_remove_file_fails() {
        let dir = test_dir("presence-clear-fail");
        let path = dir.join("presence-prefs.json");
        let store = FilePresencePrefStore::open(&path).unwrap();
        let desired = DesiredPresence {
            summary: HumanSummary {
                app: Some("hub".into()),
                status_text: Some("busy".into()),
            },
            visibility: Visibility::Private,
            audience: None,
        };
        store.set("usr_a", Some(&desired)).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("child"), b"x").unwrap();

        assert!(store.clear().is_err());
        assert_eq!(store.get("usr_a").unwrap(), None);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn open_recovering_quarantines_corrupt_file_and_resumes_writing() {
        let dir = test_dir("presence-recover");
        let path = dir.join("presence-prefs.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, b"{not json").unwrap();

        let store = FilePresencePrefStore::open_recovering(&path).unwrap();
        assert_eq!(
            store.get("usr_a").unwrap(),
            Some(None),
            "corrupt recovery must fail closed (explicit off) instead of auto-sharing"
        );
        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
            .collect();
        assert_eq!(backups.len(), 1);

        // Second launch before any explicit save must still fail closed.
        let reopened_before_set = FilePresencePrefStore::open_recovering(&path).unwrap();
        assert_eq!(reopened_before_set.get("usr_a").unwrap(), Some(None));

        let desired = DesiredPresence {
            summary: HumanSummary {
                app: Some("hub".into()),
                status_text: Some("back".into()),
            },
            visibility: Visibility::Private,
            audience: None,
        };
        reopened_before_set.set("usr_a", Some(&desired)).unwrap();
        let reopened_after_set = FilePresencePrefStore::open_recovering(&path).unwrap();
        assert_eq!(
            reopened_after_set.get("usr_a").unwrap(),
            Some(Some(desired))
        );
        assert_eq!(
            reopened_after_set.get("usr_b").unwrap(),
            Some(None),
            "unconfigured user stays fail-closed while corrupt backup exists"
        );

        reopened_after_set.clear().unwrap();
        assert!(!path.exists());
        let remaining_backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
            .collect();
        assert!(remaining_backups.is_empty());
        assert_eq!(
            FilePresencePrefStore::open_recovering(&path)
                .unwrap()
                .get("usr_a")
                .unwrap(),
            None
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn set_after_failed_quarantine_preserves_fail_closed_across_restart() {
        use std::os::unix::fs::PermissionsExt;

        struct RestoreDir {
            dir: PathBuf,
        }
        impl Drop for RestoreDir {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o755));
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }

        let dir = test_dir("presence-ro-quarantine");
        let path = dir.join("presence-prefs.json");
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = RestoreDir { dir: dir.clone() };
        std::fs::write(&path, b"{not json").unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        // root 権限などで 0o555 でも書込できる環境ではスキップする。
        let probe = dir.join(".probe");
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            return;
        }

        let store = FilePresencePrefStore::open_recovering(&path).unwrap();
        assert_eq!(store.get("usr_a").unwrap(), Some(None));
        assert!(!has_corrupt_backup(&path));

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let desired = DesiredPresence {
            summary: HumanSummary {
                app: Some("hub".into()),
                status_text: Some("saved".into()),
            },
            visibility: Visibility::Private,
            audience: None,
        };
        store.set("usr_b", Some(&desired)).unwrap();

        let reopened = FilePresencePrefStore::open_recovering(&path).unwrap();
        assert_eq!(reopened.get("usr_b").unwrap(), Some(Some(desired)));
        assert_eq!(
            reopened.get("usr_a").unwrap(),
            Some(None),
            "other user must remain fail-closed across restart after failed initial quarantine"
        );
    }
}
