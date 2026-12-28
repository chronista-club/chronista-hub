use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::auth::Principal;
use crate::db::Db;

const TOKEN_PREFIX: &str = "cht_";
const DEFAULT_TTL_DAYS: u32 = 365;
const ROTATE_OVERLAP_DAYS: u32 = 30;

fn generate_token() -> (String, String) {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let plaintext = format!("{TOKEN_PREFIX}{}", hex::encode(bytes));
    (plaintext.clone(), hash_token(&plaintext))
}

fn hash_token(plaintext: &str) -> String {
    hex::encode(Sha256::digest(plaintext.as_bytes()))
}

mod hex {
    pub fn encode(bytes: impl AsRef<[u8]>) -> String {
        bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[derive(Serialize)]
pub struct IssuedToken {
    pub token: String,
    pub token_id: String,
    pub app_id: String,
    pub scopes: Vec<String>,
    pub expires_at: String,
}

// 将来の Debug ログでも平文 token が漏れないよう、手動実装で REDACTED にする。
impl std::fmt::Debug for IssuedToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedToken")
            .field("token", &"[REDACTED]")
            .field("token_id", &self.token_id)
            .field("app_id", &self.app_id)
            .field("scopes", &self.scopes)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TokenMeta {
    pub token_id: String,
    pub app_id: String,
    pub scopes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: String,
    pub expires_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<String>,
}

#[derive(Clone)]
pub struct ProductTokenStore {
    db: Db,
}

impl ProductTokenStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn issue(
        &self,
        app_id: &str,
        scopes: &[String],
        ttl_days: Option<u32>,
        note: Option<String>,
    ) -> anyhow::Result<IssuedToken> {
        let (plaintext, hash) = generate_token();
        let ttl = ttl_days.unwrap_or(DEFAULT_TTL_DAYS);

        let rows: Vec<serde_json::Value> = self
            .db
            .conn()
            .query(format!(
                "CREATE type::record('hub_product_token', $hash) CONTENT {{
                    token_hash: $hash,
                    app_id: $app_id,
                    scopes: $scopes,
                    note: $note,
                    created_at: time::now(),
                    expires_at: time::now() + {ttl}d,
                    revoked_at: NONE
                }} RETURN token_hash, app_id, scopes, <string> expires_at AS expires_at"
            ))
            .bind(("hash", hash.clone()))
            .bind(("app_id", app_id.to_string()))
            .bind(("scopes", scopes.to_vec()))
            .bind(("note", note))
            .await?
            .take(0)?;

        let row = rows
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("token create returned no row"))?;
        Ok(IssuedToken {
            token: plaintext,
            token_id: hash,
            app_id: app_id.to_string(),
            scopes: scopes.to_vec(),
            expires_at: row
                .get("expires_at")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        })
    }

    pub fn hash_of(plaintext: &str) -> Option<String> {
        plaintext
            .starts_with(TOKEN_PREFIX)
            .then(|| hash_token(plaintext))
    }

    pub async fn verify(&self, plaintext: &str) -> anyhow::Result<Option<Principal>> {
        let Some(hash) = Self::hash_of(plaintext) else {
            return Ok(None);
        };
        self.verify_hash(&hash).await
    }

    pub async fn verify_hash(&self, hash: &str) -> anyhow::Result<Option<Principal>> {
        #[derive(Deserialize)]
        struct Row {
            app_id: String,
            scopes: Vec<String>,
        }
        let rows: Vec<serde_json::Value> = self
            .db
            .conn()
            .query(
                "SELECT app_id, scopes FROM hub_product_token
                 WHERE token_hash = $hash AND revoked_at IS NONE AND expires_at > time::now()
                 LIMIT 1",
            )
            .bind(("hash", hash.to_string()))
            .await?
            .take(0)?;
        let Some(value) = rows.into_iter().next() else {
            return Ok(None);
        };
        let row: Row = serde_json::from_value(value)?;
        Ok(Some(Principal::App {
            app_id: row.app_id,
            scopes: row.scopes,
        }))
    }

    // 旧 token の短縮と新規発行を同一 transaction にし、片方だけの成立を防ぐ。
    pub async fn rotate(
        &self,
        app_id: &str,
        scopes: &[String],
        note: Option<String>,
    ) -> anyhow::Result<IssuedToken> {
        let (plaintext, hash) = generate_token();
        let ttl = DEFAULT_TTL_DAYS;
        // 権限なし token の意図しない発行を防ぐため、空 scopes は直近 active token から継承する。
        let scopes_expr = if scopes.is_empty() {
            "$inherited"
        } else {
            "$scopes"
        };
        let sql = format!(
            "BEGIN TRANSACTION;
             LET $inherited = (SELECT VALUE scopes FROM hub_product_token
                 WHERE app_id = $app_id AND revoked_at IS NONE AND expires_at > time::now()
                 ORDER BY created_at DESC LIMIT 1)[0] ?? [];
             UPDATE hub_product_token
                 SET expires_at = time::now() + {ROTATE_OVERLAP_DAYS}d
                 WHERE app_id = $app_id AND revoked_at IS NONE
                   AND expires_at > time::now() + {ROTATE_OVERLAP_DAYS}d
                 RETURN NONE;
             CREATE type::record('hub_product_token', $hash) CONTENT {{
                 token_hash: $hash,
                 app_id: $app_id,
                 scopes: {scopes_expr},
                 note: $note,
                 created_at: time::now(),
                 expires_at: time::now() + {ttl}d,
                 revoked_at: NONE
             }} RETURN token_hash, app_id, scopes, <string> expires_at AS expires_at;
             COMMIT TRANSACTION;"
        );
        let mut response = self
            .db
            .conn()
            .query(sql)
            .bind(("app_id", app_id.to_string()))
            .bind(("scopes", scopes.to_vec()))
            .bind(("hash", hash.clone()))
            .bind(("note", note))
            .await?
            .check()?;
        // SurrealDB は BEGIN/COMMIT も index に数えるため、0=BEGIN 1=LET 2=UPDATE 3=CREATE 4=COMMIT。
        let rows: Vec<serde_json::Value> = response.take(3)?;
        let row = rows
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("rotate create returned no row"))?;
        Ok(IssuedToken {
            token: plaintext,
            token_id: hash,
            app_id: app_id.to_string(),
            scopes: row
                .get("scopes")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default(),
            expires_at: row
                .get("expires_at")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        })
    }

    pub async fn revoke(&self, app_id: &str, token_id: &str) -> anyhow::Result<bool> {
        let rows: Vec<serde_json::Value> = self
            .db
            .conn()
            .query(
                "UPDATE hub_product_token SET revoked_at = time::now()
                 WHERE token_hash = $id AND app_id = $app_id AND revoked_at IS NONE
                 RETURN token_hash",
            )
            .bind(("id", token_id.to_string()))
            .bind(("app_id", app_id.to_string()))
            .await?
            .take(0)?;
        Ok(!rows.is_empty())
    }

    pub async fn list(&self, app_id: &str) -> anyhow::Result<Vec<TokenMeta>> {
        let rows: Vec<serde_json::Value> = self
            .db
            .conn()
            .query(
                "SELECT token_hash AS token_id, app_id, scopes, note,
                        <string> created_at AS created_at,
                        <string> expires_at AS expires_at,
                        IF revoked_at IS NONE THEN NONE ELSE <string> revoked_at END AS revoked_at
                 FROM hub_product_token WHERE app_id = $app_id ORDER BY created_at",
            )
            .bind(("app_id", app_id.to_string()))
            .await?
            .take(0)?;
        rows.into_iter()
            .map(|v| serde_json::from_value::<TokenMeta>(v).map_err(anyhow::Error::from))
            .collect()
    }
}
