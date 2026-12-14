-- 017: 公開玄関 (2 枚看板 @anycreative / @chronista-club)・公開 Room・1 対 1 窓口・Follow・導出 Activity Stream
--
-- 裁定 2026-12-14 (mem_1Ci14EPqvUrKMEhcipJrEh、Action mem_1Ci1F6wRHYj5EbJ6iQ2Xev):
-- - 正面玄関は hub.chronista.club/@{handle}。@chronista-club を予約名から公式の団体へ解放する
-- - 持ち主がセクションをトグルで出し入れする。既定はミニマム (名義の看板 + 繋がるルート)
-- - 公開 Room は「表に出す / 出さない」の二択 (すりガラス無し)
-- - 文章の SSOT は Creo Memories。Hub はアプリが投影した Activity を時系列で見せるだけ
--
-- forward-only・冪等。再実行しても二重に作らない (各 seed は存在確認の IF で囲む)。
-- startup-migrator が `USE NS chronista DB hub;` で wrap するため USE 文は書かない。

-- ============================================================
-- 1. @chronista-club を公式の団体へ (固定 usr_id、record id = type::record('user', usr_id))
-- ============================================================
-- 004 の予約名の行 (usr_id 無し、account_type = 'reserved') だけを置き換える。handle が本物の
-- 人・団体に使われている、または rename の取り置き中なら何もしない。DELETE を先に行うので
-- user_handle_idx (UNIQUE) とは衝突しない。
IF array::len((SELECT VALUE id FROM user WHERE handle = 'chronista-club' AND account_type != 'reserved')) = 0
   AND array::len((SELECT VALUE handle FROM handle_reserve WHERE handle = 'chronista-club' AND expires_at > time::now())) = 0
   AND array::len((SELECT VALUE id FROM type::record('user', 'usr_chronistaclub0001'))) = 0 {
    DELETE user WHERE handle = 'chronista-club' AND account_type = 'reserved';
    CREATE type::record('user', 'usr_chronistaclub0001') CONTENT {
        usr_id: 'usr_chronistaclub0001',
        handle: 'chronista-club',
        display_name: 'Chronista Club',
        account_type: 'organization',
        locale: 'ja'
    };
};

-- 持ち主 = mako (usr_K8r5vy1usBGWuXd4)。その人の行がある環境だけで結ぶ (013 と同じ書き方)
IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = 'usr_K8r5vy1usBGWuXd4' AND account_type = 'user')) > 0
   AND array::len((SELECT VALUE usr_id FROM user WHERE usr_id = 'usr_chronistaclub0001' AND account_type = 'organization')) > 0
   AND array::len((SELECT VALUE role FROM org_membership WHERE org_user = 'usr_chronistaclub0001' AND member_user = 'usr_K8r5vy1usBGWuXd4')) = 0 {
    CREATE org_membership CONTENT {
        org_user: 'usr_chronistaclub0001',
        member_user: 'usr_K8r5vy1usBGWuXd4',
        role: 'owner'
    };
};

-- ============================================================
-- 2. 玄関の設定 (個人・団体共通)。行が無ければ既定 = ミニマム (Rust 側も同じ既定で読む)
-- ============================================================
-- record id = type::record('hub_profile', usr_id)
DEFINE TABLE OVERWRITE hub_profile TYPE NORMAL SCHEMAFULL
  COMMENT '/@handle の正面玄関の設定。bio・ピン留め案内・セクションのトグル';
DEFINE FIELD OVERWRITE usr_id ON hub_profile TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE bio ON hub_profile TYPE option<string>
  ASSERT $value = NONE OR string::len($value) <= 500;
DEFINE FIELD OVERWRITE pinned_links ON hub_profile TYPE array<object> DEFAULT []
  ASSERT array::len($value) <= 10;
DEFINE FIELD OVERWRITE pinned_links.*.label ON hub_profile TYPE string;
DEFINE FIELD OVERWRITE pinned_links.*.url ON hub_profile TYPE string
  ASSERT string::starts_with($value, 'https://');
DEFINE FIELD OVERWRITE allow_follow ON hub_profile TYPE bool DEFAULT true;
DEFINE FIELD OVERWRITE show_public_rooms ON hub_profile TYPE bool DEFAULT true;
DEFINE FIELD OVERWRITE allow_direct_contact ON hub_profile TYPE bool DEFAULT true;
DEFINE FIELD OVERWRITE show_presence ON hub_profile TYPE bool DEFAULT false;
DEFINE FIELD OVERWRITE show_activity ON hub_profile TYPE bool DEFAULT false;
DEFINE FIELD OVERWRITE updated_by ON hub_profile TYPE option<string>;
DEFINE FIELD OVERWRITE updated_at ON hub_profile TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE hub_profile_usr ON hub_profile FIELDS usr_id UNIQUE;

-- 2 枚看板は全セクションを開けて始める
FOR $org IN ['usr_vspVZdfCBo2YG3DN', 'usr_chronistaclub0001'] {
    IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = $org AND account_type = 'organization')) > 0
       AND array::len((SELECT VALUE usr_id FROM hub_profile WHERE usr_id = $org)) = 0 {
        CREATE type::record('hub_profile', $org) CONTENT {
            usr_id: $org,
            allow_follow: true,
            show_public_rooms: true,
            allow_direct_contact: true,
            show_presence: true,
            show_activity: true
        };
    };
};

-- ============================================================
-- 3. 公開 Room (@handle#slug) と 1 対 1 窓口 Room
-- ============================================================
-- is_public: 二択。true = 未ログインを含む全員が読める、false = メンバーだけ
-- kind: 'standard' (既定) | 'direct' (持ち主への 1 対 1 窓口。公開できない)
-- slug_key: '<名義 usr_id>#<slug>'。名義 = org_user があればそれ、無ければ created_by。
--           slug が無い Room は NONE (unique index は NONE を数えない)
-- direct_key: '<相手 usr_id>|<開いた人 usr_id>'。同じ 2 者の窓口は 1 つだけ
-- 既存行がある SCHEMAFULL table に非 option の field を足すと SurrealDB 4 が拒否する (MIGRATE EXISTING ROWS は
-- 3.3.4 に無い)。両版で通るよう option 型 + DEFAULT にし、下の UPDATE で既存行を埋める。読む側も `?? 既定値`
DEFINE FIELD OVERWRITE kind ON room TYPE option<string> DEFAULT 'standard'
  ASSERT $value = NONE OR $value INSIDE ['standard', 'direct'];
DEFINE FIELD OVERWRITE is_public ON room TYPE option<bool> DEFAULT false
  ASSERT $value = NONE OR $value = false OR $this.kind != 'direct';
DEFINE FIELD OVERWRITE slug ON room TYPE option<string>
  ASSERT $value = NONE OR string::matches($value, '^[a-z0-9][a-z0-9-]{0,62}$');
DEFINE FIELD OVERWRITE slug_key ON room TYPE option<string>;
DEFINE FIELD OVERWRITE direct_user ON room TYPE option<string>
  COMMENT 'direct の相手 (人 or 団体) の usr_id';
DEFINE FIELD OVERWRITE direct_key ON room TYPE option<string>;
DEFINE INDEX OVERWRITE room_slug_key ON room FIELDS slug_key UNIQUE;
DEFINE INDEX OVERWRITE room_direct_key ON room FIELDS direct_key UNIQUE;
DEFINE INDEX OVERWRITE room_public ON room FIELDS is_public;

-- 既存の行は新しい field を持たない。既定値で埋める (後方互換)
UPDATE room SET kind = 'standard' WHERE kind = NONE;
UPDATE room SET is_public = false WHERE is_public = NONE;

-- 管理者による除名の記録。公開 Room への招待なし参加と 1 対 1 窓口の再開を拒む。
-- 本人の退出は記録しない。管理者の招待 → 本人の承認で外れる
DEFINE TABLE OVERWRITE room_ban TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE room_id ON room_ban TYPE string;
DEFINE FIELD OVERWRITE member_user ON room_ban TYPE string;
DEFINE FIELD OVERWRITE banned_by ON room_ban TYPE string;
DEFINE FIELD OVERWRITE created_at ON room_ban TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE room_ban_pair ON room_ban FIELDS room_id, member_user UNIQUE;

-- @anycreative#center (公開)。団体がある環境だけ。メンバーは団体の membership 経由
IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = 'usr_vspVZdfCBo2YG3DN' AND account_type = 'organization')) > 0
   AND array::len((SELECT VALUE room_id FROM room WHERE slug_key = 'usr_vspVZdfCBo2YG3DN#center')) = 0
   AND array::len((SELECT VALUE room_id FROM type::record('room', 'rm_anycreativecenter'))) = 0 {
    CREATE type::record('room', 'rm_anycreativecenter') CONTENT {
        room_id: 'rm_anycreativecenter',
        name: 'center',
        org_user: 'usr_vspVZdfCBo2YG3DN',
        created_by: 'usr_vspVZdfCBo2YG3DN',
        kind: 'standard',
        is_public: true,
        slug: 'center',
        slug_key: 'usr_vspVZdfCBo2YG3DN#center'
    };
};

-- ============================================================
-- 4. Follow
-- ============================================================
DEFINE TABLE OVERWRITE hub_follow TYPE NORMAL SCHEMAFULL
  COMMENT '人 → 名義 (人 or 団体) の Follow。自分自身は不可、新規は相手の allow_follow が要る';
DEFINE FIELD OVERWRITE follower_user ON hub_follow TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE target_user ON hub_follow TYPE string
  ASSERT $value != NONE AND $value != $this.follower_user;
DEFINE FIELD OVERWRITE created_at ON hub_follow TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE hub_follow_pair ON hub_follow FIELDS follower_user, target_user UNIQUE;
DEFINE INDEX OVERWRITE hub_follow_target ON hub_follow FIELDS target_user;

-- ============================================================
-- 5. 導出 Activity Stream (SSOT は Creo Memories。アプリが product token で投影する)
-- ============================================================
-- record id = type::record('activity_item', [owner_usr_id, item_key])
DEFINE TABLE OVERWRITE activity_item TYPE NORMAL SCHEMAFULL
  COMMENT '/@handle の Activity Stream。中身の正本はアプリ側、Hub は時系列の索引';
DEFINE FIELD OVERWRITE owner_usr_id ON activity_item TYPE string ASSERT $value != NONE;
DEFINE FIELD OVERWRITE item_key ON activity_item TYPE string
  ASSERT string::matches($value, '^[a-z0-9][a-z0-9._-]{0,127}$');
DEFINE FIELD OVERWRITE kind ON activity_item TYPE string
  ASSERT string::matches($value, '^[a-z0-9][a-z0-9-]{0,31}$');
DEFINE FIELD OVERWRITE title ON activity_item TYPE string
  ASSERT string::len($value) >= 1 AND string::len($value) <= 200;
DEFINE FIELD OVERWRITE summary ON activity_item TYPE option<string>
  ASSERT $value = NONE OR string::len($value) <= 1000;
DEFINE FIELD OVERWRITE url ON activity_item TYPE option<string>
  ASSERT $value = NONE OR string::starts_with($value, 'https://');
DEFINE FIELD OVERWRITE published_at ON activity_item TYPE datetime;
DEFINE FIELD OVERWRITE app_id ON activity_item TYPE string ASSERT $value != NONE
  COMMENT '投影したアプリ。同じアプリだけが書き換え・削除できる';
DEFINE FIELD OVERWRITE updated_by ON activity_item TYPE option<string>;
DEFINE FIELD OVERWRITE updated_at ON activity_item TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE activity_item_key ON activity_item FIELDS owner_usr_id, item_key UNIQUE;
DEFINE INDEX OVERWRITE activity_item_time ON activity_item FIELDS owner_usr_id, published_at;

-- @anycreative の既存の公開 URL (013 の weekly ship log) を Activity Stream の最初の 1 件にする
IF array::len((SELECT VALUE usr_id FROM user WHERE usr_id = 'usr_vspVZdfCBo2YG3DN' AND account_type = 'organization')) > 0
   AND array::len((SELECT VALUE item_key FROM activity_item WHERE owner_usr_id = 'usr_vspVZdfCBo2YG3DN' AND item_key = 'ship-log')) = 0 {
    CREATE type::record('activity_item', ['usr_vspVZdfCBo2YG3DN', 'ship-log']) CONTENT {
        owner_usr_id: 'usr_vspVZdfCBo2YG3DN',
        item_key: 'ship-log',
        kind: 'publication',
        title: 'Weekly Ship Log',
        summary: 'ANYCREATIVE の週ごとの出荷ログ (Creo Memories の公開 Atlas)',
        url: 'https://app.creo-memories.in/r/atl_1CfdiCfAX5XzXdYtVwsWUf',
        published_at: d'2026-10-14T00:00:00Z',
        app_id: 'creo-memories'
    };
};
