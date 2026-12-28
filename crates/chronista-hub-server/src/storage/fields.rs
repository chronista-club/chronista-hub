// mem_1CiPkzLnMFjtEA9YExBquk / mem_1CiPkzY3WARbhovkJQ3bUe — Field (@handle~slug) 台帳の永続化と署名鍵初期化
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{RoomFault, Storage, retry_on_conflict};
use crate::fields::{FieldSigner, MAX_PERFORMERS};
use crate::model::{UserEntry, Visibility, canonical_handle, canonical_room_slug};
use crate::presence::Audience;

const SIGNING_KEY_SLOT: &str = "join_token_ed25519";

pub const FIELD_SELECT: &str = "
    field_id, owner_user, slug, title, description, visibility,
    audience, room_id, performer_users ?? [] AS performer_users,
    created_by, <string> created_at AS created_at, <string> updated_at AS updated_at
";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldRow {
    pub field_id: String,
    pub owner_user: String,
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub visibility: Visibility,
    #[serde(default)]
    pub audience: Option<Audience>,
    #[serde(default)]
    pub room_id: Option<String>,
    #[serde(default)]
    pub performer_users: Vec<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct NewField {
    pub owner_user: String,
    pub slug: String,
    pub title: String,
    pub description: Option<String>,
    pub visibility: Visibility,
    pub audience: Option<Audience>,
    pub room_id: Option<String>,
    pub performer_users: Vec<String>,
    pub created_by: String,
}

#[derive(Debug, Clone, Default)]
pub struct FieldPatch {
    pub slug: Option<String>,
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub visibility: Option<Visibility>,
    pub audience: Option<Option<Audience>>,
    pub room_id: Option<Option<String>>,
    pub performer_users: Option<Vec<String>>,
}

fn new_field_id() -> String {
    const ALPHABET: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    let body: String = bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!("fld_{body}")
}

pub fn validate_field_title(raw: &str) -> Result<String, RoomFault> {
    let t = raw.trim();
    let count = t.chars().count();
    if !(1..=100).contains(&count) || t.chars().any(char::is_control) {
        return Err(RoomFault::BadRequest);
    }
    Ok(t.to_string())
}

pub fn validate_field_description(raw: Option<&str>) -> Result<Option<String>, RoomFault> {
    let Some(s) = raw else {
        return Ok(None);
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > 500 {
        return Err(RoomFault::BadRequest);
    }
    Ok(Some(trimmed.to_string()))
}

#[derive(Deserialize)]
struct SigningKeyRow {
    kid: String,
    seed_b64: String,
}

impl Storage {
    pub async fn resolve_performer_users(
        &self,
        inputs: &[String],
        actor: &str,
    ) -> anyhow::Result<Vec<String>> {
        if inputs.len() > MAX_PERFORMERS {
            return Err(RoomFault::BadRequest.into());
        }
        let mut out = Vec::with_capacity(inputs.len());
        for raw in inputs {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(RoomFault::BadRequest.into());
            }
            let user = self
                .resolve_room_account(trimmed, actor)
                .await?
                .filter(|u| u.account_type == "user" && !u.usr_id.is_empty())
                .ok_or(RoomFault::BadRequest)?;
            if !out.contains(&user.usr_id) {
                out.push(user.usr_id);
            }
        }
        Ok(out)
    }

    pub async fn create_field(&self, input: NewField) -> anyhow::Result<FieldRow> {
        let slug = crate::fields::normalize_explicit_field_slug(&input.slug)
            .ok_or(RoomFault::BadRequest)?;
        let title = validate_field_title(&input.title)?;
        let description = validate_field_description(input.description.as_deref())?;
        let field_id = new_field_id();
        let slug_key = format!("{}~{}", input.owner_user, slug);
        let (has_audience, audience_val) = match (&input.visibility, &input.audience) {
            (Visibility::Shared, Some(a)) if !a.is_empty() => (true, serde_json::to_value(a)?),
            _ => (false, json!({})),
        };
        let (has_desc, desc_val) = match &description {
            Some(d) => (true, d.as_str()),
            None => (false, ""),
        };
        let (has_room, room_val) = match &input.room_id {
            Some(r) => (true, r.as_str()),
            None => (false, ""),
        };

        self.room_transaction(
            "BEGIN TRANSACTION;
             IF $has_room {
                 LET $rm = (SELECT * FROM ONLY type::record('room', $room_id));
                 IF $rm = NONE { THROW 'rooms:bad_request'; };
                 IF ($rm.kind ?? 'standard') = 'direct' OR ($rm.org_user ?? $rm.created_by) != $owner_user {
                     THROW 'rooms:bad_request';
                 };
             };
             IF array::len((SELECT VALUE field_id FROM field WHERE slug_key = $slug_key)) > 0 {
                 THROW 'rooms:conflict';
             };
             CREATE type::record('field', $field_id) CONTENT {
                 field_id: $field_id,
                 owner_user: $owner_user,
                 slug: $slug,
                 slug_key: $slug_key,
                 title: $title,
                 description: IF $has_desc THEN $description ELSE NONE END,
                 visibility: $visibility,
                 audience: IF $has_audience THEN $audience ELSE NONE END,
                 room_id: IF $has_room THEN $room_id ELSE NONE END,
                 performer_users: $performer_users,
                 created_by: $created_by,
                 created_at: time::now(),
                 updated_at: time::now()
             };
             COMMIT TRANSACTION;",
            json!({
                "field_id": field_id,
                "owner_user": input.owner_user,
                "slug": slug,
                "slug_key": slug_key,
                "title": title,
                "has_desc": has_desc,
                "description": desc_val,
                "visibility": input.visibility,
                "has_audience": has_audience,
                "audience": audience_val,
                "has_room": has_room,
                "room_id": room_val,
                "performer_users": input.performer_users,
                "created_by": input.created_by,
            }),
        )
        .await?;

        self.get_field_by_id(&field_id)
            .await?
            .ok_or_else(|| RoomFault::NotFound.into())
    }

    pub async fn update_field(
        &self,
        field_id: &str,
        patch: FieldPatch,
    ) -> anyhow::Result<FieldRow> {
        let (patch_slug, slug_val) = match patch.slug {
            Some(s) => (
                true,
                crate::fields::normalize_explicit_field_slug(&s).ok_or(RoomFault::BadRequest)?,
            ),
            None => (false, String::new()),
        };
        let (patch_title, title_val) = match patch.title {
            Some(t) => (true, validate_field_title(&t)?),
            None => (false, String::new()),
        };
        let (patch_desc, has_desc, desc_val) = match patch.description {
            Some(d) => match validate_field_description(d.as_deref())? {
                Some(s) => (true, true, s),
                None => (true, false, String::new()),
            },
            None => (false, false, String::new()),
        };
        let (patch_vis, vis_val) = match patch.visibility {
            Some(v) => (true, v),
            None => (false, Visibility::Private),
        };
        let (patch_aud, has_audience, audience_val) = match patch.audience {
            Some(Some(a)) if !a.is_empty() => (true, true, serde_json::to_value(a)?),
            Some(_) => (true, false, json!({})),
            None => (false, false, json!({})),
        };
        let (patch_room, has_room, room_val) = match patch.room_id {
            Some(Some(r)) => (true, true, r),
            Some(None) => (true, false, String::new()),
            None => (false, false, String::new()),
        };
        let (patch_perf, perf_val) = match patch.performer_users {
            Some(p) => {
                if p.len() > MAX_PERFORMERS {
                    return Err(RoomFault::BadRequest.into());
                }
                (true, p)
            }
            None => (false, Vec::new()),
        };

        self.room_transaction(
            "BEGIN TRANSACTION;
             LET $existing = (SELECT * FROM ONLY type::record('field', $field_id));
             IF $existing = NONE { THROW 'rooms:not_found'; };
             LET $next_slug = IF $patch_slug { $slug } ELSE { $existing.slug };
             LET $next_slug_key = $existing.owner_user + '~' + $next_slug;
             IF array::len((SELECT VALUE field_id FROM field WHERE slug_key = $next_slug_key AND field_id != $field_id)) > 0 {
                 THROW 'rooms:conflict';
             };
             IF $patch_room AND $has_room {
                 LET $rm = (SELECT * FROM ONLY type::record('room', $room_id));
                 IF $rm = NONE { THROW 'rooms:bad_request'; };
                 IF ($rm.kind ?? 'standard') = 'direct' OR ($rm.org_user ?? $rm.created_by) != $existing.owner_user {
                     THROW 'rooms:bad_request';
                 };
             };
             LET $next_vis = IF $patch_vis { $visibility } ELSE { $existing.visibility };
             IF $patch_aud AND $has_audience AND $next_vis != 'shared' {
                 THROW 'rooms:bad_request';
             };
             UPDATE type::record('field', $field_id) SET
                 slug = $next_slug,
                 slug_key = $next_slug_key,
                 title = IF $patch_title { $title } ELSE { title },
                 description = IF $patch_desc { IF $has_desc { $description } ELSE { NONE } } ELSE { description },
                 visibility = $next_vis,
                 audience = IF $next_vis != 'shared' { NONE } ELSE { IF $patch_aud { IF $has_audience { $audience } ELSE { NONE } } ELSE { audience } },
                 room_id = IF $patch_room { IF $has_room { $room_id } ELSE { NONE } } ELSE { room_id },
                 performer_users = IF $patch_perf { $performer_users } ELSE { performer_users },
                 updated_at = time::now();
             COMMIT TRANSACTION;",
            json!({
                "field_id": field_id,
                "patch_slug": patch_slug,
                "slug": slug_val,
                "patch_title": patch_title,
                "title": title_val,
                "patch_desc": patch_desc,
                "has_desc": has_desc,
                "description": desc_val,
                "patch_vis": patch_vis,
                "visibility": vis_val,
                "patch_aud": patch_aud,
                "has_audience": has_audience,
                "audience": audience_val,
                "patch_room": patch_room,
                "has_room": has_room,
                "room_id": room_val,
                "patch_perf": patch_perf,
                "performer_users": perf_val,
            }),
        )
        .await?;

        self.get_field_by_id(field_id)
            .await?
            .ok_or_else(|| RoomFault::NotFound.into())
    }

    pub async fn delete_field(&self, field_id: &str) -> anyhow::Result<bool> {
        let Some(_) = self.get_field_by_id(field_id).await? else {
            return Ok(false);
        };
        self.db()
            .conn()
            .query("DELETE type::record('field', $field_id) RETURN NONE")
            .bind(("field_id", field_id.to_string()))
            .await?
            .check()?;
        Ok(true)
    }

    pub async fn get_field_by_id(&self, field_id: &str) -> anyhow::Result<Option<FieldRow>> {
        let sql = format!("SELECT {FIELD_SELECT} FROM type::record('field', $field_id)");
        let rows: Vec<FieldRow> = self
            .room_query(&sql, json!({ "field_id": field_id }))
            .await?;
        Ok(rows.into_iter().next())
    }

    pub async fn get_field_by_owner_slug(
        &self,
        owner_user: &str,
        slug: &str,
    ) -> anyhow::Result<Option<FieldRow>> {
        let Some(canon_slug) = canonical_room_slug(slug) else {
            return Ok(None);
        };
        let slug_key = format!("{owner_user}~{canon_slug}");
        let sql = format!("SELECT {FIELD_SELECT} FROM field WHERE slug_key = $slug_key LIMIT 1");
        let rows: Vec<FieldRow> = self
            .room_query(&sql, json!({ "slug_key": slug_key }))
            .await?;
        Ok(rows.into_iter().next())
    }

    pub async fn resolve_publisher_handle(
        &self,
        handle: &str,
    ) -> anyhow::Result<Option<UserEntry>> {
        let Some(h) = canonical_handle(handle.trim().trim_start_matches('@')) else {
            return Ok(None);
        };
        let user = match self.get_user_by_handle(&h).await? {
            Some(u) => Some(u),
            None => self.resolve_moved_handle(&h).await?,
        };
        Ok(user.filter(|u| u.public().is_some()))
    }

    pub async fn list_fields_of_owner(&self, owner_user: &str) -> anyhow::Result<Vec<FieldRow>> {
        let sql = format!(
            "SELECT {FIELD_SELECT} FROM field WHERE owner_user = $owner ORDER BY created_at ASC"
        );
        self.room_query(&sql, json!({ "owner": owner_user })).await
    }

    pub async fn list_all_fields(&self) -> anyhow::Result<Vec<FieldRow>> {
        let sql = format!("SELECT {FIELD_SELECT} FROM field ORDER BY created_at ASC");
        self.room_query(&sql, json!({})).await
    }

    /// 環境変数 `HUB_JOIN_TOKEN_KEY` または DB `hub_signing_key` から Ed25519 署名器を取得する。
    pub async fn field_signer(&self) -> anyhow::Result<Arc<FieldSigner>> {
        if let Ok(env_seed) = std::env::var("HUB_JOIN_TOKEN_KEY")
            && !env_seed.trim().is_empty()
        {
            let bytes = URL_SAFE_NO_PAD
                .decode(env_seed.trim())
                .map_err(|e| anyhow::anyhow!("invalid HUB_JOIN_TOKEN_KEY base64url: {e}"))?;
            let seed: [u8; 32] = bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("HUB_JOIN_TOKEN_KEY must decode to 32 bytes"))?;
            let kid = std::env::var("HUB_JOIN_TOKEN_KID")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| derive_kid(&seed));
            return Ok(Arc::new(FieldSigner::from_seed(kid, seed)?));
        }

        let signer = self
            .signer_cache
            .get_or_try_init(|| async {
                let loaded = self.load_or_create_db_signing_key().await?;
                Ok::<Arc<FieldSigner>, anyhow::Error>(Arc::new(loaded))
            })
            .await?;
        Ok(Arc::clone(signer))
    }

    pub async fn field_jwks_json(&self) -> anyhow::Result<String> {
        Ok(self.field_signer().await?.jwks_value().to_string())
    }

    async fn load_or_create_db_signing_key(&self) -> anyhow::Result<FieldSigner> {
        if let Some(existing) = self.read_db_signing_key().await? {
            return existing;
        }

        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        let kid = derive_kid(&seed);
        let seed_b64 = URL_SAFE_NO_PAD.encode(seed);

        let _ = retry_on_conflict("init_hub_signing_key", || async {
            let mut resp = self
                .db()
                .conn()
                .query(
                    "BEGIN TRANSACTION;
                     IF array::len((SELECT VALUE slot FROM hub_signing_key WHERE slot = $slot)) = 0 {
                         CREATE type::record('hub_signing_key', $slot) CONTENT {
                             slot: $slot,
                             kid: $kid,
                             seed_b64: $seed_b64,
                             created_at: time::now()
                         };
                     };
                     COMMIT TRANSACTION;",
                )
                .bind(json!({
                    "slot": SIGNING_KEY_SLOT,
                    "kid": kid,
                    "seed_b64": seed_b64,
                }))
                .await?;
            let errors = resp.take_errors();
            if !errors.is_empty() {
                let msg = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                if !msg.contains("already contains") {
                    anyhow::bail!("{msg}");
                }
            }
            Ok(())
        })
        .await;

        self.read_db_signing_key()
            .await?
            .ok_or_else(|| anyhow::anyhow!("failed to persist or load hub_signing_key"))?
    }

    async fn read_db_signing_key(&self) -> anyhow::Result<Option<anyhow::Result<FieldSigner>>> {
        let rows: Vec<SigningKeyRow> = self
            .room_query(
                "SELECT kid, seed_b64 FROM type::record('hub_signing_key', $slot)",
                json!({ "slot": SIGNING_KEY_SLOT }),
            )
            .await?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        let decoded = match URL_SAFE_NO_PAD.decode(row.seed_b64.trim()) {
            Ok(b) => b,
            Err(e) => return Ok(Some(Err(anyhow::anyhow!("corrupt seed_b64: {e}")))),
        };
        let seed: [u8; 32] = match decoded.try_into() {
            Ok(s) => s,
            Err(_) => return Ok(Some(Err(anyhow::anyhow!("seed_b64 is not 32 bytes")))),
        };
        Ok(Some(FieldSigner::from_seed(row.kid, seed)))
    }
}

fn derive_kid(seed: &[u8; 32]) -> String {
    let digest = Sha256::digest(seed);
    let hex: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("hub-ed25519-{hex}")
}
