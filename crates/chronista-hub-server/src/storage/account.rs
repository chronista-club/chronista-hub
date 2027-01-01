//! Hub アカウント / ユーザーデータ削除（STORE-1 / Guideline 5.1.1(v)）。
//! 共通の Creo ID（Auth0）本体は削除せず、Hub 側の `user` 行と紐づく個人データを削除・匿名化する。
//! Organization は Creo Memories の Atlas 退会方針に合わせ、他メンバーがいれば最古の admin → member へ
//! owner を自動継承し、他にメンバーがいなければ Org と配下データをまとめて削除する。

use serde::Deserialize;

use super::{Storage, retry_on_conflict_with_limit};
use crate::model::UserEntry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteAccountOutcome {
    Deleted {
        usr_id: String,
        deleted_field_ids: Vec<String>,
        deleted_node_ids: Vec<String>,
        deleted_org_ids: Vec<String>,
    },
    AlreadyDeleted,
}

const DELETE_ACCOUNT_SQL: &str = "
BEGIN TRANSACTION;
UPDATE type::record('user', $usr) SET membership_revision = (membership_revision ?? 0) + 1;
LET $user = (SELECT usr_id, account_type, handle FROM ONLY type::record('user', $usr));
IF $user = NONE {
    THROW 'account:already_deleted';
};
IF $user.account_type != 'user' {
    THROW 'account:forbidden';
};
LET $my_orgs = (SELECT VALUE org_user FROM org_membership WHERE member_user = $usr);
FOR $moid IN $my_orgs {
    UPDATE type::record('user', $moid) SET membership_revision = (membership_revision ?? 0) + 1;
};
LET $all_org_rooms = IF array::len($my_orgs) > 0 {
    (SELECT VALUE room_id FROM room WHERE org_user IN $my_orgs)
} ELSE {
    []
};
LET $my_rooms = (SELECT VALUE room_id FROM room_member WHERE member_user = $usr);
LET $created_rooms = (SELECT VALUE room_id FROM room WHERE created_by = $usr);
LET $direct_by_target = (SELECT VALUE room_id FROM room WHERE kind = 'direct' AND direct_user = $usr);
LET $affected_rooms = array::distinct(array::concat($my_rooms, array::concat($created_rooms, $direct_by_target)));
LET $rev_rooms = array::distinct(array::concat($affected_rooms, $all_org_rooms));
FOR $rrid IN $rev_rooms {
    UPDATE type::record('room', $rrid) SET membership_revision = (membership_revision ?? 0) + 1;
};
LET $owned_orgs = (SELECT VALUE org_user FROM org_membership WHERE member_user = $usr AND role = 'owner');
FOR $orid IN $all_org_rooms {
    DELETE room_member WHERE room_id = $orid AND member_user = $usr;
    DELETE room_invite WHERE room_id = $orid AND invitee_user = $usr;
    DELETE room_machine WHERE room_id = $orid AND (owner_user = $usr OR (owner_user = NONE AND added_by = $usr));
};
DELETE org_membership WHERE member_user = $usr;
DELETE org_invite WHERE invitee_user = $usr;
DELETE org_invite WHERE inviter_user = $usr;
FOR $o IN $owned_orgs {
    LET $org_rem = (SELECT id, member_user, role, joined_at FROM org_membership WHERE org_user = $o ORDER BY joined_at ASC);
    IF array::len($org_rem) > 0
        AND array::len(array::filter($org_rem, |$m| $m.role = 'owner')) = 0 {
        LET $admins = array::filter($org_rem, |$m| $m.role = 'admin');
        LET $succ = IF array::len($admins) > 0 { $admins[0].id } ELSE { $org_rem[0].id };
        UPDATE $succ SET role = 'owner';
    };
};
LET $surviving_orgs = IF array::len($owned_orgs) > 0 {
    (SELECT VALUE org_user FROM org_membership WHERE org_user IN $owned_orgs)
} ELSE {
    []
};
LET $solo_orgs = array::filter($owned_orgs, |$o| $o NOT IN $surviving_orgs);
LET $owner_targets = array::concat([$usr], $solo_orgs);
LET $resource_owners = array::concat($aliases, $solo_orgs);
LET $target_handles = (SELECT VALUE handle FROM user WHERE usr_id IN $owner_targets AND handle != NONE AND handle != NULL);
LET $active_reserves = (SELECT VALUE handle FROM handle_reserve WHERE usr_id IN $owner_targets AND expires_at > time::now());
LET $my_handles = array::concat($target_handles, $active_reserves);
FOR $oid IN $solo_orgs {
    DELETE org_invite WHERE org_user = $oid;
    LET $solo_org_rooms = (SELECT VALUE room_id FROM room WHERE org_user = $oid);
    FOR $srid IN $solo_org_rooms {
        DELETE room_invite WHERE room_id = $srid;
        DELETE room_machine WHERE room_id = $srid;
        DELETE room_ban WHERE room_id = $srid;
        DELETE room_message WHERE room_id = $srid;
        DELETE room_member WHERE room_id = $srid;
        DELETE type::record('room', $srid);
    };
};
LET $deleted_owned = (DELETE hub_resource WHERE owner IN $resource_owners RETURN BEFORE);
LET $deleted_by_handle = IF array::len($my_handles) > 0 {
    (DELETE hub_resource WHERE (owner = NONE OR owner = NULL) AND handle IN $my_handles RETURN BEFORE)
} ELSE {
    []
};
LET $deleted_resources = array::concat($deleted_owned, $deleted_by_handle);
FOR $hr IN $deleted_resources {
    IF $hr.type = 'vp-node' {
        LET $pnid = $hr.payload.node_id;
        LET $nid = IF $pnid != NONE AND $pnid != NULL {
            $pnid
        } ELSE {
            string::replace($hr.rid, 'vp-node:', '')
        };
        DELETE room_machine WHERE node_id = $nid;
    };
};
DELETE room_invite WHERE invitee_user = $usr;
DELETE room_invite WHERE inviter_user = $usr;
DELETE room_ban WHERE member_user = $usr;
DELETE room_machine WHERE owner_user = $usr OR (owner_user = NONE AND added_by = $usr);
DELETE room_member WHERE member_user = $usr;
FOR $rid IN $affected_rooms {
    LET $r = (SELECT * FROM ONLY type::record('room', $rid));
    IF $r != NONE AND $r.org_user = NONE {
        LET $remaining = (SELECT id, member_user, role, joined_at FROM room_member WHERE room_id = $rid ORDER BY joined_at ASC);
        IF array::len($remaining) = 0 {
            DELETE room_invite WHERE room_id = $rid;
            DELETE room_machine WHERE room_id = $rid;
            DELETE room_ban WHERE room_id = $rid;
            DELETE room_message WHERE room_id = $rid;
            DELETE type::record('room', $rid);
        } ELSE IF ($r.kind ?? 'standard') = 'standard' {
            LET $owners = array::filter($remaining, |$m| $m.role = 'owner');
            IF array::len($owners) = 0 {
                LET $first_id = $remaining[0].id;
                UPDATE $first_id SET role = 'owner';
            };
            IF $r.created_by = $usr {
                LET $new_owner = IF array::len($owners) > 0 { $owners[0].member_user } ELSE { $remaining[0].member_user };
                IF $r.slug != NONE AND $r.slug != NULL {
                    LET $candidate_key = $new_owner + '#' + $r.slug;
                    IF array::len((SELECT VALUE room_id FROM room WHERE slug_key = $candidate_key AND room_id != $rid)) = 0 {
                        UPDATE type::record('room', $rid) SET created_by = $new_owner, slug_key = $candidate_key;
                    } ELSE {
                        UPDATE type::record('room', $rid) SET created_by = $new_owner, slug = NONE, slug_key = NONE;
                    };
                } ELSE {
                    UPDATE type::record('room', $rid) SET created_by = $new_owner;
                };
            };
        } ELSE {
            LET $owners = array::filter($remaining, |$m| $m.role = 'owner');
            IF array::len($owners) = 0 {
                LET $first_id = $remaining[0].id;
                UPDATE $first_id SET role = 'owner';
            };
            LET $fallback_owner = $remaining[0].member_user;
            UPDATE type::record('room', $rid) SET
                name = '退会済みユーザー',
                created_by = IF created_by = $usr { $fallback_owner } ELSE { created_by },
                direct_user = IF direct_user = $usr { NONE } ELSE { direct_user },
                direct_key = NONE;
        };
    } ELSE IF $r != NONE AND $r.org_user != NONE AND ($r.kind ?? 'standard') = 'direct' AND $r.created_by = $usr {
        UPDATE type::record('room', $rid) SET
            name = '退会済みユーザー',
            created_by = $r.org_user,
            direct_key = NONE;
    };
};
UPDATE room_message SET sender_id = 'deleted' WHERE sender_kind = 'human' AND sender_id = $usr;
LET $deleted_field_ids = (SELECT VALUE field_id FROM field WHERE owner_user IN $owner_targets);
FOR $tid IN $owner_targets {
    UPDATE room_message SET sender_owner = NONE WHERE sender_kind = 'machine' AND sender_owner = $tid;
    DELETE handle_reserve WHERE usr_id = $tid;
    DELETE type::record('hub_profile', $tid);
    DELETE hub_follow WHERE follower_user = $tid;
    DELETE hub_follow WHERE target_user = $tid;
    DELETE publication WHERE publisher_usr_id = $tid;
    DELETE activity_item WHERE owner_usr_id = $tid;
    DELETE field WHERE owner_user = $tid;
    DELETE type::record('user', $tid);
};
DELETE user_persona WHERE usr_id = $usr;
DELETE user_block WHERE blocker_user = $usr;
DELETE user_block WHERE blocked_user = $usr;
UPDATE abuse_report SET reporter_user = 'deleted' WHERE reporter_user = $usr;
UPDATE abuse_report SET target_user = 'deleted' WHERE target_user = $usr;
UPDATE field SET performer_users = array::filter(performer_users, |$u| $u != $usr) WHERE $usr IN performer_users;
RETURN {
    status: 'deleted',
    fieldIds: $deleted_field_ids,
    deletedResources: array::map($deleted_resources, |$hr| {
        rid: $hr.rid,
        type: $hr.type,
        nodeId: $hr.payload.node_id
    }),
    deletedOrgIds: $solo_orgs
};
COMMIT TRANSACTION;
";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDeleteResult {
    status: String,
    #[serde(default)]
    field_ids: Vec<String>,
    #[serde(default)]
    deleted_resources: Vec<RawResource>,
    #[serde(default)]
    deleted_org_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawResource {
    rid: String,
    r#type: String,
    #[serde(default)]
    node_id: Option<String>,
}

impl Storage {
    pub async fn delete_account(&self, me: &UserEntry) -> anyhow::Result<DeleteAccountOutcome> {
        anyhow::ensure!(
            me.account_type == "user",
            "only personal user accounts can be deleted"
        );
        let mut aliases = vec![me.usr_id.clone()];
        if let Some(sub) = &me.creo_sub {
            aliases.push(sub.clone());
        }
        let usr_id = me.usr_id.clone();

        let result = retry_on_conflict_with_limit("delete_account", 8, || async {
            let mut response = self
                .db()
                .conn()
                .query(DELETE_ACCOUNT_SQL)
                .bind(("usr", usr_id.clone()))
                .bind(("aliases", aliases.clone()))
                .await?;
            let errors = response.take_errors();
            if !errors.is_empty() {
                let message = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                anyhow::bail!("{message}");
            }
            for index in (0..response.num_statements()).rev() {
                let value: surrealdb::types::Value = response.take(index)?;
                if matches!(
                    value,
                    surrealdb::types::Value::None | surrealdb::types::Value::Null
                ) {
                    continue;
                }
                let parsed: RawDeleteResult = serde_json::from_value(value.into_json_value())?;
                return Ok(parsed);
            }
            anyhow::bail!("empty delete_account result")
        })
        .await;

        let raw = match result {
            Ok(raw) => raw,
            Err(e) if e.to_string().contains("account:already_deleted") => {
                return Ok(DeleteAccountOutcome::AlreadyDeleted);
            }
            Err(e) if e.to_string().contains("account:forbidden") => {
                anyhow::bail!("only personal user accounts can be deleted");
            }
            Err(e) => return Err(e),
        };

        anyhow::ensure!(
            raw.status == "deleted",
            "unexpected delete_account status: {}",
            raw.status
        );

        let deleted_node_ids = raw
            .deleted_resources
            .into_iter()
            .filter(|r| r.r#type == "vp-node")
            .filter_map(|r| {
                r.node_id
                    .or_else(|| r.rid.strip_prefix("vp-node:").map(str::to_string))
                    .filter(|s| !s.is_empty())
            })
            .collect();

        Ok(DeleteAccountOutcome::Deleted {
            usr_id: me.usr_id.clone(),
            deleted_field_ids: raw.field_ids,
            deleted_node_ids,
            deleted_org_ids: raw.deleted_org_ids,
        })
    }
}
