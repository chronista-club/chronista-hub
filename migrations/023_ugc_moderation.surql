-- 023: UGC モデレーション基盤（利用規約同意・ユーザーブロック・通報）（v1.0 STORE-2 / Guideline 1.2）
--
-- forward-only・冪等（既存 user テーブルへの追加は SurrealDB 3.3.4 / 4.0.0 互換のため option<T>）。
-- startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

-- 1. 利用規約（Terms of Use / EULA）の同意記録
DEFINE FIELD OVERWRITE terms_accepted_at ON user TYPE option<datetime>;
DEFINE FIELD OVERWRITE terms_version ON user TYPE option<string>;

-- 2. ユーザー単位のブロック（双方向の効果。管理者用 room_ban とは独立）
-- record id = type::record('user_block', [blocker_user, blocked_user])
DEFINE TABLE OVERWRITE user_block TYPE NORMAL SCHEMAFULL
  COMMENT 'ユーザー単位のブロック（双方向の DM・招待・Follow・表示制御に反映）';
DEFINE FIELD OVERWRITE blocker_user ON user_block TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE blocked_user ON user_block TYPE string
  ASSERT $value != NONE AND $value != $this.blocker_user;
DEFINE FIELD OVERWRITE created_at ON user_block TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE user_block_pair ON user_block FIELDS blocker_user, blocked_user UNIQUE;
DEFINE INDEX OVERWRITE user_block_blocked ON user_block FIELDS blocked_user;

-- 3. 不適切投稿・ユーザーの通報
-- record id = type::record('abuse_report', report_id)
DEFINE TABLE OVERWRITE abuse_report TYPE NORMAL SCHEMAFULL
  COMMENT 'UGC 通報レコード（24 時間以内の確認・削除・対応用）';
DEFINE FIELD OVERWRITE report_id ON abuse_report TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE reporter_user ON abuse_report TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE target_kind ON abuse_report TYPE string
  ASSERT $value INSIDE ['message', 'user'];
DEFINE FIELD OVERWRITE target_user ON abuse_report TYPE option<string>;
DEFINE FIELD OVERWRITE room_id ON abuse_report TYPE option<string>;
DEFINE FIELD OVERWRITE msg_id ON abuse_report TYPE option<string>;
DEFINE FIELD OVERWRITE reason ON abuse_report TYPE string
  ASSERT $value INSIDE ['spam', 'harassment', 'hate_speech', 'inappropriate', 'illegal', 'other'];
DEFINE FIELD OVERWRITE detail ON abuse_report TYPE option<string>
  ASSERT $value = NONE OR string::len($value) <= 1000;
DEFINE FIELD OVERWRITE message_snapshot ON abuse_report TYPE option<string>
  ASSERT $value = NONE OR string::len($value) <= 4000;
DEFINE FIELD OVERWRITE status ON abuse_report TYPE string DEFAULT 'open'
  ASSERT $value INSIDE ['open', 'reviewing', 'resolved', 'dismissed'];
DEFINE FIELD OVERWRITE resolution_note ON abuse_report TYPE option<string>
  ASSERT $value = NONE OR string::len($value) <= 1000;
DEFINE FIELD OVERWRITE resolved_at ON abuse_report TYPE option<datetime>;
DEFINE FIELD OVERWRITE created_at ON abuse_report TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE abuse_report_id ON abuse_report FIELDS report_id UNIQUE;
DEFINE INDEX OVERWRITE abuse_report_status ON abuse_report FIELDS status, created_at;
DEFINE INDEX OVERWRITE abuse_report_reporter ON abuse_report FIELDS reporter_user, created_at;
