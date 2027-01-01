use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Public,
    Shared,
    Private,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resource {
    pub id: String,
    #[serde(rename = "type")]
    pub r#type: String,
    pub path: String,
    pub handle: String,
    // app が任意の所有者を名乗れないよう、owner は ingestion で受けず認証済み federation 経路で設定する。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub visibility: Visibility,
    pub payload: serde_json::Value,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppManifest {
    #[serde(rename = "appId")]
    pub app_id: String,
    pub name: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppStatus {
    Pending,
    Active,
    Deregistering,
    Deregistered,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub app_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_url: Option<String>,
    pub status: AppStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserEntry {
    pub usr_id: String,
    pub handle: Option<String>,
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creo_sub: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_changed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_accepted_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_version: Option<String>,
    pub account_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HandleReserve {
    pub handle: String,
    pub usr_id: String,
    pub expires_at: String,
}

#[derive(Debug)]
pub enum RenameOutcome {
    Renamed(UserEntry),
    Taken,
    Cooldown {
        // クライアントが再試行可能時刻を示せるよう、解除時刻を返す。
        until: String,
    },
}

impl UserEntry {
    pub fn canonical_path(&self) -> Option<String> {
        self.handle.as_ref().map(|h| format!("/@{h}"))
    }

    pub fn public(&self) -> Option<PublicUser> {
        if !self.is_publisher_kind() {
            return None;
        }
        let handle = self.handle.clone()?;
        Some(PublicUser {
            usr_id: self.usr_id.clone(),
            canonical_path: format!("/@{handle}"),
            handle,
            display_name: self.display_name.clone(),
            account_type: self.account_type.clone(),
        })
    }

    pub fn is_publisher_kind(&self) -> bool {
        self.account_type == "user" || self.account_type == "organization"
    }

    pub fn is_organization(&self) -> bool {
        self.account_type == "organization"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicUser {
    pub usr_id: String,
    pub handle: String,
    pub display_name: Option<String>,
    pub canonical_path: String,
    pub account_type: String,
}

pub fn role_can_publish(role: &str) -> bool {
    matches!(role, "owner" | "admin" | "member")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Publication {
    pub publisher_usr_id: String,
    pub slug: String,
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    pub app_id: String,
    #[serde(default)]
    pub updated_at: Option<String>,
}

pub const RESERVED_PUBLICATION_SLUGS: &[&str] = &[
    "identity", "apps", "node", "world", "api", "oauth", "errors", "static", "health",
];

pub fn canonical_slug(input: &str) -> Option<String> {
    let s = input.trim().to_ascii_lowercase();
    let mut bytes = s.bytes();
    let first_ok = bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let rest_ok = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    (first_ok && rest_ok && s.len() <= 63 && !RESERVED_PUBLICATION_SLUGS.contains(&s.as_str()))
        .then_some(s)
}

/// Room の slug（`@handle#slug`）。publication と違い予約語は無い。小文字化だけ受ける。
pub fn canonical_room_slug(input: &str) -> Option<String> {
    let s = input.trim().to_ascii_lowercase();
    let mut bytes = s.bytes();
    let first_ok = bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let rest_ok = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    (first_ok && rest_ok && s.len() <= 63).then_some(s)
}

pub fn canonical_handle(input: &str) -> Option<String> {
    let h = input.trim().to_ascii_lowercase();
    let mut chars = h.bytes();
    let first_ok = chars
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let rest_ok = chars.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    (first_ok && rest_ok && h.len() <= 31).then_some(h)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    #[serde(rename = "resource.created")]
    ResourceCreated,
    #[serde(rename = "resource.updated")]
    ResourceUpdated,
    #[serde(rename = "resource.deleted")]
    ResourceDeleted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub event_id: String,
    pub app_id: String,
    pub kind: EventKind,
    pub resource: Resource,
    pub idempotency: String,
    pub emitted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredEvent {
    #[serde(flatten)]
    pub envelope: EventEnvelope,
    pub received_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processed_at: Option<i64>,
    #[serde(default)]
    pub publisher_checked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValidationError {
    pub field: String,
    pub message: String,
}

/// Unison の `nodes` だけが書く行。イベント取り込みからは作成も変更も削除もさせない。
pub fn is_reserved_resource(id: &str, r#type: &str) -> bool {
    matches!(r#type, "vp-node" | "vp-world")
        || id.starts_with("vp-node:")
        || id.starts_with("vp-world:")
}

fn require_str(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    errors: &mut Vec<ValidationError>,
) -> Option<String> {
    match obj.get(key).and_then(|v| v.as_str()) {
        Some(s) => Some(s.to_string()),
        None => {
            errors.push(ValidationError {
                field: key.into(),
                message: "required string".into(),
            });
            None
        }
    }
}

pub fn validate_envelope(input: &serde_json::Value) -> Result<EventEnvelope, Vec<ValidationError>> {
    let mut errors: Vec<ValidationError> = Vec::new();
    let Some(obj) = input.as_object() else {
        return Err(vec![ValidationError {
            field: String::new(),
            message: "must be object".into(),
        }]);
    };

    let event_id = require_str(obj, "event_id", &mut errors);
    let app_id = require_str(obj, "app_id", &mut errors);
    let idempotency = require_str(obj, "idempotency", &mut errors);
    let emitted_at = require_str(obj, "emitted_at", &mut errors);

    let kind = match obj.get("kind").and_then(|v| v.as_str()) {
        Some("resource.created") => Some(EventKind::ResourceCreated),
        Some("resource.updated") => Some(EventKind::ResourceUpdated),
        Some("resource.deleted") => Some(EventKind::ResourceDeleted),
        _ => {
            errors.push(ValidationError {
                field: "kind".into(),
                message: "must be resource.created | resource.updated | resource.deleted".into(),
            });
            None
        }
    };

    let resource = match obj.get("resource") {
        Some(r) => validate_resource(r, &mut errors),
        None => {
            errors.push(ValidationError {
                field: "resource".into(),
                message: "required object".into(),
            });
            None
        }
    };

    if errors.is_empty() {
        Ok(EventEnvelope {
            event_id: event_id.unwrap(),
            app_id: app_id.unwrap(),
            kind: kind.unwrap(),
            resource: resource.unwrap(),
            idempotency: idempotency.unwrap(),
            emitted_at: emitted_at.unwrap(),
        })
    } else {
        Err(errors)
    }
}

fn validate_resource(
    input: &serde_json::Value,
    errors: &mut Vec<ValidationError>,
) -> Option<Resource> {
    let Some(obj) = input.as_object() else {
        errors.push(ValidationError {
            field: "resource".into(),
            message: "must be object".into(),
        });
        return None;
    };
    let mut local: Vec<ValidationError> = Vec::new();
    let id = require_str(obj, "id", &mut local);
    let r#type = require_str(obj, "type", &mut local);
    if is_reserved_resource(
        id.as_deref().unwrap_or_default(),
        r#type.as_deref().unwrap_or_default(),
    ) {
        local.push(ValidationError {
            field: "id".into(),
            message: "vp-node / vp-world records are reserved for federation".into(),
        });
    }
    let path = require_str(obj, "path", &mut local);
    let handle = require_str(obj, "handle", &mut local);

    let visibility = match obj.get("visibility").and_then(|v| v.as_str()) {
        Some("public") => Some(Visibility::Public),
        Some("shared") => Some(Visibility::Shared),
        Some("private") => Some(Visibility::Private),
        _ => {
            local.push(ValidationError {
                field: "visibility".into(),
                message: "must be public | shared | private".into(),
            });
            None
        }
    };

    let payload = match obj.get("payload") {
        Some(v) if v.is_object() => v.clone(),
        _ => {
            local.push(ValidationError {
                field: "payload".into(),
                message: "must be object".into(),
            });
            serde_json::Value::Null
        }
    };
    let created_at = require_str(obj, "createdAt", &mut local);
    let updated_at = require_str(obj, "updatedAt", &mut local);

    if local.is_empty() {
        Some(Resource {
            id: id.unwrap(),
            r#type: r#type.unwrap(),
            path: path.unwrap(),
            handle: handle.unwrap(),
            owner: None,
            visibility: visibility.unwrap(),
            payload,
            created_at: created_at.unwrap(),
            updated_at: updated_at.unwrap(),
        })
    } else {
        for e in local {
            errors.push(ValidationError {
                field: format!("resource.{}", e.field),
                message: e.message,
            });
        }
        None
    }
}
