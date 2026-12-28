-- 020: Field (@handle~slug) 永続台帳と Ed25519 join_token 署名鍵（spec 07 / design 09）
--
-- Conception: mem_1CiPkjSqK3g1rKMcNpmMw1 / 裁定: mem_1CiSTxS2qWVVG9tfz8VdWR（案 B: 箱の作成は Hub 明示のみ）
-- Action: mem_1CiPkzLnMFjtEA9YExBquk (F1), mem_1CiPkzY3WARbhovkJQ3bUe (F2)
--
-- forward-only・冪等（DEFINE ... OVERWRITE）。
-- startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

-- ============================================================
-- 1. Field 永続台帳 (@handle~slug)
-- ============================================================
-- record id = type::record('field', field_id)
-- slug_key  = '<owner_user>~<slug>'（名義ごとの一意性、@handle 改名にも追従）
DEFINE TABLE OVERWRITE field TYPE NORMAL SCHEMAFULL
  COMMENT '@handle~slug ライブ会場の永続台帳。LIVE 稼働状態はメモリ上の FieldLiveHub が持つ';
DEFINE FIELD OVERWRITE field_id ON field TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE owner_user ON field TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE slug ON field TYPE string
  ASSERT string::matches($value, '^[a-z0-9][a-z0-9-]{0,62}$');
DEFINE FIELD OVERWRITE slug_key ON field TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE title ON field TYPE string
  ASSERT string::len($value) >= 1 AND string::len($value) <= 100;
DEFINE FIELD OVERWRITE description ON field TYPE option<string>
  ASSERT $value = NONE OR string::len($value) <= 500;
DEFINE FIELD OVERWRITE visibility ON field TYPE string DEFAULT 'private'
  ASSERT $value INSIDE ['private', 'shared', 'public'];
DEFINE FIELD OVERWRITE audience ON field TYPE option<object>
  COMMENT 'visibility = shared の相手 { users, machines, groups }';
DEFINE FIELD OVERWRITE audience.users ON field TYPE option<array<string>>;
DEFINE FIELD OVERWRITE audience.machines ON field TYPE option<array<string>>;
DEFINE FIELD OVERWRITE audience.groups ON field TYPE option<array<string>>;
DEFINE FIELD OVERWRITE room_id ON field TYPE option<string>
  COMMENT '関連付ける同一名義の standard Room (rm_...)';
DEFINE FIELD OVERWRITE performer_users ON field TYPE array<string> DEFAULT []
  ASSERT array::len($value) <= 32;
DEFINE FIELD OVERWRITE created_by ON field TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE created_at ON field TYPE datetime DEFAULT time::now();
DEFINE FIELD OVERWRITE updated_at ON field TYPE datetime DEFAULT time::now();

DEFINE INDEX OVERWRITE field_id_idx ON field FIELDS field_id UNIQUE;
DEFINE INDEX OVERWRITE field_slug_key ON field FIELDS slug_key UNIQUE;
DEFINE INDEX OVERWRITE field_owner ON field FIELDS owner_user;
DEFINE INDEX OVERWRITE field_room ON field FIELDS room_id;

-- ============================================================
-- 2. Ed25519 join_token 署名鍵（環境変数未指定時のプロセス再起動永続化）
-- ============================================================
-- record id = type::record('hub_signing_key', slot)
DEFINE TABLE OVERWRITE hub_signing_key TYPE NORMAL SCHEMAFULL
  COMMENT 'fields.Join が発行する短命 EdDSA join_token 用の Ed25519 署名鍵 seed';
DEFINE FIELD OVERWRITE slot ON hub_signing_key TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE kid ON hub_signing_key TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE seed_b64 ON hub_signing_key TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE created_at ON hub_signing_key TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE hub_signing_key_slot ON hub_signing_key FIELDS slot UNIQUE;
