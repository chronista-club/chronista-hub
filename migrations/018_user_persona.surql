-- 018: CreoPersona v1（@handle に紐づくキャラクターのレシピ）
--
-- 共通契約 v1: creo mem_1CiExojnWA9R9RJ65vCAfL / Action mem_1ChqJ1Jg7SrShK94jh4Tf3。spec 06 / design 08。
-- - 1 人 1 つ。record id = type::record('user_persona', usr_id)。持ち主の本人だけが書ける（Rust 側で判定）
-- - persona_json は Rust の persona::validate_persona が正規化した JSON 文字列。DB の数値変換を通さず、
--   保存した形のまま返す（seed の u32・小数の表記が揺れない）。読み出し時も Rust が再検証する
-- - user 行には足さない: user は handle の claim / 改名 / 取り置きの UPSERT が集まる行で、
--   16 KiB の塊を相乗りさせない。削除は行ごと消すだけで済む
--
-- forward-only・冪等（DEFINE ... OVERWRITE）。startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

DEFINE TABLE OVERWRITE user_persona TYPE NORMAL SCHEMAFULL
  COMMENT '@handle の CreoPersona v1。中身は正規化済み JSON 文字列 (16 KiB まで)';
DEFINE FIELD OVERWRITE usr_id ON user_persona TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE persona_json ON user_persona TYPE string
  ASSERT string::len($value) >= 2 AND string::len($value) <= 16384;
DEFINE FIELD OVERWRITE updated_at ON user_persona TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE user_persona_usr ON user_persona FIELDS usr_id UNIQUE;
