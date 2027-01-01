//! Unison `account` channel: the caller's own profile and the one-time initial `@handle` claim.
//! Renames (30-day cooldown, 100-day reservation) stay on the Web `/settings` page.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use unison::{ProtocolClient, network::channel::UnisonChannel};

use crate::{SdkError, rooms::parse};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReservedHandle {
    pub handle: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeProfile {
    pub usr_id: String,
    pub handle: Option<String>,
    pub display_name: Option<String>,
    pub canonical_path: Option<String>,
    pub creo_sub: Option<String>,
    pub handle_changed_at: Option<String>,
    pub reserved_handle: Option<ReservedHandle>,
    #[serde(default)]
    pub terms_accepted_at: Option<String>,
    #[serde(default)]
    pub terms_version: Option<String>,
    #[serde(default)]
    pub required_terms_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedUser {
    pub usr_id: String,
    #[serde(default)]
    pub handle: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportReason {
    Spam,
    Harassment,
    HateSpeech,
    Inappropriate,
    Illegal,
    Other,
}

impl ReportReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Harassment => "harassment",
            Self::HateSpeech => "hate_speech",
            Self::Inappropriate => "inappropriate",
            Self::Illegal => "illegal",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportInput {
    pub target_kind: String,
    pub room_id: Option<String>,
    pub msg_id: Option<String>,
    pub target_user: Option<String>,
    pub reason: ReportReason,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportReceipt {
    pub report_id: String,
    pub status: String,
    pub created_at: String,
    pub duplicate: bool,
}

pub struct UnisonAccountSession {
    channel: UnisonChannel,
}

impl UnisonAccountSession {
    pub async fn open(client: &ProtocolClient) -> Result<Self, SdkError> {
        Ok(Self {
            channel: client
                .open_channel("account")
                .await
                .map_err(|e| SdkError::Transport(e.to_string()))?,
        })
    }

    async fn request(&self, method: &str, value: Value) -> Result<MeProfile, SdkError> {
        let response: Value = self
            .channel
            .request(method, &value)
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse(response)
    }

    pub async fn get_me(&self) -> Result<MeProfile, SdkError> {
        self.request("GetMe", json!({})).await
    }

    /// `None` or a blank string clears the display name; more than 80 characters is rejected.
    pub async fn update_display_name(
        &self,
        display_name: Option<&str>,
    ) -> Result<MeProfile, SdkError> {
        self.request("UpdateDisplayName", json!({ "display_name": display_name }))
            .await
    }

    /// Succeeds only while the caller has no handle (re-sending the same handle is a no-op).
    pub async fn claim_initial_handle(&self, handle: &str) -> Result<MeProfile, SdkError> {
        self.request("ClaimInitialHandle", json!({ "handle": handle }))
            .await
    }

    /// Accept the current Terms of Use / EULA (protocol 0.21.0, STORE-2).
    pub async fn accept_terms(&self, version: Option<&str>) -> Result<MeProfile, SdkError> {
        let payload = match version {
            Some(v) => json!({ "version": v }),
            None => json!({}),
        };
        self.request("AcceptTerms", payload).await
    }

    /// Block a user bidirectionally (`@handle` or `usr_` id) (protocol 0.21.0, STORE-2).
    pub async fn block_user(&self, user: &str) -> Result<BlockedUser, SdkError> {
        let response: Value = self
            .channel
            .request("BlockUser", &json!({ "user": user }))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse(response)
    }

    /// Unblock a previously blocked user (protocol 0.21.0, STORE-2). Idempotent.
    pub async fn unblock_user(&self, user: &str) -> Result<bool, SdkError> {
        let response: Value = self
            .channel
            .request("UnblockUser", &json!({ "user": user }))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        if let Some(err) = response.get("error").and_then(Value::as_str) {
            return Err(SdkError::Protocol(err.to_string()));
        }
        Ok(response
            .get("unblocked")
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }

    /// List users currently blocked by the caller (protocol 0.21.0, STORE-2).
    pub async fn list_blocked_users(&self) -> Result<Vec<BlockedUser>, SdkError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ListResp {
            #[serde(default)]
            blocked_users: Vec<BlockedUser>,
        }
        let response: Value = self
            .channel
            .request("ListBlockedUsers", &json!({}))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let parsed: ListResp = parse(response)?;
        Ok(parsed.blocked_users)
    }

    /// Submit a UGC abuse report against a message or user (protocol 0.21.0, STORE-2).
    pub async fn report_content(&self, input: &ReportInput) -> Result<ReportReceipt, SdkError> {
        let mut payload = serde_json::Map::new();
        payload.insert("target_kind".into(), json!(input.target_kind));
        payload.insert("reason".into(), json!(input.reason.as_str()));
        if let Some(room_id) = &input.room_id {
            payload.insert("room_id".into(), json!(room_id));
        }
        if let Some(msg_id) = &input.msg_id {
            payload.insert("msg_id".into(), json!(msg_id));
        }
        if let Some(target_user) = &input.target_user {
            payload.insert("target_user".into(), json!(target_user));
        }
        if let Some(detail) = &input.detail {
            payload.insert("detail".into(), json!(detail));
        }
        let response: Value = self
            .channel
            .request("ReportContent", &Value::Object(payload))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse(response)
    }

    /// Delete the caller's Chronista Hub account and user data (protocol 0.20.0).
    /// The shared Creo ID (Auth0) identity is preserved. Idempotent on retry.
    pub async fn delete_account(&self) -> Result<(), SdkError> {
        let response: Value = self
            .channel
            .request("DeleteAccount", &json!({}))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        if let Some(err) = response.get("error").and_then(Value::as_str) {
            return Err(SdkError::Protocol(err.to_string()));
        }
        Ok(())
    }

    pub async fn close(self) -> Result<(), SdkError> {
        self.channel
            .close()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))
    }
}
