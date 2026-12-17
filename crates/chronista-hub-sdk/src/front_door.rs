//! Unison `frontdoor` channel (protocol 0.11.0): the public front door `hub.chronista.club/@{handle}`.
//! `get_front_door` works without login; everything else needs an authenticated user.
//! Sections the owner turned off are absent (`None`), never empty placeholders.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use unison::{ProtocolClient, network::channel::UnisonChannel};

use crate::{PresenceCard, Room, SdkError, rooms::parse};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedLink {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontDoorToggles {
    pub allow_follow: bool,
    pub show_public_rooms: bool,
    pub allow_direct_contact: bool,
    pub show_presence: bool,
    pub show_activity: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    pub item_key: String,
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
    pub url: Option<String>,
    pub published_at: String,
    pub app_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPage {
    pub items: Vec<ActivityItem>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontDoor {
    pub usr_id: String,
    pub handle: String,
    pub display_name: Option<String>,
    pub canonical_path: String,
    pub account_type: String,
    pub bio: Option<String>,
    pub pinned_links: Vec<PinnedLink>,
    pub toggles: FrontDoorToggles,
    pub follower_count: u64,
    /// `None` for guests.
    pub is_following: Option<bool>,
    /// `Some` only when `toggles.show_presence`.
    pub presence: Option<Vec<PresenceCard>>,
    /// `Some` only when `toggles.show_activity`.
    pub activity: Option<ActivityPage>,
    /// `Some` only when `toggles.show_public_rooms`.
    pub public_rooms: Option<Vec<Room>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFrontDoor {
    usr_id: String,
    handle: String,
    display_name: Option<String>,
    canonical_path: String,
    account_type: String,
    bio: Option<String>,
    pinned_links: Vec<PinnedLink>,
    toggles: FrontDoorToggles,
    follower_count: u64,
    is_following: Option<bool>,
    #[serde(default)]
    presence: Option<Vec<Value>>,
    #[serde(default)]
    activity: Option<ActivityPage>,
    #[serde(default)]
    public_rooms: Option<Vec<Room>>,
}

impl FrontDoor {
    fn from_value(v: Value) -> Result<Self, SdkError> {
        let raw: RawFrontDoor = parse(v)?;
        let presence = raw
            .presence
            .map(|cards| cards.into_iter().map(PresenceCard::from_value).collect())
            .transpose()?;
        Ok(Self {
            usr_id: raw.usr_id,
            handle: raw.handle,
            display_name: raw.display_name,
            canonical_path: raw.canonical_path,
            account_type: raw.account_type,
            bio: raw.bio,
            pinned_links: raw.pinned_links,
            toggles: raw.toggles,
            follower_count: raw.follower_count,
            is_following: raw.is_following,
            presence,
            activity: raw.activity,
            public_rooms: raw.public_rooms,
        })
    }
}

/// Partial update: `None` leaves a field unchanged; `bio: Some(None)` clears the bio.
#[derive(Debug, Clone, Default)]
pub struct FrontDoorUpdate {
    pub bio: Option<Option<String>>,
    pub pinned_links: Option<Vec<PinnedLink>>,
    pub allow_follow: Option<bool>,
    pub show_public_rooms: Option<bool>,
    pub allow_direct_contact: Option<bool>,
    pub show_presence: Option<bool>,
    pub show_activity: Option<bool>,
}

impl FrontDoorUpdate {
    fn to_payload(&self, handle: &str) -> Value {
        let mut m = Map::new();
        m.insert("handle".into(), json!(handle));
        if let Some(bio) = &self.bio {
            m.insert("bio".into(), json!(bio));
        }
        if let Some(links) = &self.pinned_links {
            m.insert("pinned_links".into(), json!(links));
        }
        for (k, v) in [
            ("allow_follow", self.allow_follow),
            ("show_public_rooms", self.show_public_rooms),
            ("allow_direct_contact", self.allow_direct_contact),
            ("show_presence", self.show_presence),
            ("show_activity", self.show_activity),
        ] {
            if let Some(v) = v {
                m.insert(k.into(), json!(v));
            }
        }
        Value::Object(m)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowState {
    pub following: bool,
    pub follower_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowedPublisher {
    pub usr_id: String,
    pub handle: String,
    pub display_name: Option<String>,
    pub canonical_path: String,
    pub account_type: String,
    pub followed_at: String,
}

pub struct UnisonFrontDoorSession {
    channel: UnisonChannel,
}

impl UnisonFrontDoorSession {
    pub async fn open(client: &ProtocolClient) -> Result<Self, SdkError> {
        Ok(Self {
            channel: client
                .open_channel("frontdoor")
                .await
                .map_err(|e| SdkError::Transport(e.to_string()))?,
        })
    }

    async fn raw(&self, method: &str, value: Value) -> Result<Value, SdkError> {
        self.channel
            .request(method, &value)
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))
    }

    /// Guest-safe. `activity_limit` 1..50 (default 20); pass the previous `next_cursor` to page.
    pub async fn get_front_door(
        &self,
        handle: &str,
        activity_limit: Option<usize>,
        activity_cursor: Option<&str>,
    ) -> Result<FrontDoor, SdkError> {
        let mut payload = json!({ "handle": handle });
        if let Some(limit) = activity_limit {
            payload["activity_limit"] = json!(limit);
        }
        if let Some(cursor) = activity_cursor {
            payload["activity_cursor"] = json!(cursor);
        }
        FrontDoor::from_value(self.raw("GetFrontDoor", payload).await?)
    }

    /// The person themself, or an organization owner/admin.
    pub async fn update_front_door(
        &self,
        handle: &str,
        update: &FrontDoorUpdate,
    ) -> Result<FrontDoor, SdkError> {
        FrontDoor::from_value(
            self.raw("UpdateFrontDoor", update.to_payload(handle))
                .await?,
        )
    }

    pub async fn follow(&self, handle: &str) -> Result<FollowState, SdkError> {
        parse(self.raw("Follow", json!({ "handle": handle })).await?)
    }

    pub async fn unfollow(&self, handle: &str) -> Result<FollowState, SdkError> {
        parse(self.raw("Unfollow", json!({ "handle": handle })).await?)
    }

    pub async fn list_following(&self) -> Result<Vec<FollowedPublisher>, SdkError> {
        #[derive(Deserialize)]
        struct List {
            following: Vec<FollowedPublisher>,
        }
        Ok(parse::<List>(self.raw("ListFollowing", json!({})).await?)?.following)
    }

    /// Get-or-create the 1:1 `direct` room with `handle`. Use the returned room with
    /// `UnisonRoomsSession::send_message` / `UnisonRoomSubscription::subscribe`.
    pub async fn open_direct_contact(&self, handle: &str) -> Result<Room, SdkError> {
        parse(
            self.raw("OpenDirectContact", json!({ "handle": handle }))
                .await?,
        )
    }

    pub async fn close(self) -> Result<(), SdkError> {
        self.channel
            .close()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))
    }
}
