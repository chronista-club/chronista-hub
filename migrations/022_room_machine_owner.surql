-- 022: room_machine.owner_user — Machine の Room 在籍を所有アカウントに結び付ける（v1.0 SEC-1 / SEC-3）
--
-- room_machine 行に登録時の Machine 所有者（個人または Org の usr_id）を保持する。
-- - メンバー除名・退出時にその個人が所有する room_machine を連動削除できる（Org 所有 Machine は残る）
-- - 登録解除された node_id を別人が再登録しても、owner_user 不一致により旧 Room 権限を引き継げない
--
-- forward-only・冪等（既存行は owner_user = NONE のものだけ backfill する）。
-- startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

DEFINE FIELD OVERWRITE owner_user ON room_machine TYPE option<string>;
DEFINE INDEX OVERWRITE room_machine_owner ON room_machine FIELDS owner_user;
DEFINE FIELD OVERWRITE sender_owner ON room_message TYPE option<string>;

FOR $row IN (SELECT id, node_id, added_by FROM room_machine WHERE owner_user = NONE) {
  LET $raw = (SELECT VALUE owner FROM hub_resource WHERE rid = 'vp-node:' + $row.node_id LIMIT 1)[0];
  LET $by_id = IF $raw != NONE AND $raw != NULL { (SELECT usr_id, account_type FROM user WHERE usr_id = $raw LIMIT 1)[0] } ELSE { NONE };
  LET $by_sub = IF $raw != NONE AND $raw != NULL AND $by_id = NONE { (SELECT usr_id, account_type FROM user WHERE creo_sub = $raw LIMIT 1)[0] } ELSE { NONE };
  LET $u = $by_id ?? $by_sub;
  LET $resolved = IF $u != NONE AND ($u.account_type = 'organization' OR $u.usr_id = $row.added_by) {
    $u.usr_id
  } ELSE {
    $row.added_by
  };
  UPDATE $row.id SET owner_user = $resolved;
};

-- Pre-022 除名済み Org Room 作成者の孤立した直接 owner 行を掃除する（外部ゲスト role = 'member' と独立 Room は触らない）。
FOR $r IN (SELECT room_id, org_user FROM room WHERE org_user != NONE) {
  LET $org_members = (SELECT VALUE member_user FROM org_membership WHERE org_user = $r.org_user);
  DELETE room_member WHERE room_id = $r.room_id AND role = 'owner' AND member_user NOT IN $org_members;
};
