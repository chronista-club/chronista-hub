//! 既読カーソルの永続化。`(usr_id, room_id)` ごとの最後に読んだ seq を、後退させずに保存する。
//! Quint `formal/quint/lobby.qnt` の `CursorStore::get` / `advance` / `remove_room` に対応する。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::persist::{
    StoreError, read_json, read_json_recovering, remove_corrupt_backups, write_json_atomic,
};

/// 実装はスレッド安全であること。`advance` は現在値より大きい seq のときだけ書き、後退しない。
pub trait CursorStore: Send + Sync {
    fn get(&self, usr_id: &str, room_id: &str) -> Result<Option<u64>, StoreError>;
    /// 書いた後の値（現在値以上）を返す。
    fn advance(&self, usr_id: &str, room_id: &str, seq: u64) -> Result<u64, StoreError>;
    fn remove_room(&self, usr_id: &str, room_id: &str) -> Result<(), StoreError>;
}

fn key(usr_id: &str, room_id: &str) -> String {
    format!("{usr_id}/{room_id}")
}

fn advance_map(map: &mut BTreeMap<String, u64>, k: String, seq: u64) -> (u64, bool) {
    let current = map.get(&k).copied();
    match current {
        Some(c) if c >= seq => (c, false),
        _ => {
            map.insert(k, seq);
            (seq, true)
        }
    }
}

#[derive(Default)]
pub struct MemoryCursorStore {
    map: Mutex<BTreeMap<String, u64>>,
}

impl MemoryCursorStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CursorStore for MemoryCursorStore {
    fn get(&self, usr_id: &str, room_id: &str) -> Result<Option<u64>, StoreError> {
        Ok(lock(&self.map).get(&key(usr_id, room_id)).copied())
    }

    fn advance(&self, usr_id: &str, room_id: &str, seq: u64) -> Result<u64, StoreError> {
        Ok(advance_map(&mut lock(&self.map), key(usr_id, room_id), seq).0)
    }

    fn remove_room(&self, usr_id: &str, room_id: &str) -> Result<(), StoreError> {
        lock(&self.map).remove(&key(usr_id, room_id));
        Ok(())
    }
}

/// JSON 1 ファイルに保存する。書き込みは一時ファイル + rename で原子的に置き換える。
pub struct FileCursorStore {
    path: PathBuf,
    map: Mutex<BTreeMap<String, u64>>,
}

impl FileCursorStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        let map = read_json(&path)?.unwrap_or_default();
        Ok(Self {
            path,
            map: Mutex::new(map),
        })
    }

    /// 破損した JSON を `.corrupt.*` へ退避し、空の既読マップで安全に起動する。
    pub fn open_recovering(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        let (loaded, _) = read_json_recovering(&path)?;
        Ok(Self {
            path,
            map: Mutex::new(loaded.unwrap_or_default()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// アカウント削除時など、メモリ上の既読マップを空にし `cursors.json` と `.corrupt.*` 退避も削除する。
    pub fn clear(&self) -> Result<(), StoreError> {
        let mut map = lock(&self.map);
        map.clear();
        let primary_err = match std::fs::remove_file(&self.path) {
            Ok(()) => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(StoreError(format!("remove {}: {e}", self.path.display()))),
        };
        let backup_err = remove_corrupt_backups(&self.path).err();
        match primary_err.or(backup_err) {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

impl CursorStore for FileCursorStore {
    fn get(&self, usr_id: &str, room_id: &str) -> Result<Option<u64>, StoreError> {
        Ok(lock(&self.map).get(&key(usr_id, room_id)).copied())
    }

    fn advance(&self, usr_id: &str, room_id: &str, seq: u64) -> Result<u64, StoreError> {
        let mut map = lock(&self.map);
        let mut next = map.clone();
        let (value, changed) = advance_map(&mut next, key(usr_id, room_id), seq);
        if changed {
            write_json_atomic(&self.path, &next, false)?;
            *map = next;
        }
        Ok(value)
    }

    fn remove_room(&self, usr_id: &str, room_id: &str) -> Result<(), StoreError> {
        let mut map = lock(&self.map);
        let mut next = map.clone();
        if next.remove(&key(usr_id, room_id)).is_some() {
            write_json_atomic(&self.path, &next, false)?;
            *map = next;
        }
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

    fn exercise(store: &dyn CursorStore) {
        assert_eq!(store.get("usr_a", "rm_1").unwrap(), None);
        assert_eq!(store.advance("usr_a", "rm_1", 5).unwrap(), 5);
        assert_eq!(
            store.advance("usr_a", "rm_1", 3).unwrap(),
            5,
            "never rewinds"
        );
        assert_eq!(store.advance("usr_a", "rm_1", 5).unwrap(), 5);
        assert_eq!(store.advance("usr_a", "rm_1", 9).unwrap(), 9);
        assert_eq!(store.get("usr_a", "rm_1").unwrap(), Some(9));
        assert_eq!(store.get("usr_b", "rm_1").unwrap(), None, "keyed by user");
        store.advance("usr_a", "rm_2", 1).unwrap();
        store.remove_room("usr_a", "rm_1").unwrap();
        assert_eq!(store.get("usr_a", "rm_1").unwrap(), None);
        assert_eq!(store.get("usr_a", "rm_2").unwrap(), Some(1));
        assert_eq!(
            store.advance("usr_a", "rm_1", 2).unwrap(),
            2,
            "fresh after purge"
        );
    }

    #[test]
    fn memory_store_is_monotonic_and_purgeable() {
        exercise(&MemoryCursorStore::new());
    }

    #[test]
    fn file_store_is_monotonic_purgeable_and_survives_reopen() {
        let dir = test_dir("cursor");
        let path = dir.join("nested").join("cursors.json");
        exercise(&FileCursorStore::open(&path).unwrap());
        let reopened = FileCursorStore::open(&path).unwrap();
        assert_eq!(reopened.get("usr_a", "rm_1").unwrap(), Some(2));
        assert_eq!(reopened.get("usr_a", "rm_2").unwrap(), Some(1));
        assert_eq!(reopened.advance("usr_a", "rm_2", 0).unwrap(), 1);
        reopened.clear().unwrap();
        assert_eq!(reopened.get("usr_a", "rm_1").unwrap(), None);
        assert_eq!(reopened.get("usr_a", "rm_2").unwrap(), None);
        assert!(!path.exists());
        reopened.clear().unwrap(); // idempotent when file already removed
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name() != "cursors.json")
            .collect();
        assert!(leftovers.is_empty(), "no temp files left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_file_is_an_error_not_a_silent_reset() {
        let dir = test_dir("cursor-corrupt");
        let path = dir.join("cursors.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, b"{not json").unwrap();
        assert!(FileCursorStore::open(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn open_recovering_quarantines_corrupt_file_and_resumes_writing() {
        let dir = test_dir("cursor-recover");
        let path = dir.join("cursors.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, b"{not json").unwrap();

        let store = FileCursorStore::open_recovering(&path).unwrap();
        assert_eq!(store.get("usr_a", "rm_1").unwrap(), None);
        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(store.advance("usr_a", "rm_1", 4).unwrap(), 4);
        assert_eq!(
            FileCursorStore::open(&path)
                .unwrap()
                .get("usr_a", "rm_1")
                .unwrap(),
            Some(4)
        );
        store.clear().unwrap();
        assert!(!path.exists());
        let remaining_backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
            .collect();
        assert!(remaining_backups.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_empties_memory_even_when_remove_file_fails() {
        let dir = test_dir("cursor-clear-fail");
        let path = dir.join("cursors.json");
        let store = FileCursorStore::open(&path).unwrap();
        store.advance("usr_a", "rm_1", 7).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("child"), b"x").unwrap();

        assert!(store.clear().is_err());
        assert_eq!(store.get("usr_a", "rm_1").unwrap(), None);

        std::fs::remove_dir_all(dir).unwrap();
    }
}
