-- 021: hub_event.publisher_checked — 名義を検証して受理した event の印
--
-- 監査 F-01 (mem_1CiU6wpZh44aDWwa29vh1c) / Action mem_1CiUUGikvo1rt3yH3Ju1v6。
-- 旧版の POST /v1/events は誰の handle でも受理したため、その未処理分は適用してはいけない。
-- 印の無い行は consumer が適用を拒否し、通常の retry 上限を経て dead-letter になる。
--
-- forward-only・冪等。既存行の backfill はしない (NONE = 未検証)。
-- startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

DEFINE FIELD OVERWRITE publisher_checked ON hub_event TYPE option<bool>
  COMMENT 'resource.handle の名義権限を検証して受理したか。 NONE = 021 より前の受理';
