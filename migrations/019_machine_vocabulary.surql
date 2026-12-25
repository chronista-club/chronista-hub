-- 019: world → machine 語彙統一（Unison protocol 0.15.0、creo mem_1CiNvuzwJF54uGC9H3WfBA）
--
-- VP の `@handle → (#place) → Machine` 命名（mem_1CiNFUVpbbDWNQUouB1BRy）に合わせ、Hub が持つ
-- 「VP の接続先」の語彙を world から machine へ移す。旧語彙は読まない（互換は落とす）。
-- - hub_resource.audience.worlds → audience.machines（旧 key は NONE にする）
-- - room_world → room_machine（行を写す。room_world は監査・手動復旧の材料として残すが、もう読み書きしない）
-- - room_message.sender_kind 'vp-world' → 'machine'（ASSERT は ['human', 'machine'] に締める）
--
-- 触らないもの: VP_NODE_REST_GUARD の 'vp-world'（本番に残る旧 type = 'vp-world' 行を未認証 REST から
-- 隠すガード。storage.rs）。014 / 015 / 016 の定義も改変しない（forward-only）。
--
-- 旧バイナリへの rollback は想定しない（sender_kind の ASSERT が 'vp-world' を拒み、audience.worlds は空になる）。
--
-- forward-only・冪等。再適用は _migrations が止めるが、適用直後に本文を流し直しても結果は変わらない
-- （tests/db_connect.rs が 2 回再実行して確かめる）。運用が進んだ後に手で流し直すと、room_world に残る
-- 古い登録が room_machine に戻るので、手で再実行しない。
-- startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

-- hub_resource.audience.machines -------------------------------------------------
DEFINE FIELD OVERWRITE audience.machines ON hub_resource TYPE option<array<string>>
  COMMENT 'Machine (vp-node) の node_id。 接続でオーナー検証された viewer だけが該当';
UPDATE hub_resource
  SET audience.machines = array::union(audience.machines ?? [], audience.worlds),
      audience.worlds = NONE
  WHERE audience.worlds != NONE;

-- room_machine ---------------------------------------------------------------------
DEFINE TABLE OVERWRITE room_machine TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE room_id ON room_machine TYPE string;
DEFINE FIELD OVERWRITE node_id ON room_machine TYPE string;
DEFINE FIELD OVERWRITE added_by ON room_machine TYPE string;
DEFINE FIELD OVERWRITE added_at ON room_machine TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE room_machine_pair ON room_machine FIELDS room_id, node_id UNIQUE;
DEFINE INDEX OVERWRITE room_machine_node ON room_machine FIELDS node_id;
-- INSERT IGNORE は record id の重複しか飛ばさず UNIQUE index 違反は止まるため、組ごとに有無を見て写す。
FOR $row IN (SELECT room_id, node_id, added_by, added_at FROM room_world) {
  IF array::len((SELECT VALUE id FROM room_machine WHERE room_id = $row.room_id AND node_id = $row.node_id)) = 0 {
    CREATE room_machine CONTENT {
      room_id: $row.room_id,
      node_id: $row.node_id,
      added_by: $row.added_by,
      added_at: $row.added_at
    };
  };
};

-- room_message.sender_kind -------------------------------------------------------------
DEFINE FIELD OVERWRITE sender_kind ON room_message TYPE string ASSERT $value INSIDE ['human', 'vp-world', 'machine'];
UPDATE room_message SET sender_kind = 'machine' WHERE sender_kind = 'vp-world';
DEFINE FIELD OVERWRITE sender_kind ON room_message TYPE string ASSERT $value INSIDE ['human', 'machine'];
