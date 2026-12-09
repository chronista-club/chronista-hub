DEFINE FIELD OVERWRITE last_seq ON room TYPE int DEFAULT 0;

DEFINE TABLE OVERWRITE room_message TYPE NORMAL SCHEMAFULL;
DEFINE FIELD OVERWRITE msg_id ON room_message TYPE string;
DEFINE FIELD OVERWRITE room_id ON room_message TYPE string;
DEFINE FIELD OVERWRITE seq ON room_message TYPE int;
DEFINE FIELD OVERWRITE sender_kind ON room_message TYPE string ASSERT $value INSIDE ['human', 'vp-world'];
DEFINE FIELD OVERWRITE sender_id ON room_message TYPE string;
DEFINE FIELD OVERWRITE body ON room_message TYPE string;
DEFINE FIELD OVERWRITE target ON room_message TYPE option<string>;
DEFINE FIELD OVERWRITE created_at ON room_message TYPE datetime DEFAULT time::now();
DEFINE FIELD OVERWRITE deleted_at ON room_message TYPE option<datetime>;
DEFINE INDEX OVERWRITE room_message_key ON room_message FIELDS msg_id UNIQUE;
DEFINE INDEX OVERWRITE room_message_seq ON room_message FIELDS room_id, seq UNIQUE;
