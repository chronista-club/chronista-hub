//! 表示用の `@handle` / Room 名を、ID を返す行へ additive に添える。
//!
//! ID（`senderId`・`memberUser`・`orgUser`・`roomId` …）はコマンド・認可・同一性判定の正本のまま変えない。
//! 添える名前は record id 直引きの一括 query で解決する（行ごとの問い合わせはしない）。
//! 識別子（表・列名）は `&'static str` に限り、ID は bind で渡す。
//! 名前が無い（handle 未取得・Room 消滅）ときは key ごと省き、旧クライアントにも無害な optional に留める。
use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{RoomMessage, Storage};

/// `usr_id` を持つ列 → 添える handle の列。
const USER_LINKS: [(&str, &str); 4] = [
    ("memberUser", "memberHandle"),
    ("inviterUser", "inviterHandle"),
    ("inviteeUser", "inviteeHandle"),
    ("orgUser", "orgHandle"),
];
/// `room_id` を持つ列 → 添える Room 名の列（Room 招待トレイ用）。
const ROOM_LINKS: [(&str, &str); 1] = [("roomId", "roomName")];

impl Storage {
    /// `table` の record id 群から `field` を 1 query で引く。存在しない record・値の無い行は結果に出ない。
    async fn names_by_record(
        &self,
        table: &'static str,
        key: &'static str,
        field: &'static str,
        ids: BTreeSet<String>,
    ) -> anyhow::Result<BTreeMap<String, String>> {
        if ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        #[derive(Deserialize)]
        struct Row {
            key: Option<String>,
            name: Option<String>,
        }
        let rows: Vec<Row> = self
            .room_query(
                &format!(
                    "SELECT {key} AS key, {field} AS name
                     FROM array::map($ids, |$i| type::record('{table}', $i))"
                ),
                json!({ "ids": ids }),
            )
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|r| Some((r.key?, r.name?)))
            .collect())
    }

    /// `usr_id` → `handle`（handle 未取得の人は含まれない）。
    pub(crate) async fn handles_by_usr_id(
        &self,
        ids: BTreeSet<String>,
    ) -> anyhow::Result<BTreeMap<String, String>> {
        self.names_by_record("user", "usr_id", "handle", ids).await
    }

    /// 人の発言に `senderHandle` を添える。Machine（`machine`）の発言は `None` のまま。
    pub(crate) async fn attach_sender_handles(
        &self,
        messages: &mut [RoomMessage],
    ) -> anyhow::Result<()> {
        let ids = messages
            .iter()
            .filter(|m| m.sender_kind == "human")
            .map(|m| m.sender_id.clone())
            .collect();
        let handles = self.handles_by_usr_id(ids).await?;
        for m in messages.iter_mut().filter(|m| m.sender_kind == "human") {
            m.sender_handle = handles.get(&m.sender_id).cloned();
        }
        Ok(())
    }

    /// 招待・メンバー行に `*Handle` / `roomName` を添える（user 表・room 表をそれぞれ最大 1 query）。
    pub(crate) async fn attach_display_names<'a>(
        &self,
        rows: impl IntoIterator<Item = &'a mut Value>,
    ) -> anyhow::Result<()> {
        let mut rows: Vec<&mut Value> = rows.into_iter().collect();
        let collect = |links: &[(&str, &str)]| -> BTreeSet<String> {
            rows.iter()
                .flat_map(|row| {
                    links
                        .iter()
                        .filter_map(|(src, _)| row.get(*src)?.as_str().map(str::to_string))
                })
                .collect()
        };
        let (users, rooms) = (collect(&USER_LINKS), collect(&ROOM_LINKS));
        let handles = self.handles_by_usr_id(users).await?;
        let names = self
            .names_by_record("room", "room_id", "name", rooms)
            .await?;
        for row in rows.iter_mut() {
            for (links, table) in [(&USER_LINKS[..], &handles), (&ROOM_LINKS[..], &names)] {
                for (src, dst) in links {
                    let name = row
                        .get(*src)
                        .and_then(Value::as_str)
                        .and_then(|id| table.get(id))
                        .cloned();
                    if let (Some(name), Some(obj)) = (name, row.as_object_mut()) {
                        obj.insert((*dst).to_string(), json!(name));
                    }
                }
            }
        }
        Ok(())
    }
}
