-- 014: hub_resource.audience — visibility = shared の相手 (docs/spec/01-presence-and-audience.md)
--
-- nodes.Register が visibility = shared のときだけ書く。 users / groups は usr_id、 worlds は node_id。
-- 既存行は NONE のまま有効 (backfill 不要)。 未認証 REST は VP_NODE_REST_GUARD で
-- 引き続き public の vp-node だけを見る。
--
-- startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

DEFINE FIELD OVERWRITE audience ON hub_resource TYPE option<object>
  COMMENT 'visibility = shared の相手 { users, worlds, groups }。 NONE = 相手なし';
DEFINE FIELD OVERWRITE audience.users ON hub_resource TYPE option<array<string>>
  COMMENT '人の usr_id';
DEFINE FIELD OVERWRITE audience.worlds ON hub_resource TYPE option<array<string>>
  COMMENT 'vp-node の node_id。 接続でオーナー検証された viewer だけが該当';
DEFINE FIELD OVERWRITE audience.groups ON hub_resource TYPE option<array<string>>
  COMMENT '団体 (account_type = organization) の usr_id';
