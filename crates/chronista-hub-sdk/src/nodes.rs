//! Unison `nodes` channel — VP machine discovery (`nodes.Discover`).

use serde::{Deserialize, Serialize};
use serde_json::json;
use unison::{ProtocolClient, network::channel::UnisonChannel};

use crate::{Audience, SdkError, Visibility, rooms::parse};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredNode {
    #[serde(default, alias = "node_id")]
    pub node_id: Option<String>,
    pub handle: String,
    pub name: String,
    #[serde(default)]
    pub endpoints: Vec<String>,
    #[serde(default, alias = "registered_at")]
    pub registered_at: String,
    pub visibility: Visibility,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub audience: Option<Audience>,
}

pub struct UnisonNodesSession {
    channel: UnisonChannel,
}

impl UnisonNodesSession {
    pub async fn open(client: &ProtocolClient) -> Result<Self, SdkError> {
        Ok(Self {
            channel: client
                .open_channel("nodes")
                .await
                .map_err(|e| SdkError::Transport(e.to_string()))?,
        })
    }

    pub async fn discover(&self) -> Result<Vec<DiscoveredNode>, SdkError> {
        #[derive(Deserialize)]
        struct NodeList {
            nodes: Vec<DiscoveredNode>,
        }
        let raw = self
            .channel
            .request("Discover", &json!({}))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        Ok(parse::<NodeList>(raw)?.nodes)
    }

    pub async fn close(self) -> Result<(), SdkError> {
        self.channel
            .close()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovered_node_accepts_server_snake_case_and_serializes_camel_case() {
        let server_wire = json!({
            "node_id": "nd_mito_mac",
            "handle": "mito-mac.local",
            "name": "mito-mac.local",
            "endpoints": ["192.168.1.10:12879"],
            "registered_at": "2026-12-28T00:00:00Z",
            "visibility": "private",
            "connected": true,
        });
        let parsed: DiscoveredNode = serde_json::from_value(server_wire).unwrap();
        assert_eq!(parsed.node_id.as_deref(), Some("nd_mito_mac"));
        assert_eq!(parsed.handle, "mito-mac.local");
        assert_eq!(parsed.registered_at, "2026-12-28T00:00:00Z");
        assert!(parsed.connected);

        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["nodeId"], json!("nd_mito_mac"));
        assert_eq!(serialized["registeredAt"], json!("2026-12-28T00:00:00Z"));
        let roundtrip: DiscoveredNode = serde_json::from_value(serialized).unwrap();
        assert_eq!(roundtrip, parsed);
    }
}
