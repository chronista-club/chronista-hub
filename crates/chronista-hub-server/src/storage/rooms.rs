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
LET $manager = $actor_role = 'owner' OR $org_role IN ['owner', 'admin'];
LET $active = $actor_role IN ['owner', 'member'] OR $org_role IN ['owner', 'admin', 'member'];
LET $enroller = $actor_role = 'owner' OR $org_role IN ['owner', 'admin', 'member'];
";

const ROOM_FIELDS: &str = "room_id, name, org_user, created_by, <string> created_at AS created_at";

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

    async fn room_transaction(&self, sql: &str, binds: Value) -> anyhow::Result<()> {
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
    ) -> anyhow::Result<Room> {
        let name = name.trim();
        if !(1..=100).contains(&name.chars().count()) {
            return Err(RoomFault::BadRequest.into());
        }
        let id = new_usr_id().replacen("usr_", "rm_", 1);
        self.room_transaction("BEGIN TRANSACTION;
            IF $org != NULL {
                UPDATE type::record('user', $org) SET membership_revision = (membership_revision ?? 0) + 1;
                LET $role = (SELECT VALUE role FROM org_membership WHERE org_user = $org AND member_user = $actor)[0] ?? '';
                IF $role NOT IN ['owner','admin','member'] { THROW 'rooms:forbidden' };
            };
            CREATE type::record('room', $id) CONTENT {
                room_id: $id, name: $name, org_user: IF $org = NULL { NONE } ELSE { $org }, created_by: $actor
            };
            CREATE room_member CONTENT { room_id: $id, member_user: $actor, role: 'owner' };
            COMMIT TRANSACTION;", json!({"actor":actor,"name":name,"org":org,"id":id})).await?;
        self.get_room(&id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("created room missing"))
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

    pub async fn accessible_rooms(
        &self,
        user: &str,
        worlds: &BTreeSet<String>,
    ) -> anyhow::Result<Vec<Room>> {
        self.room_query(&format!("SELECT {ROOM_FIELDS} FROM room WHERE
            room_id IN (SELECT VALUE room_id FROM room_member WHERE member_user = $user)
            OR org_user IN (SELECT VALUE org_user FROM org_membership WHERE member_user = $user AND role IN ['owner','admin','member'])
            OR room_id IN (SELECT VALUE room_id FROM room_world WHERE node_id IN $worlds)
            ORDER BY created_at, room_id"), json!({"user":user,"worlds":worlds})).await
    }

    pub async fn room_groups(
        &self,
        user: &str,
        worlds: &BTreeSet<String>,
    ) -> anyhow::Result<BTreeSet<String>> {
        Ok(self
            .accessible_rooms(user, worlds)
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
        self.room_query(
            &format!(
                "SELECT {fields}, invitee_user AS inviteeUser, inviter_user AS inviterUser,
            <string> created_at AS createdAt FROM {table} WHERE invitee_user = $user"
            ),
            json!({"user":user}),
        )
        .await
    }

    pub async fn scope_members(&self, scope: &MembershipScope) -> anyhow::Result<Vec<Value>> {
        let (members, _, key) = scope.tables();
        self.room_query(&format!("SELECT member_user AS memberUser, role, <string> joined_at AS joinedAt FROM {members} WHERE {key} = $scope"), json!({"scope":scope.id()})).await
    }

    pub async fn scope_invites(&self, scope: &MembershipScope) -> anyhow::Result<Vec<Value>> {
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

    pub async fn room_worlds(&self, room: &str) -> anyhow::Result<Vec<String>> {
        self.room_query(
            "SELECT VALUE node_id FROM room_world WHERE room_id = $room",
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
                "$active",
                "OR array::len((SELECT VALUE role FROM org_membership WHERE org_user = $room.org_user AND member_user = $target AND role IN ['owner','admin','member'])) > 0",
                "",
            ),
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {}
            IF NOT ({permission}) {{ THROW 'rooms:forbidden' }};
            IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = $target AND account_type = 'user')) = 0 {{ THROW 'rooms:bad_request' }};
            IF array::len((SELECT VALUE role FROM {members} WHERE {key} = $scope AND member_user = $target)) > 0 {extra_member} {{ THROW 'rooms:conflict' }};
            CREATE {invites} CONTENT {{ {key}: $scope, invitee_user: $target, inviter_user: $actor {role_field} }};
            COMMIT TRANSACTION;", scope.context()), json!({"scope":scope.id(),"actor":actor,"target":target,"role":role})).await
    }

    pub async fn accept_invite(&self, scope: &MembershipScope, actor: &str) -> anyhow::Result<()> {
        let (members, invites, key) = scope.tables();
        let role = if matches!(scope, MembershipScope::Org(_)) {
            "$invite.role"
        } else {
            "'member'"
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {}
            LET $invite = (SELECT * FROM {invites} WHERE {key} = $scope AND invitee_user = $actor)[0];
            IF $invite = NONE {{ THROW 'rooms:not_found' }};
            CREATE {members} CONTENT {{ {key}: $scope, member_user: $actor, role: {role} }};
            DELETE {invites} WHERE {key} = $scope AND invitee_user = $actor;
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
            "$actor_role = 'owner'"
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
                IF $target_role = 'owner' AND $owners <= 1 {
                    IF array::len((SELECT VALUE member_user FROM room_member WHERE room_id = $scope)) > 1 { THROW 'rooms:conflict' };
                    DELETE room_invite WHERE room_id = $scope;
                    DELETE room_world WHERE room_id = $scope;
                    DELETE room_message WHERE room_id = $scope;
                    DELETE type::record('room', $scope);
                };",
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {}
            IF $actor != $target AND NOT ($manager) {{ THROW 'rooms:forbidden' }};
            LET $target_role = (SELECT VALUE role FROM {members} WHERE {key} = $scope AND member_user = $target)[0];
            IF $target_role = NONE {{ THROW 'rooms:not_found' }};
            LET $owners = array::len((SELECT VALUE member_user FROM {members} WHERE {key} = $scope AND role = 'owner'));
            {owner_guard}
            DELETE {members} WHERE {key} = $scope AND member_user = $target;
            COMMIT TRANSACTION;", scope.context()), json!({"scope":scope.id(),"actor":actor,"target":target})).await
    }

    pub async fn change_room_world(
        &self,
        room: &str,
        caller: &crate::presence::Caller,
        node: &str,
        active_owner: Option<&str>,
        enroll: bool,
    ) -> anyhow::Result<()> {
        let operation = if enroll {
            "IF NOT ($enroller) OR NOT ($owns) { THROW 'rooms:forbidden' };
             CREATE room_world CONTENT { room_id: $scope, node_id: $node, added_by: $actor };"
        } else {
            "IF NOT ($manager) AND NOT ($owns) { THROW 'rooms:forbidden' };
             DELETE room_world WHERE room_id = $scope AND node_id = $node;"
        };
        self.room_transaction(&format!("BEGIN TRANSACTION; {ROOM_CONTEXT}
            LET $persisted = (SELECT VALUE owner FROM hub_resource WHERE rid = 'vp-node:' + $node)[0];
            LET $owners = array::filter([$persisted, $active_owner], |$o| $o != NONE AND $o != NULL);
            UPDATE user SET membership_revision = (membership_revision ?? 0) + 1 WHERE usr_id IN $owners AND account_type = 'organization';
            LET $orgs = (SELECT VALUE org_user FROM org_membership WHERE member_user = $actor AND role IN ['owner','admin','member']);
            LET $owns = array::len(array::filter($owners, |$o| $o = $actor OR $o = $sub OR $o IN $orgs)) > 0;
            {operation} COMMIT TRANSACTION;"), json!({"scope":room,"actor":caller.usr_id,"sub":caller.sub,"node":node,"active_owner":active_owner})).await
    }
}
