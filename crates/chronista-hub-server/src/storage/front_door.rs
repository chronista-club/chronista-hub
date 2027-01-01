// mem_1Ci1F6wRHYj5EbJ6iQ2Xev — 公開玄関の永続層: 玄関の設定（トグル）、Follow、1 対 1 窓口、導出 Activity Stream。
// 認可の純粋核は formal/lean/PublicHubCore.lean、状態遷移は formal/quint/publichub.qnt。
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::rooms::ROOM_FIELDS;
use super::{Room, RoomFault, Storage, new_usr_id};
use crate::model::UserEntry;

pub const MAX_BIO_CHARS: usize = 500;
pub const MAX_PINNED_LINKS: usize = 10;
pub const MAX_LINK_LABEL_CHARS: usize = 60;
pub const MAX_LINK_URL_LEN: usize = 2048;
pub const MAX_ACTIVITY_LIMIT: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedLink {
    pub label: String,
    pub url: String,
}

/// 玄関の設定。行が無ければ `Default`（ミニマム: 気配と Activity は OFF）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontSettings {
    pub bio: Option<String>,
    pub pinned_links: Vec<PinnedLink>,
    pub allow_follow: bool,
    pub show_public_rooms: bool,
    pub allow_direct_contact: bool,
    pub show_presence: bool,
    pub show_activity: bool,
}

impl Default for FrontSettings {
    fn default() -> Self {
        Self {
            bio: None,
            pinned_links: Vec::new(),
            allow_follow: true,
            show_public_rooms: true,
            allow_direct_contact: true,
            show_presence: false,
            show_activity: false,
        }
    }
}

/// `UpdateFrontDoor` の差分。`bio: Some(None)` は bio を消す。
#[derive(Debug, Clone, Default)]
pub struct FrontSettingsPatch {
    pub bio: Option<Option<String>>,
    pub pinned_links: Option<Vec<PinnedLink>>,
    pub allow_follow: Option<bool>,
    pub show_public_rooms: Option<bool>,
    pub allow_direct_contact: Option<bool>,
    pub show_presence: Option<bool>,
    pub show_activity: Option<bool>,
}

impl FrontSettingsPatch {
    /// 差分だけを検証・正規化する（各制約はフィールド単位なので、既定値に当てて検証すれば足りる）。
    /// 現在値との合成は DB のトランザクション内で行い、同時更新で片方の差分が消えないようにする。
    pub fn normalized(self) -> Result<Self, RoomFault> {
        let merged = self.clone().apply(FrontSettings::default())?;
        Ok(Self {
            bio: self.bio.map(|_| merged.bio),
            pinned_links: self.pinned_links.map(|_| merged.pinned_links),
            ..self
        })
    }

    pub fn apply(self, mut s: FrontSettings) -> Result<FrontSettings, RoomFault> {
        if let Some(bio) = self.bio {
            s.bio = bio.map(|b| b.trim().to_string()).filter(|b| !b.is_empty());
        }
        if let Some(links) = self.pinned_links {
            s.pinned_links = links
                .into_iter()
                .map(|l| PinnedLink {
                    label: l.label.trim().to_string(),
                    url: l.url.trim().to_string(),
                })
                .collect();
        }
        macro_rules! set {
            ($($f:ident),*) => { $( if let Some(v) = self.$f { s.$f = v; } )* };
        }
        set!(
            allow_follow,
            show_public_rooms,
            allow_direct_contact,
            show_presence,
            show_activity
        );
        validate(&s)?;
        Ok(s)
    }
}

fn https_url(raw: &str) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    }) && raw.len() <= MAX_LINK_URL_LEN
}

fn validate(s: &FrontSettings) -> Result<(), RoomFault> {
    let bio_ok = s
        .bio
        .as_ref()
        .is_none_or(|b| b.chars().count() <= MAX_BIO_CHARS);
    let links_ok = s.pinned_links.len() <= MAX_PINNED_LINKS
        && s.pinned_links.iter().all(|l| {
            (1..=MAX_LINK_LABEL_CHARS).contains(&l.label.chars().count())
                && !l.label.chars().any(char::is_control)
                && https_url(&l.url)
        });
    if bio_ok && links_ok {
        Ok(())
    } else {
        Err(RoomFault::BadRequest)
    }
}

/// Activity Stream の 1 件（アプリが投影する。正本はアプリ側）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    pub item_key: String,
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
    pub url: Option<String>,
    pub published_at: String,
    pub app_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPage {
    pub items: Vec<ActivityItem>,
    pub next_cursor: Option<String>,
}

const ACTIVITY_FIELDS: &str = "item_key AS itemKey, kind, title, summary, url,
 <string> published_at AS publishedAt, app_id AS appId";

/// `item_key` は小文字英数と `.` `_` `-`、128 文字まで。小文字化はしない（正本側の key をそのまま写す）。
pub fn valid_item_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && bytes.all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
        && key.len() <= 128
}

pub fn valid_activity_kind(kind: &str) -> bool {
    let mut bytes = kind.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && kind.len() <= 32
}

/// 次ページの cursor は「直前の最後の (published_at, item_key)」。`|` は item_key に現れない。
fn encode_cursor(item: &ActivityItem) -> String {
    format!("{}|{}", item.published_at, item.item_key)
}

fn decode_cursor(cursor: &str) -> Result<(String, String), RoomFault> {
    let (at, key) = cursor.split_once('|').ok_or(RoomFault::BadRequest)?;
    if !valid_item_key(key) || chrono_like(at).is_none() {
        return Err(RoomFault::BadRequest);
    }
    Ok((at.to_string(), key.to_string()))
}

// RFC 3339 の形だけ見る（比較は DB の datetime で行う）。
fn chrono_like(at: &str) -> Option<()> {
    (at.len() >= 20
        && at.len() <= 40
        && at.as_bytes().get(4) == Some(&b'-')
        && at.contains('T')
        && at
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b':' | b'T' | b'Z' | b'.' | b'+')))
    .then_some(())
}

impl Storage {
    /// RFC 3339 を DB の datetime に通して正規化する。`None` は今。解釈できなければ `Ok(None)`。
    pub async fn normalize_datetime(&self, raw: Option<&str>) -> anyhow::Result<Option<String>> {
        let sql = match raw {
            None => "RETURN <string> time::now()",
            Some(_) => "RETURN <string> <datetime> $v",
        };
        let mut resp = self
            .db()
            .conn()
            .query(sql)
            .bind(("v", raw.unwrap_or_default().to_string()))
            .await?;
        Ok(resp.take::<Option<String>>(0).ok().flatten())
    }

    pub async fn front_settings(&self, usr_id: &str) -> anyhow::Result<FrontSettings> {
        let rows: Vec<FrontSettings> = self
            .room_query(
                "SELECT bio, pinned_links ?? [] AS pinned_links, allow_follow, show_public_rooms,
                    allow_direct_contact, show_presence, show_activity
                 FROM type::record('hub_profile', $usr)",
                json!({"usr":usr_id}),
            )
            .await?;
        Ok(rows.into_iter().next().unwrap_or_default())
    }

    /// 本人、または団体の owner/admin が玄関の設定を変える。判定と書き込みは同じトランザクション。
    pub async fn update_front_settings(
        &self,
        actor: &str,
        target: &UserEntry,
        patch: FrontSettingsPatch,
    ) -> anyhow::Result<FrontSettings> {
        let patch = patch.normalized()?;
        self.room_transaction(
            "BEGIN TRANSACTION;
            UPDATE type::record('user', $target) SET membership_revision = (membership_revision ?? 0) + 1;
            LET $role = (SELECT VALUE role FROM org_membership WHERE org_user = $target AND member_user = $actor)[0] ?? '';
            IF NOT ($actor = $target OR ($org AND $role IN ['owner', 'admin'])) { THROW 'rooms:forbidden' };
            UPSERT type::record('hub_profile', $target) SET
                usr_id = $target,
                bio = IF $set_bio { IF $p.bio = NULL { NONE } ELSE { $p.bio } } ELSE { bio },
                pinned_links = IF $p.pinned_links = NULL { pinned_links ?? [] } ELSE { $p.pinned_links },
                allow_follow = IF $p.allow_follow = NULL { allow_follow ?? true } ELSE { $p.allow_follow },
                show_public_rooms = IF $p.show_public_rooms = NULL { show_public_rooms ?? true } ELSE { $p.show_public_rooms },
                allow_direct_contact = IF $p.allow_direct_contact = NULL { allow_direct_contact ?? true } ELSE { $p.allow_direct_contact },
                show_presence = IF $p.show_presence = NULL { show_presence ?? false } ELSE { $p.show_presence },
                show_activity = IF $p.show_activity = NULL { show_activity ?? false } ELSE { $p.show_activity },
                updated_by = $actor, updated_at = time::now();
            COMMIT TRANSACTION;",
            json!({
                "actor": actor, "target": target.usr_id, "org": target.is_organization(),
                "set_bio": patch.bio.is_some(),
                "p": {
                    "bio": patch.bio.clone().flatten(),
                    "pinned_links": patch.pinned_links,
                    "allow_follow": patch.allow_follow,
                    "show_public_rooms": patch.show_public_rooms,
                    "allow_direct_contact": patch.allow_direct_contact,
                    "show_presence": patch.show_presence,
                    "show_activity": patch.show_activity,
                },
            }),
        )
        .await?;
        self.front_settings(&target.usr_id).await
    }

    pub async fn follower_count(&self, target: &str) -> anyhow::Result<u64> {
        let n: Vec<u64> = self
            .room_query(
                "SELECT VALUE count() FROM hub_follow WHERE target_user = $t GROUP ALL",
                json!({"t":target}),
            )
            .await?;
        Ok(n.into_iter().next().unwrap_or(0))
    }

    pub async fn is_following(&self, follower: &str, target: &str) -> anyhow::Result<bool> {
        let n: Vec<String> = self
            .room_query(
                "SELECT VALUE target_user FROM hub_follow WHERE follower_user = $f AND target_user = $t",
                json!({"f":follower,"t":target}),
            )
            .await?;
        Ok(!n.is_empty())
    }

    /// 新規 Follow は相手の allow_follow（既定 true）が要り、双方向ブロック中は不可。既にあれば何もしない。
    pub async fn follow(&self, follower: &str, target: &str) -> anyhow::Result<()> {
        if follower == target {
            return Err(RoomFault::BadRequest.into());
        }
        self.room_transaction(
            "BEGIN TRANSACTION;
            UPDATE type::record('user', $t) SET membership_revision = (membership_revision ?? 0) + 1;
            IF array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$f, $t]))) > 0
               OR array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$t, $f]))) > 0 {
                THROW 'rooms:forbidden';
            };
            IF array::len((SELECT VALUE target_user FROM hub_follow WHERE follower_user = $f AND target_user = $t)) = 0 {
                LET $allow = (SELECT VALUE allow_follow FROM type::record('hub_profile', $t))[0] ?? true;
                IF $allow != true { THROW 'rooms:forbidden' };
                CREATE hub_follow CONTENT { follower_user: $f, target_user: $t };
            };
            COMMIT TRANSACTION;",
            json!({"f":follower,"t":target}),
        )
        .await
    }

    pub async fn unfollow(&self, follower: &str, target: &str) -> anyhow::Result<()> {
        self.room_query::<Vec<Value>>(
            "DELETE hub_follow WHERE follower_user = $f AND target_user = $t",
            json!({"f":follower,"t":target}),
        )
        .await?;
        Ok(())
    }

    /// (相手の usr_id, Follow した時刻) を新しい順に。
    pub async fn following_of(&self, follower: &str) -> anyhow::Result<Vec<(String, String)>> {
        #[derive(Deserialize)]
        struct Row {
            target_user: String,
            created_at: String,
        }
        let rows: Vec<Row> = self
            .room_query(
                "SELECT target_user, <string> created_at AS created_at FROM hub_follow
                 WHERE follower_user = $f ORDER BY created_at DESC",
                json!({"f":follower}),
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| (r.target_user, r.created_at))
            .collect())
    }

    /// 1 対 1 窓口を取得または作成する（冪等）。相手の allow_direct_contact（既定 true）が要る。
    /// 個人宛ては 2 人の membership、団体宛ては開いた人 + `org_user`（団体の active メンバー）。
    pub async fn open_direct_contact(
        &self,
        actor: &str,
        actor_label: &str,
        target: &UserEntry,
    ) -> anyhow::Result<Room> {
        let target_handle = target.handle.as_deref().ok_or(RoomFault::NotFound)?;
        if actor == target.usr_id || !target.is_publisher_kind() {
            return Err(RoomFault::BadRequest.into());
        }
        let key = format!("{}|{actor}", target.usr_id);
        let id = new_usr_id().replacen("usr_", "rm_", 1);
        let name = format!("{actor_label} × @{target_handle}");
        self.room_transaction(
            "BEGIN TRANSACTION;
            UPDATE type::record('user', $target) SET membership_revision = (membership_revision ?? 0) + 1;
            IF array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$actor, $target]))) > 0
               OR array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$target, $actor]))) > 0 {
                THROW 'rooms:forbidden';
            };
            LET $allow = (SELECT VALUE allow_direct_contact FROM type::record('hub_profile', $target))[0] ?? true;
            IF $allow != true { THROW 'rooms:forbidden' };
            LET $existing = (SELECT VALUE room_id FROM room WHERE direct_key = $key)[0];
            IF $existing = NONE {
                CREATE type::record('room', $id) CONTENT {
                    room_id: $id, name: $name, org_user: IF $org { $target } ELSE { NONE }, created_by: $actor,
                    kind: 'direct', is_public: false, direct_user: $target, direct_key: $key
                };
                IF $org = false { CREATE room_member CONTENT { room_id: $id, member_user: $target, role: 'owner' } };
                CREATE room_member CONTENT { room_id: $id, member_user: $actor, role: 'member' };
            } ELSE {
                UPDATE type::record('room', $existing) SET membership_revision = (membership_revision ?? 0) + 1;
                -- 相手側に外された人は、扉が開いていても窓口を開き直せない
                IF array::len((SELECT VALUE member_user FROM room_ban WHERE room_id = $existing AND member_user = $actor)) > 0 { THROW 'rooms:forbidden' };
                IF array::len((SELECT VALUE role FROM room_member WHERE room_id = $existing AND member_user = $actor)) = 0 {
                    CREATE room_member CONTENT { room_id: $existing, member_user: $actor, role: 'member' };
                };
            };
            COMMIT TRANSACTION;",
            json!({"actor":actor,"target":target.usr_id,"org":target.is_organization(),"key":key,"id":id,"name":name}),
        )
        .await?;
        let rooms: Vec<Room> = self
            .room_query(
                &format!("SELECT {ROOM_FIELDS} FROM room WHERE direct_key = $key LIMIT 1"),
                json!({"key":key}),
            )
            .await?;
        rooms
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("direct room missing right after open"))
    }

    pub async fn get_activity(
        &self,
        owner: &str,
        key: &str,
    ) -> anyhow::Result<Option<ActivityItem>> {
        let rows: Vec<ActivityItem> = self
            .room_query(
                &format!(
                    "SELECT {ACTIVITY_FIELDS} FROM activity_item WHERE owner_usr_id = $o AND item_key = $k LIMIT 1"
                ),
                json!({"o":owner,"k":key}),
            )
            .await?;
        Ok(rows.into_iter().next())
    }

    /// 冪等 Upsert。新規なら true。別のアプリが投影した item は同じトランザクション内で `Conflict`。
    pub async fn put_activity(
        &self,
        owner: &str,
        item: &ActivityItem,
        actor: &str,
    ) -> anyhow::Result<bool> {
        super::retry_on_conflict("put_activity", || async {
            let existed = self.get_activity(owner, &item.item_key).await?.is_some();
            self.room_transaction(
                "BEGIN TRANSACTION;
                UPDATE type::record('user', $actor) SET membership_revision = (membership_revision ?? 0) + 1;
                IF array::len((SELECT VALUE usr_id FROM type::record('user', $actor) WHERE account_type = 'user')) = 0 {
                    THROW 'rooms:forbidden';
                };
                IF $o != $actor {
                    UPDATE type::record('user', $o) SET membership_revision = (membership_revision ?? 0) + 1;
                    IF array::len((SELECT VALUE usr_id FROM type::record('user', $o))) = 0 {
                        THROW 'rooms:forbidden';
                    };
                };
                LET $cur = (SELECT VALUE app_id FROM type::record('activity_item', [$o, $i.itemKey]))[0];
                IF $cur != NONE AND $cur != $i.appId { THROW 'rooms:conflict' };
                UPSERT type::record('activity_item', [$o, $i.itemKey]) SET
                    owner_usr_id = $o, item_key = $i.itemKey, kind = $i.kind, title = $i.title,
                    summary = IF $i.summary = NULL { NONE } ELSE { $i.summary },
                    url = IF $i.url = NULL { NONE } ELSE { $i.url },
                    published_at = <datetime> $i.publishedAt, app_id = $i.appId,
                    updated_by = $actor, updated_at = time::now();
                COMMIT TRANSACTION;",
                json!({"o":owner,"i":item,"actor":actor}),
            )
            .await?;
            Ok(!existed)
        })
        .await
    }

    /// 登録したアプリだけが消せる。無ければ `NotFound`、別のアプリのものは `Conflict`（同じトランザクション内で判定）。
    pub async fn delete_activity(&self, owner: &str, key: &str, app: &str) -> anyhow::Result<()> {
        self.room_transaction(
            "BEGIN TRANSACTION;
            LET $cur = (SELECT VALUE app_id FROM type::record('activity_item', [$o, $k]))[0];
            IF $cur = NONE { THROW 'rooms:not_found' };
            IF $cur != $app { THROW 'rooms:conflict' };
            DELETE type::record('activity_item', [$o, $k]);
            COMMIT TRANSACTION;",
            json!({"o":owner,"k":key,"app":app}),
        )
        .await
    }

    /// 新しい順（published_at DESC, item_key DESC）。cursor は直前ページの最後の 1 件。
    pub async fn list_activity(
        &self,
        owner: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> anyhow::Result<ActivityPage> {
        if !(1..=MAX_ACTIVITY_LIMIT).contains(&limit) {
            return Err(RoomFault::BadRequest.into());
        }
        let after = cursor.map(decode_cursor).transpose()?;
        let (at, key) = after.unzip();
        let mut items: Vec<ActivityItem> = self
            .room_query(
                &format!(
                    "SELECT {ACTIVITY_FIELDS}, published_at, item_key FROM activity_item WHERE owner_usr_id = $o
                     AND ($at = NULL OR published_at < <datetime> $at OR (published_at = <datetime> $at AND item_key < $key))
                     ORDER BY published_at DESC, item_key DESC LIMIT $cap"
                ),
                json!({"o":owner,"at":at,"key":key,"cap":limit + 1}),
            )
            .await?;
        let next_cursor = if items.len() > limit {
            items.truncate(limit);
            items.last().map(encode_cursor)
        } else {
            None
        };
        Ok(ActivityPage { items, next_cursor })
    }
}
