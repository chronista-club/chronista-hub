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
