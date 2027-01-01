use std::collections::BTreeSet;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{Storage, new_usr_id, retry_on_conflict};
use crate::model::{UserEntry, canonical_handle};

pub const MAX_OWNED_ORGS: usize = 3;

#[derive(Debug, Clone, Copy)]
pub enum RoomFault {
    BadRequest,
    Forbidden,
    NotFound,
    Conflict,
}

impl std::fmt::Display for RoomFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::BadRequest => "invalid request",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not found",
            Self::Conflict => "conflict",
        })
    }
}
impl std::error::Error for RoomFault {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Room {
    pub room_id: String,
    pub name: String,
    pub org_user: Option<String>,
    pub created_by: String,
    pub created_at: String,
    /// `@handle#slug` の slug。名義（`org_user`、無ければ `created_by`）ごとに一意。
    #[serde(default)]
    pub slug: Option<String>,
    /// 二択: true なら未ログインを含む全員が読める。投稿は従来どおりメンバーだけ。
    #[serde(default)]
    pub is_public: bool,
    /// `standard` | `direct`（1 対 1 窓口。公開できない）。
    #[serde(default = "standard_kind")]
    pub kind: String,
}

fn standard_kind() -> String {
    "standard".into()
}

/// `CreateRoom` の任意項目。
#[derive(Debug, Clone, Default)]
pub struct RoomOptions {
    pub slug: Option<String>,
    pub is_public: bool,
}

/// `UpdateRoom` の差分。`slug: Some(None)` は slug を外す。
#[derive(Debug, Clone, Default)]
pub struct RoomPatch {
    pub name: Option<String>,
    pub slug: Option<Option<String>>,
    pub is_public: Option<bool>,
}

fn room_slug(input: &str) -> Result<String, RoomFault> {
    crate::model::canonical_room_slug(input).ok_or(RoomFault::BadRequest)
}

fn room_name(input: &str) -> Result<&str, RoomFault> {
    let name = input.trim();
    if (1..=100).contains(&name.chars().count()) {
        Ok(name)
    } else {
        Err(RoomFault::BadRequest)
    }
}

#[derive(Debug, Clone)]
pub enum MembershipScope {
    Org(String),
    Room(String),
}
impl MembershipScope {
    pub fn id(&self) -> &str {
        match self {
            Self::Org(id) | Self::Room(id) => id,
        }
    }
    fn tables(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Org(_) => ("org_membership", "org_invite", "org_user"),
            Self::Room(_) => ("room_member", "room_invite", "room_id"),
        }
    }
    fn context(&self) -> &'static str {
        match self {
            Self::Org(_) => ORG_CONTEXT,
            Self::Room(_) => ROOM_CONTEXT,
        }
    }
}

const ORG_CONTEXT: &str = "
UPDATE type::record('user', $scope) SET membership_revision = (membership_revision ?? 0) + 1
 WHERE account_type = 'organization';
IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = $scope AND account_type = 'organization')) = 0 {
 THROW 'rooms:not_found';
};
LET $actor_role = (SELECT VALUE role FROM org_membership WHERE org_user = $scope AND member_user = $actor)[0] ?? '';
LET $manager = $actor_role IN ['owner', 'admin'];
LET $active = $actor_role IN ['owner', 'admin', 'member'];
";

pub(super) const ROOM_CONTEXT: &str = "
LET $room = (SELECT * FROM ONLY type::record('room', $scope));
IF $room = NONE { THROW 'rooms:not_found' };
IF $room.org_user != NONE {
 UPDATE type::record('user', $room.org_user) SET membership_revision = (membership_revision ?? 0) + 1;
};
UPDATE type::record('room', $scope) SET membership_revision = (membership_revision ?? 0) + 1;
LET $actor_role = (SELECT VALUE role FROM room_member WHERE room_id = $scope AND member_user = $actor)[0] ?? '';
LET $org_role = (SELECT VALUE role FROM org_membership WHERE org_user = $room.org_user AND member_user = $actor)[0] ?? '';
LET $direct_owner = $actor_role = 'owner' AND ($room.org_user = NONE OR $org_role IN ['owner', 'admin', 'member']);
LET $manager = $direct_owner OR $org_role IN ['owner', 'admin'];
LET $active = $direct_owner OR $actor_role = 'member' OR $org_role IN ['owner', 'admin', 'member'];
LET $enroller = $direct_owner OR $org_role IN ['owner', 'admin', 'member'];
";

/// 未ログインの公開 Room 読取用。`ROOM_CONTEXT` と同じ変数を作るが、行の `membership_revision` は進めない
/// （匿名の読取が Room・団体の行に書き込み競合を起こさないように）。非公開化の失効は
/// `bump_memberships` 後の再認可で担保される。
pub(super) const ROOM_CONTEXT_READ: &str = "
LET $room = (SELECT * FROM ONLY type::record('room', $scope));
IF $room = NONE { THROW 'rooms:not_found' };
LET $actor_role = (SELECT VALUE role FROM room_member WHERE room_id = $scope AND member_user = $actor)[0] ?? '';
LET $org_role = (SELECT VALUE role FROM org_membership WHERE org_user = $room.org_user AND member_user = $actor)[0] ?? '';
LET $direct_owner = $actor_role = 'owner' AND ($room.org_user = NONE OR $org_role IN ['owner', 'admin', 'member']);
LET $manager = $direct_owner OR $org_role IN ['owner', 'admin'];
LET $active = $direct_owner OR $actor_role = 'member' OR $org_role IN ['owner', 'admin', 'member'];
LET $enroller = $direct_owner OR $org_role IN ['owner', 'admin', 'member'];
";

pub(super) const ROOM_FIELDS: &str =
    "room_id, name, org_user, created_by, <string> created_at AS created_at,
 slug, is_public ?? false AS is_public, kind ?? 'standard' AS kind";

impl Storage {
    pub(crate) async fn room_query<T: DeserializeOwned>(
        &self,
        sql: &str,
        binds: Value,
    ) -> anyhow::Result<T> {
        let rows: Vec<Value> = self
            .db()
            .conn()
            .query(sql)
            .bind(binds)
            .await?
            .check()?
            .take(0)?;
        Ok(serde_json::from_value(Value::Array(rows))?)
    }

    pub(super) async fn room_transaction(&self, sql: &str, binds: Value) -> anyhow::Result<()> {
        retry_on_conflict("room_transaction", || async {
            let mut response = self.db().conn().query(sql).bind(binds.clone()).await?;
            let errors = response.take_errors();
            if errors.is_empty() {
                return Ok(());
            }
            let messages: Vec<String> = errors.values().map(ToString::to_string).collect();
            for (tag, fault) in [
                ("rooms:bad_request", RoomFault::BadRequest),
                ("rooms:forbidden", RoomFault::Forbidden),
                ("rooms:not_found", RoomFault::NotFound),
                ("rooms:conflict", RoomFault::Conflict),
                ("already contains", RoomFault::Conflict),
            ] {
                if messages.iter().any(|m| m.contains(tag)) {
                    return Err(fault.into());
                }
            }
            anyhow::bail!("{}", messages.join("; "))
        })
        .await
    }

    pub async fn resolve_room_account(
        &self,
        reference: &str,
        actor: &str,
    ) -> anyhow::Result<Option<UserEntry>> {
        if reference == "me" {
            return self.get_user_by_id(actor).await;
        }
        if reference.starts_with("usr_") {
            return self.get_user_by_id(reference).await;
        }
        let Some(handle) = canonical_handle(reference.trim_start_matches('@')) else {
            return Ok(None);
        };
        self.get_user_by_handle(&handle).await
    }

    pub async fn create_organization(
        &self,
        actor: &str,
        handle: &str,
        display_name: Option<&str>,
    ) -> anyhow::Result<UserEntry> {
        let handle = canonical_handle(handle).ok_or(RoomFault::BadRequest)?;
        let id = new_usr_id();
        self.room_transaction("BEGIN TRANSACTION;
            UPDATE type::record('user', $actor) SET membership_revision = (membership_revision ?? 0) + 1;
            LET $person = (SELECT * FROM ONLY type::record('user', $actor));
            IF $person.account_type != 'user' OR $person.handle = NONE { THROW 'rooms:forbidden' };
            IF array::len((SELECT VALUE org_user FROM org_membership WHERE member_user = $actor AND role = 'owner')) >= $cap {
                THROW 'rooms:forbidden';
            };
            IF array::len((SELECT VALUE id FROM user WHERE handle = $handle)) > 0
                OR array::len((SELECT VALUE id FROM handle_reserve WHERE handle = $handle AND expires_at > time::now())) > 0 {
                THROW 'rooms:conflict';
            };
            CREATE type::record('user', $id) CONTENT {
                usr_id: $id, account_type: 'organization', handle: $handle,
                display_name: IF $name = NULL { NONE } ELSE { $name }, locale: 'ja'
            };
            CREATE org_membership CONTENT { org_user: $id, member_user: $actor, role: 'owner' };
            COMMIT TRANSACTION;", json!({"actor":actor,"handle":handle,"id":id,"name":display_name,"cap":MAX_OWNED_ORGS})).await?;
        self.get_user_by_id(&id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("created organization missing"))
    }

    pub async fn create_room(
        &self,
        actor: &str,
        name: &str,
        org: Option<&str>,
        options: RoomOptions,
    ) -> anyhow::Result<Room> {
        let name = room_name(name)?;
        let slug = options.slug.as_deref().map(room_slug).transpose()?;
        let slug_key = slug
            .as_ref()
            .map(|s| format!("{}#{s}", org.unwrap_or(actor)));
        let id = new_usr_id().replacen("usr_", "rm_", 1);
        self.room_transaction("BEGIN TRANSACTION;
            IF $org != NULL {
                UPDATE type::record('user', $org) SET membership_revision = (membership_revision ?? 0) + 1;
                LET $role = (SELECT VALUE role FROM org_membership WHERE org_user = $org AND member_user = $actor)[0] ?? '';
                IF $role NOT IN ['owner','admin','member'] { THROW 'rooms:forbidden' };
                -- 団体名義で表に出す（公開・@handle#slug）のは団体の owner/admin だけ
                IF ($public = true OR $slug != NULL) AND $role NOT IN ['owner','admin'] { THROW 'rooms:forbidden' };
            } ELSE {
                UPDATE type::record('user', $actor) SET membership_revision = (membership_revision ?? 0) + 1;
                LET $person = (SELECT * FROM ONLY type::record('user', $actor));
                IF $person = NONE OR $person.account_type != 'user' { THROW 'rooms:forbidden' };
            };
            CREATE type::record('room', $id) CONTENT {
                room_id: $id, name: $name, org_user: IF $org = NULL { NONE } ELSE { $org }, created_by: $actor,
                kind: 'standard', is_public: $public,
                slug: IF $slug = NULL { NONE } ELSE { $slug }, slug_key: IF $slug_key = NULL { NONE } ELSE { $slug_key }
            };
            CREATE room_member CONTENT { room_id: $id, member_user: $actor, role: 'owner' };
            COMMIT TRANSACTION;", json!({"actor":actor,"name":name,"org":org,"id":id,"public":options.is_public,"slug":slug,"slug_key":slug_key})).await?;
        self.get_room(&id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("created room missing"))
    }

    /// Room owner または Org owner/admin が name・slug・公開フラグを変える。`direct` は公開も slug も持てない。
    pub async fn update_room(
        &self,
        actor: &str,
        room: &str,
        patch: RoomPatch,
    ) -> anyhow::Result<Room> {
        let name = patch.name.as_deref().map(room_name).transpose()?;
        let slug = match &patch.slug {
            Some(Some(s)) => Some(room_slug(s)?),
            _ => None,
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {ROOM_CONTEXT}
            IF NOT ($manager) {{ THROW 'rooms:forbidden' }};
            IF ($room.kind ?? 'standard') = 'direct' AND ($public = true OR $slug != NULL) {{ THROW 'rooms:bad_request' }};
            IF $room.org_user != NONE AND ($public = true OR $slug != NULL) AND $org_role NOT IN ['owner', 'admin'] {{ THROW 'rooms:forbidden' }};
            LET $owner = $room.org_user ?? $room.created_by;
            UPDATE type::record('room', $scope) SET
                name = IF $name = NULL {{ name }} ELSE {{ $name }},
                is_public = IF $public = NULL {{ is_public ?? false }} ELSE {{ $public }},
                slug = IF $set_slug {{ IF $slug = NULL {{ NONE }} ELSE {{ $slug }} }} ELSE {{ slug }},
                slug_key = IF $set_slug {{ IF $slug = NULL {{ NONE }} ELSE {{ $owner + '#' + $slug }} }} ELSE {{ slug_key }};
            COMMIT TRANSACTION;"), json!({"scope":room,"actor":actor,"name":name,"public":patch.is_public,"set_slug":patch.slug.is_some(),"slug":slug})).await?;
        self.get_room(room)
            .await?
            .ok_or_else(|| RoomFault::NotFound.into())
    }

    /// 公開 standard Room に招待なしで参加する（冪等）。非公開・`direct` は存在を明かさず not found。
    pub async fn join_public_room(&self, actor: &str, room: &str) -> anyhow::Result<Room> {
        self.room_transaction(&format!("BEGIN TRANSACTION; {ROOM_CONTEXT}
            IF ($room.is_public ?? false) != true OR ($room.kind ?? 'standard') != 'standard' {{ THROW 'rooms:not_found' }};
            IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = $actor AND account_type = 'user')) = 0 {{ THROW 'rooms:forbidden' }};
            IF array::len((SELECT VALUE member_user FROM room_ban WHERE room_id = $scope AND member_user = $actor)) > 0 {{ THROW 'rooms:forbidden' }};
            IF NOT ($active) {{
                CREATE room_member CONTENT {{ room_id: $scope, member_user: $actor, role: 'member' }};
            }};
            DELETE room_invite WHERE room_id = $scope AND invitee_user = $actor;
            COMMIT TRANSACTION;"), json!({"scope":room,"actor":actor})).await?;
        self.get_room(room)
            .await?
            .ok_or_else(|| RoomFault::NotFound.into())
    }

    /// `@handle#slug` の Room（公開かどうかは呼び出し側で判定する）。
    pub async fn room_by_slug(&self, owner: &str, slug: &str) -> anyhow::Result<Option<Room>> {
        let Some(slug) = crate::model::canonical_room_slug(slug) else {
            return Ok(None);
        };
        let rooms: Vec<Room> = self
            .room_query(
                &format!("SELECT {ROOM_FIELDS} FROM room WHERE slug_key = $key LIMIT 1"),
                json!({"key": format!("{owner}#{slug}")}),
            )
            .await?;
        Ok(rooms.into_iter().next())
    }

    /// 名義（人 or 団体）の公開 standard Room。
    pub async fn public_rooms_of(&self, owner: &str) -> anyhow::Result<Vec<Room>> {
        self.room_query(
            &format!(
                "SELECT {ROOM_FIELDS} FROM room WHERE is_public = true AND kind = 'standard'
                 AND (org_user = $owner OR (org_user = NONE AND created_by = $owner))
                 ORDER BY created_at, room_id"
            ),
            json!({"owner":owner}),
        )
        .await
    }

    pub async fn get_room(&self, room: &str) -> anyhow::Result<Option<Room>> {
        let rooms: Vec<Room> = self
            .room_query(
                &format!("SELECT {ROOM_FIELDS} FROM type::record('room', $room)"),
                json!({"room":room}),
            )
            .await?;
        Ok(rooms.into_iter().next())
    }

    pub async fn accessible_rooms(&self, user: &str) -> anyhow::Result<Vec<Room>> {
        self.room_query(
            &format!(
                "SELECT {ROOM_FIELDS} FROM room WHERE
                (org_user = NONE AND room_id IN (SELECT VALUE room_id FROM room_member WHERE member_user = $user))
                OR (org_user != NONE AND room_id IN (SELECT VALUE room_id FROM room_member WHERE member_user = $user AND role = 'member'))
                OR org_user IN (SELECT VALUE org_user FROM org_membership WHERE member_user = $user AND role IN ['owner','admin','member'])
                ORDER BY created_at, room_id"
            ),
            json!({"user": user}),
        )
        .await
    }

    pub async fn room_groups(&self, user: &str) -> anyhow::Result<BTreeSet<String>> {
        Ok(self
            .accessible_rooms(user)
            .await?
            .into_iter()
            .map(|r| r.room_id)
            .collect())
    }

    pub async fn pending_invites(&self, org: bool, user: &str) -> anyhow::Result<Vec<Value>> {
        let (table, fields) = if org {
            ("org_invite", "org_user AS orgUser, role")
        } else {
            ("room_invite", "room_id AS roomId")
        };
        let mut rows: Vec<Value> = self
            .room_query(
                &format!(
                    "SELECT {fields}, invitee_user AS inviteeUser, inviter_user AS inviterUser,
            <string> created_at AS createdAt FROM {table} WHERE invitee_user = $user"
                ),
                json!({"user":user}),
            )
            .await?;
        self.attach_display_names(rows.iter_mut()).await?;
        Ok(rows)
    }

    /// `GetOrg` / `GetRoom` の members と invites（`with_invites = false` なら空）。表示名は両方まとめて 1 回で解決する。
    pub async fn scope_roster(
        &self,
        scope: &MembershipScope,
        with_invites: bool,
    ) -> anyhow::Result<(Vec<Value>, Vec<Value>)> {
        let mut members = self.scope_members(scope).await?;
        let mut invites = if with_invites {
            self.scope_invites(scope).await?
        } else {
            Vec::new()
        };
        self.attach_display_names(members.iter_mut().chain(invites.iter_mut()))
            .await?;
        Ok((members, invites))
    }

    async fn scope_members(&self, scope: &MembershipScope) -> anyhow::Result<Vec<Value>> {
        let (members, _, key) = scope.tables();
        self.room_query(&format!("SELECT member_user AS memberUser, role, <string> joined_at AS joinedAt FROM {members} WHERE {key} = $scope"), json!({"scope":scope.id()})).await
    }

    async fn scope_invites(&self, scope: &MembershipScope) -> anyhow::Result<Vec<Value>> {
        let (_, invites, key) = scope.tables();
        let role = if matches!(scope, MembershipScope::Org(_)) {
            "role,"
        } else {
            ""
        };
        self.room_query(
            &format!(
                "SELECT {role} invitee_user AS inviteeUser, inviter_user AS inviterUser,
            <string> created_at AS createdAt FROM {invites} WHERE {key} = $scope"
            ),
            json!({"scope":scope.id()}),
        )
        .await
    }

    pub async fn room_machines(&self, room: &str) -> anyhow::Result<Vec<String>> {
        self.room_query(
            "SELECT VALUE node_id FROM room_machine WHERE room_id = $room",
            json!({"room":room}),
        )
        .await
    }

    pub async fn invite_member(
        &self,
        scope: &MembershipScope,
        actor: &str,
        target: &str,
        role: &str,
    ) -> anyhow::Result<()> {
        if !matches!(role, "member" | "admin")
            || matches!(scope, MembershipScope::Room(_)) && role != "member"
        {
            return Err(RoomFault::BadRequest.into());
        }
        let (members, invites, key) = scope.tables();
        let (permission, extra_member, role_field) = match scope {
            MembershipScope::Org(_) => ("$manager", "", ", role: $role"),
            MembershipScope::Room(_) => (
                "$active AND ($room.kind ?? 'standard') != 'direct'",
                "OR array::len((SELECT VALUE role FROM org_membership WHERE org_user = $room.org_user AND member_user = $target AND role IN ['owner','admin','member'])) > 0",
                "",
            ),
        };
        // 管理者に除名された人を呼び戻せるのは管理者だけ（承認で ban が外れる）。
        let ban_guard = match scope {
            MembershipScope::Org(_) => "",
            MembershipScope::Room(_) => {
                "IF array::len((SELECT VALUE member_user FROM room_ban WHERE room_id = $scope AND member_user = $target)) > 0 AND NOT ($manager) { THROW 'rooms:forbidden' };"
            }
        };
        super::retry_on_conflict("invite_member", || async {
            self.room_transaction(&format!("BEGIN TRANSACTION; {}
            IF NOT ({permission}) {{ THROW 'rooms:forbidden' }};
            {ban_guard}
            UPDATE type::record('user', $target) SET membership_revision = (membership_revision ?? 0) + 1;
            IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = $target AND account_type = 'user')) = 0 {{ THROW 'rooms:bad_request' }};
            IF array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$actor, $target]))) > 0
               OR array::len((SELECT VALUE blocked_user FROM type::record('user_block', [$target, $actor]))) > 0 {{ THROW 'rooms:forbidden' }};
            IF array::len((SELECT VALUE role FROM {members} WHERE {key} = $scope AND member_user = $target)) > 0 {extra_member} {{ THROW 'rooms:conflict' }};
            CREATE {invites} CONTENT {{ {key}: $scope, invitee_user: $target, inviter_user: $actor {role_field} }};
            COMMIT TRANSACTION;", scope.context()), json!({"scope":scope.id(),"actor":actor,"target":target,"role":role})).await
        })
        .await
    }

    pub async fn accept_invite(&self, scope: &MembershipScope, actor: &str) -> anyhow::Result<()> {
        let (members, invites, key) = scope.tables();
        let role = if matches!(scope, MembershipScope::Org(_)) {
            "$invite.role"
        } else {
            "'member'"
        };
        let unban = match scope {
            MembershipScope::Org(_) => "",
            MembershipScope::Room(_) => {
                "DELETE room_ban WHERE room_id = $scope AND member_user = $actor;"
            }
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {}
            LET $invite = (SELECT * FROM {invites} WHERE {key} = $scope AND invitee_user = $actor)[0];
            IF $invite = NONE {{ THROW 'rooms:not_found' }};
            CREATE {members} CONTENT {{ {key}: $scope, member_user: $actor, role: {role} }};
            DELETE {invites} WHERE {key} = $scope AND invitee_user = $actor;
            {unban}
            COMMIT TRANSACTION;", scope.context()), json!({"scope":scope.id(),"actor":actor})).await
    }

    pub async fn cancel_invite(
        &self,
        scope: &MembershipScope,
        actor: &str,
        target: &str,
    ) -> anyhow::Result<()> {
        let (_, invites, key) = scope.tables();
        let manager = if matches!(scope, MembershipScope::Org(_)) {
            "$manager"
        } else {
            "$direct_owner"
        };
        self.room_transaction(
            &format!(
                "BEGIN TRANSACTION; {}
            IF $actor != $target AND NOT ({manager}) {{ THROW 'rooms:forbidden' }};
            DELETE {invites} WHERE {key} = $scope AND invitee_user = $target;
            COMMIT TRANSACTION;",
                scope.context()
            ),
            json!({"scope":scope.id(),"actor":actor,"target":target}),
        )
        .await
    }

    pub async fn remove_member(
        &self,
        scope: &MembershipScope,
        actor: &str,
        target: &str,
    ) -> anyhow::Result<()> {
        let (members, _, key) = scope.tables();
        let owner_guard = match scope {
            MembershipScope::Org(_) => "
                IF $actor != $target AND $target_role = 'owner' AND $actor_role != 'owner' { THROW 'rooms:forbidden' };
                IF $target_role = 'owner' AND $owners <= 1 { THROW 'rooms:conflict' };",
            MembershipScope::Room(_) => "
                IF $room.org_user = NONE AND $target_role = 'owner' AND $owners <= 1 {
                    IF $actor != $target OR array::len((SELECT VALUE member_user FROM room_member WHERE room_id = $scope)) > 1 { THROW 'rooms:conflict' };
                    DELETE room_invite WHERE room_id = $scope;
                    DELETE room_machine WHERE room_id = $scope;
                    DELETE room_ban WHERE room_id = $scope;
                    DELETE room_message WHERE room_id = $scope;
                    DELETE type::record('room', $scope);
                };",
        };
        let cascade = match scope {
            MembershipScope::Org(_) => "
                LET $org_rooms = (SELECT VALUE room_id FROM room WHERE org_user = $scope);
                DELETE room_member WHERE member_user = $target AND room_id IN $org_rooms;
                DELETE room_invite WHERE invitee_user = $target AND room_id IN $org_rooms;
                DELETE room_machine WHERE room_id IN $org_rooms AND (owner_user = $target OR (owner_user = NONE AND added_by = $target));",
            MembershipScope::Room(_) => "
                DELETE room_machine WHERE room_id = $scope AND (owner_user = $target OR (owner_user = NONE AND added_by = $target));",
        };
        // 管理者による除名は記録し、公開 Room への自由参加・1 対 1 窓口の再開で戻れないようにする（本人の退出は記録しない）。
        let ban = match scope {
            MembershipScope::Org(_) => "",
            MembershipScope::Room(_) => {
                "IF $actor != $target AND array::len((SELECT VALUE id FROM type::record('room', $scope))) > 0 {
                    IF array::len((SELECT VALUE member_user FROM room_ban WHERE room_id = $scope AND member_user = $target)) = 0 {
                        CREATE room_ban CONTENT { room_id: $scope, member_user: $target, banned_by: $actor };
                    };
                };"
            }
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {}
            IF $actor != $target AND NOT ($manager) {{ THROW 'rooms:forbidden' }};
            LET $target_role = (SELECT VALUE role FROM {members} WHERE {key} = $scope AND member_user = $target)[0];
            IF $target_role = NONE {{ THROW 'rooms:not_found' }};
            LET $owners = array::len((SELECT VALUE member_user FROM {members} WHERE {key} = $scope AND role = 'owner'));
            {owner_guard}
            DELETE {members} WHERE {key} = $scope AND member_user = $target;
            {cascade}
            {ban}
            COMMIT TRANSACTION;", scope.context()), json!({"scope":scope.id(),"actor":actor,"target":target})).await
    }

    pub async fn change_room_machine(
        &self,
        room: &str,
        caller: &crate::presence::Caller,
        node: &str,
        active_owner: Option<&str>,
        enroll: bool,
    ) -> anyhow::Result<()> {
        let operation = if enroll {
            "IF NOT ($enroller) OR NOT ($owns) OR ($room.kind ?? 'standard') = 'direct' { THROW 'rooms:forbidden' };
             CREATE room_machine CONTENT { room_id: $scope, node_id: $node, added_by: $actor, owner_user: $owner_user };"
        } else {
            "LET $recorded_owner = array::len((SELECT VALUE node_id FROM room_machine WHERE room_id = $scope AND node_id = $node AND (owner_user = $actor OR owner_user IN $orgs))) > 0;
             IF NOT ($manager) AND NOT ($owns) AND NOT ($recorded_owner) { THROW 'rooms:forbidden' };
             DELETE room_machine WHERE room_id = $scope AND node_id = $node;"
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {ROOM_CONTEXT}
            LET $persisted = (SELECT VALUE owner FROM hub_resource WHERE rid = 'vp-node:' + $node)[0];
            LET $owners = array::filter([$persisted, $active_owner], |$o| $o != NONE AND $o != NULL);
            UPDATE user SET membership_revision = (membership_revision ?? 0) + 1 WHERE usr_id IN $owners AND account_type = 'organization';
            LET $orgs = (SELECT VALUE org_user FROM org_membership WHERE member_user = $actor AND role IN ['owner','admin','member']);
            LET $matching_orgs = array::filter($owners, |$o| $o IN $orgs);
            LET $owns_personal = array::len(array::filter($owners, |$o| $o = $actor OR $o = $sub)) > 0;
            LET $owns = $owns_personal OR array::len($matching_orgs) > 0;
            LET $owner_user = IF array::len($matching_orgs) > 0 {{ $matching_orgs[0] }} ELSE {{ $actor }};
            {operation} COMMIT TRANSACTION;"), json!({"scope":room,"actor":caller.usr_id,"sub":caller.sub,"node":node,"active_owner":active_owner})).await
    }
}
