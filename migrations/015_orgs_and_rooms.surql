-- 同じ対象の認可検査と変更を write conflict で直列化する。
DEFINE FIELD OVERWRITE membership_revision ON user TYPE option<int> DEFAULT 0;

DEFINE TABLE OVERWRITE org_invite TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE org_user ON org_invite TYPE string;
DEFINE FIELD OVERWRITE invitee_user ON org_invite TYPE string;
DEFINE FIELD OVERWRITE inviter_user ON org_invite TYPE string;
DEFINE FIELD OVERWRITE role ON org_invite TYPE string ASSERT $value INSIDE ['admin', 'member'];
DEFINE FIELD OVERWRITE created_at ON org_invite TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE org_invite_pair ON org_invite FIELDS org_user, invitee_user UNIQUE;
DEFINE INDEX OVERWRITE org_invite_invitee ON org_invite FIELDS invitee_user;

DEFINE TABLE OVERWRITE room TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE room_id ON room TYPE string;
DEFINE FIELD OVERWRITE name ON room TYPE string;
DEFINE FIELD OVERWRITE org_user ON room TYPE option<string>;
DEFINE FIELD OVERWRITE created_by ON room TYPE string;
DEFINE FIELD OVERWRITE created_at ON room TYPE datetime DEFAULT time::now();
DEFINE FIELD OVERWRITE membership_revision ON room TYPE int DEFAULT 0;
DEFINE INDEX OVERWRITE room_key ON room FIELDS room_id UNIQUE;
DEFINE INDEX OVERWRITE room_org ON room FIELDS org_user;

DEFINE TABLE OVERWRITE room_member TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE room_id ON room_member TYPE string;
DEFINE FIELD OVERWRITE member_user ON room_member TYPE string;
DEFINE FIELD OVERWRITE role ON room_member TYPE string ASSERT $value INSIDE ['owner', 'member'];
DEFINE FIELD OVERWRITE joined_at ON room_member TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE room_member_pair ON room_member FIELDS room_id, member_user UNIQUE;
DEFINE INDEX OVERWRITE room_member_user ON room_member FIELDS member_user;

DEFINE TABLE OVERWRITE room_invite TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE room_id ON room_invite TYPE string;
DEFINE FIELD OVERWRITE invitee_user ON room_invite TYPE string;
DEFINE FIELD OVERWRITE inviter_user ON room_invite TYPE string;
DEFINE FIELD OVERWRITE created_at ON room_invite TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE room_invite_pair ON room_invite FIELDS room_id, invitee_user UNIQUE;
DEFINE INDEX OVERWRITE room_invite_user ON room_invite FIELDS invitee_user;

DEFINE TABLE OVERWRITE room_world TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE room_id ON room_world TYPE string;
DEFINE FIELD OVERWRITE node_id ON room_world TYPE string;
DEFINE FIELD OVERWRITE added_by ON room_world TYPE string;
DEFINE FIELD OVERWRITE added_at ON room_world TYPE datetime DEFAULT time::now();
DEFINE INDEX OVERWRITE room_world_pair ON room_world FIELDS room_id, node_id UNIQUE;
DEFINE INDEX OVERWRITE room_world_node ON room_world FIELDS node_id;
