// mem_1ChqHRE7ozQNHJTrHMJsk3 — spec 01 / design 01 の契約テスト（storage・HTTP・Unison）。
mod common;
use common::connect_test;

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use chronista_hub_server::db::run_pending_migrations;
use chronista_hub_server::model::Visibility;
use chronista_hub_server::presence::{Audience, ViewerContext, resolve_caller};
use chronista_hub_server::storage::{NodeRegistration, Storage, TreeReadOptions};

const ORG: &str = "usr_vspVZdfCBo2YG3DN";

async fn storage() -> Storage {
    let db = connect_test("chronista", "hub").await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    Storage::new(db)
}

fn names(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| s.to_string()).collect()
}

fn reg<'a>(
    node_id: &'a str,
    owner: Option<&'a str>,
    aliases: &'a [String],
    visibility: Visibility,
    audience: Option<&'a Audience>,
) -> NodeRegistration<'a> {
    NodeRegistration {
        node_id: Some(node_id),
        handle: node_id,
        name: node_id,
        endpoints: &[],
        owner,
        owner_aliases: aliases,
        visibility,
        audience,
    }
}

async fn node_ids(st: &Storage, viewer: &ViewerContext) -> Vec<String> {
    let mut ids: Vec<String> = st
        .list_nodes_for(viewer)
        .await
        .unwrap()
        .into_iter()
        .map(|n| n.resource.id)
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn shared_vp_node_is_listed_only_for_its_audience() -> Result<()> {
    let st = storage().await;
    let alice = resolve_caller(&st, "sub|alice").await?;
    let bob = resolve_caller(&st, "sub|bob").await?;
    let carol = resolve_caller(&st, "sub|carol").await?;
    let dave_row = st.ensure_user("sub|dave").await?;
    st.add_member(ORG, &dave_row.usr_id, "member").await?;
    let dave = resolve_caller(&st, "sub|dave").await?;
    assert!(dave.memberships.iter().any(|(org, _)| org == ORG));

    let aliases = alice.aliases();
    let users = Audience {
        users: vec![bob.usr_id.clone()],
        ..Default::default()
    };
    let machines = Audience {
        machines: names(&["nd_bob"]),
        ..Default::default()
    };
    let groups = Audience {
        groups: names(&[ORG]),
        ..Default::default()
    };
    for (id, aud) in [
        ("nd_s_users", &users),
        ("nd_s_machine", &machines),
        ("nd_s_group", &groups),
    ] {
        st.register_node_as(reg(
            id,
            Some(&alice.usr_id),
            &aliases,
            Visibility::Shared,
            Some(aud),
        ))
        .await?;
    }

    assert!(node_ids(&st, &ViewerContext::anonymous()).await.is_empty());
    assert_eq!(
        node_ids(&st, &alice.viewer(BTreeSet::new())).await,
        vec![
            "vp-node:nd_s_group",
            "vp-node:nd_s_machine",
            "vp-node:nd_s_users"
        ]
    );
    assert_eq!(
        node_ids(&st, &bob.viewer(BTreeSet::new())).await,
        vec!["vp-node:nd_s_users"]
    );
    assert_eq!(
        node_ids(&st, &bob.viewer(BTreeSet::from(["nd_bob".to_string()]))).await,
        vec!["vp-node:nd_s_machine", "vp-node:nd_s_users"],
        "a machine only counts when verified on the connection"
    );
    assert!(
        node_ids(&st, &carol.viewer(BTreeSet::new()))
            .await
            .is_empty()
    );
    assert_eq!(
        node_ids(&st, &dave.viewer(BTreeSet::new())).await,
        vec!["vp-node:nd_s_group"]
    );

    let mine = st.list_nodes_for(&alice.viewer(BTreeSet::new())).await?;
    let users_row = mine
        .iter()
        .find(|n| n.resource.id == "vp-node:nd_s_users")
        .unwrap();
    assert_eq!(users_row.audience, users, "audience is persisted");
    assert_eq!(users_row.resource.visibility, Visibility::Shared);

    let tree = st
        .get_resources_by_handle("nd_s_users", &TreeReadOptions::default())
        .await?;
    assert!(
        tree.is_empty(),
        "unauthenticated REST never sees shared vp-nodes"
    );
    Ok(())
}

#[tokio::test]
async fn legacy_sub_owned_node_is_adopted_by_the_same_person() -> Result<()> {
    let st = storage().await;
    st.register_node(
        Some("nd_legacy"),
        "legacy",
        "Legacy",
        &[],
        Some("sub|alice"),
        Visibility::Private,
    )
    .await?;
    let alice = resolve_caller(&st, "sub|alice").await?;
    let bob = resolve_caller(&st, "sub|bob").await?;
    assert_eq!(
        node_ids(&st, &alice.viewer(BTreeSet::new())).await,
        vec!["vp-node:nd_legacy"],
        "rows that stored the raw sub stay visible to their owner"
    );

    let bob_aliases = bob.aliases();
    assert!(
        st.register_node_as(reg(
            "nd_legacy",
            Some(&bob.usr_id),
            &bob_aliases,
            Visibility::Public,
            None
        ))
        .await
        .is_err()
    );
    let aliases = alice.aliases();
    st.register_node_as(reg(
        "nd_legacy",
        Some(&alice.usr_id),
        &aliases,
        Visibility::Private,
        None,
    ))
    .await?;
    assert_eq!(
        st.vp_node_owner("nd_legacy").await?,
        Some(Some(alice.usr_id.clone())),
        "re-registration rewrites the owner to usr_id"
    );
    assert_eq!(st.vp_node_owner("nd_nowhere").await?, None);

    assert_eq!(
        st.unregister_node_as(Some("nd_legacy"), None, &bob_aliases)
            .await?,
        0
    );
    assert_eq!(
        st.unregister_node_as(Some("nd_legacy"), None, &aliases)
            .await?,
        1
    );
    Ok(())
}

#[tokio::test]
async fn non_shared_registration_drops_a_stale_audience() -> Result<()> {
    let st = storage().await;
    let alice = resolve_caller(&st, "sub|alice").await?;
    let bob = resolve_caller(&st, "sub|bob").await?;
    let aliases = alice.aliases();
    let aud = Audience {
        users: vec![bob.usr_id.clone()],
        ..Default::default()
    };
    st.register_node_as(reg(
        "nd_x",
        Some(&alice.usr_id),
        &aliases,
        Visibility::Shared,
        Some(&aud),
    ))
    .await?;
    st.register_node_as(reg(
        "nd_x",
        Some(&alice.usr_id),
        &aliases,
        Visibility::Private,
        None,
    ))
    .await?;
    assert!(node_ids(&st, &bob.viewer(BTreeSet::new())).await.is_empty());
    let mine = st.list_nodes_for(&alice.viewer(BTreeSet::new())).await?;
    assert_eq!(mine[0].audience, Audience::default());
    Ok(())
}

// ---------------------------------------------------------------------------
// HTTP + SSE
// ---------------------------------------------------------------------------

mod http {
    use super::*;

    use std::sync::Arc;
    use std::time::Duration;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use base64::Engine;
    use chronista_hub_server::app::{AppState, build_router_with_presence};
    use chronista_hub_server::auth::StubVerifier;
    use chronista_hub_server::event_log::EventLog;
    use chronista_hub_server::presence::{PresenceConfig, PresenceHub};
    use chronista_hub_server::product_token::ProductTokenStore;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    pub(super) fn user_jwt(sub: &str) -> String {
        let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
        format!(
            "{}.{}.sig",
            b64(r#"{"alg":"none"}"#),
            b64(&json!({ "sub": sub }).to_string())
        )
    }

    struct Hub {
        r: axum::Router,
        st: Storage,
        presence: PresenceHub,
    }

    async fn hub_with(cfg: PresenceConfig) -> Hub {
        let st = storage().await;
        let db = st.db().clone();
        let presence = PresenceHub::new(cfg);
        let r = build_router_with_presence(
            AppState {
                storage: st.clone(),
                event_log: EventLog::new(db.clone()),
                verifier: Arc::new(StubVerifier),
                product_tokens: ProductTokenStore::new(db),
                admin_key: None,
                issuer: "https://id.creo-memories.in/".into(),
                settings: None,
                service: "chronista-hub".into(),
                version: "0.0.1".into(),
                moderation: Default::default(),
            },
            presence.clone(),
        );
        Hub { r, st, presence }
    }

    async fn hub() -> Hub {
        hub_with(PresenceConfig::default()).await
    }

    impl Hub {
        async fn call(
            &self,
            method: &str,
            uri: &str,
            sub: Option<&str>,
            body: Option<Value>,
        ) -> (StatusCode, Value) {
            let mut req = Request::builder().method(method).uri(uri);
            if let Some(s) = sub {
                req = req.header("authorization", format!("Bearer {}", user_jwt(s)));
            }
            let body = match body {
                Some(b) => {
                    req = req.header("content-type", "application/json");
                    Body::from(b.to_string())
                }
                None => Body::empty(),
            };
            let resp = self
                .r
                .clone()
                .oneshot(req.body(body).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (
                status,
                serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            )
        }

        async fn put(&self, sub: &str, body: Value) -> (StatusCode, Value) {
            self.call("PUT", "/v1/presence", Some(sub), Some(body))
                .await
        }

        async fn list(&self, sub: Option<&str>) -> Vec<Value> {
            let (status, v) = self.call("GET", "/v1/presence", sub, None).await;
            assert_eq!(status, StatusCode::OK, "{v}");
            v["presence"].as_array().cloned().unwrap_or_default()
        }

        async fn usr(&self, sub: &str) -> String {
            self.st.ensure_user(sub).await.unwrap().usr_id
        }

        async fn sse(&self, sub: Option<&str>) -> Sse {
            let mut req = Request::builder().uri("/v1/presence/events");
            if let Some(s) = sub {
                req = req.header("authorization", format!("Bearer {}", user_jwt(s)));
            }
            let resp = self
                .r
                .clone()
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            assert!(
                resp.headers()["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with("text/event-stream")
            );
            Sse {
                body: resp.into_body(),
                buf: String::new(),
            }
        }
    }

    struct Sse {
        body: Body,
        buf: String,
    }

    impl Sse {
        async fn next(&mut self) -> (String, Value) {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if let Some(end) = self.buf.find("\n\n") {
                        let block: String = self.buf.drain(..end + 2).collect();
                        let mut event = String::new();
                        let mut data = String::new();
                        for line in block.lines() {
                            if let Some(v) = line.strip_prefix("event:") {
                                event = v.trim().to_string();
                            } else if let Some(v) = line.strip_prefix("data:") {
                                data.push_str(v.trim());
                            }
                        }
                        if !event.is_empty() {
                            return (event, serde_json::from_str(&data).unwrap());
                        }
                        continue;
                    }
                    let frame = self.body.frame().await.expect("stream ended").unwrap();
                    if let Ok(bytes) = frame.into_data() {
                        self.buf.push_str(&String::from_utf8_lossy(&bytes));
                    }
                }
            })
            .await
            .expect("timed out waiting for an SSE event")
        }
    }

    #[tokio::test]
    async fn put_requires_a_user_and_returns_the_normalized_card() {
        let h = hub().await;
        let (status, _) = h
            .call(
                "PUT",
                "/v1/presence",
                None,
                Some(json!({ "kind": "human" })),
            )
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let alice = h.usr("sub|alice").await;
        let (status, card) = h
            .put(
                "sub|alice",
                json!({ "kind": "human", "summary": { "app": "vp", "statusText": "deep work" } }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{card}");
        assert_eq!(card["kind"], "human");
        assert_eq!(card["id"], alice);
        assert_eq!(card["owner"], alice);
        assert_eq!(card["visibility"], "private", "private by default");
        assert_eq!(card["liveness"], "connected");
        assert_eq!(card["summary"]["statusText"], "deep work");
        assert_eq!(
            card["audience"],
            json!({ "users": [], "machines": [], "groups": [] })
        );

        assert!(h.list(None).await.is_empty(), "anonymous sees public only");
        assert!(h.list(Some("sub|bob")).await.is_empty());
        let mine = h.list(Some("sub|alice")).await;
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0]["id"], alice);
    }

    // mem_1CiZJgGtSbVuYhRyCm7mrj: 名前はサーバーが本人の行から添える。クライアントの申告は使わない。
    #[tokio::test]
    async fn human_cards_carry_the_server_side_identity_and_follow_changes() {
        let h = hub().await;
        let public = |kind: &str| json!({ "kind": kind, "visibility": "public" });
        let (status, card) = h.put("sub|alice", public("human")).await;
        assert_eq!(status, StatusCode::OK, "{card}");
        for key in ["handle", "displayName"] {
            assert!(card.get(key).is_none(), "unset {key} is omitted: {card}");
        }

        let mut bob = h.sse(Some("sub|bob")).await;
        assert_eq!(bob.next().await.0, "snapshot");

        let steps = [
            (
                "PATCH",
                "/v1/me",
                json!({ "displayName": "Alice" }),
                json!([null, "Alice"]),
            ),
            (
                "PUT",
                "/v1/me/handle",
                json!({ "handle": "alice" }),
                json!(["alice", "Alice"]),
            ),
            (
                "PUT",
                "/v1/me/handle",
                json!({ "handle": "alice2" }),
                json!(["alice2", "Alice"]),
            ),
            (
                "PATCH",
                "/v1/me",
                json!({ "displayName": null }),
                json!(["alice2", null]),
            ),
        ];
        for (method, uri, body, want) in steps {
            let (status, v) = h.call(method, uri, Some("sub|alice"), Some(body)).await;
            assert!(status.is_success(), "{status} {v}");
            let (event, card) = bob.next().await;
            assert_eq!(event, "upserted");
            assert_eq!(json!([card["handle"], card["displayName"]]), want, "{card}");
            assert_eq!(card["id"], card["owner"], "usr_id stays the identity");
        }

        let mut machine = public("machine");
        machine["id"] = json!("nd_a");
        h.put("sub|alice", machine).await;
        let cards = h.list(None).await;
        assert_eq!(cards.len(), 2);
        for card in cards {
            if card["kind"] == "human" {
                assert_eq!(card["handle"], "alice2");
                assert!(card.get("displayName").is_none(), "{card}");
            } else {
                assert!(card.get("handle").is_none() && card.get("displayName").is_none());
            }
        }
    }

    // 行を読んだ後に改名が割り込むと、遅れた書き込みが古い名前を戻す。両者は gate の内側で行を読む。
    #[tokio::test]
    async fn upserts_and_name_changes_read_the_user_row_inside_the_identity_gate() {
        let h = hub().await;
        let alice = h.usr("sub|alice").await;
        let blocked = Duration::from_millis(150);

        let change = h.presence.identity_gate().write().await;
        let mut put = Box::pin(h.put("sub|alice", json!({ "kind": "human" })));
        assert!(tokio::time::timeout(blocked, &mut put).await.is_err());
        h.st.set_display_name(&alice, Some("New")).await.unwrap();
        h.presence
            .update_human_identity(&alice, None, Some("New".into()));
        drop(change);
        let (status, card) = put.await;
        assert_eq!(status, StatusCode::OK, "{card}");
        assert_eq!(card["displayName"], "New");

        for (method, uri, body) in [
            ("PATCH", "/v1/me", json!({ "displayName": "Newer" })),
            ("PUT", "/v1/me/handle", json!({ "handle": "alice" })),
        ] {
            let upsert = h.presence.identity_gate().read().await;
            let mut change = Box::pin(h.call(method, uri, Some("sub|alice"), Some(body)));
            assert!(
                tokio::time::timeout(blocked, &mut change).await.is_err(),
                "{method} {uri} waits for the running upsert"
            );
            drop(upsert);
            assert!(change.await.0.is_success());
        }
        let mine = h.list(Some("sub|alice")).await;
        assert_eq!(mine[0]["displayName"], "Newer");
        assert_eq!(mine[0]["handle"], "alice");
    }

    #[tokio::test]
    async fn a_client_cannot_supply_the_identity_of_a_human_card() {
        let h = hub().await;
        for key in ["handle", "displayName"] {
            let (status, v) = h
                .put(
                    "sub|alice",
                    json!({ "kind": "human", "summary": { key: "mallory" } }),
                )
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "summary.{key}: {v}");
            let (status, v) = h
                .put("sub|alice", json!({ "kind": "human", key: "mallory" }))
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{key}: {v}");
        }
    }

    #[tokio::test]
    async fn a_human_presence_describes_only_the_caller() {
        let h = hub().await;
        let bob = h.usr("sub|bob").await;
        let (status, _) = h
            .put("sub|alice", json!({ "kind": "human", "id": bob }))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = h
            .put("sub|alice", json!({ "kind": "human", "owner": bob }))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn machine_ownership_is_guarded() {
        let h = hub().await;
        let alice = h.usr("sub|alice").await;
        let machine = json!({ "kind": "machine", "id": "nd_a", "visibility": "public" });
        let (status, card) = h.put("sub|alice", machine.clone()).await;
        assert_eq!(status, StatusCode::OK, "{card}");
        assert_eq!(card["owner"], alice);

        let (status, _) = h.put("sub|bob", machine.clone()).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "another owner cannot take over"
        );
        let (status, _) = h
            .call("DELETE", "/v1/presence/machine/nd_a", Some("sub|bob"), None)
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "another owner cannot remove");

        let (status, v) = h
            .call(
                "DELETE",
                "/v1/presence/machine/nd_a",
                Some("sub|alice"),
                None,
            )
            .await;
        assert_eq!((status, v), (StatusCode::OK, json!({ "removed": true })));
        assert!(h.list(None).await.is_empty(), "explicit leave is immediate");
        let (status, v) = h
            .call(
                "DELETE",
                "/v1/presence/machine/nd_a",
                Some("sub|alice"),
                None,
            )
            .await;
        assert_eq!((status, v), (StatusCode::OK, json!({ "removed": false })));
        let (status, _) = h
            .call("DELETE", "/v1/presence/machine/nd_a", None, None)
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = h
            .call(
                "DELETE",
                "/v1/presence/planet/nd_a",
                Some("sub|alice"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let aliases = vec![alice.clone(), "sub|alice".to_string()];
        h.st.register_node_as(reg(
            "nd_reg",
            Some(&alice),
            &aliases,
            Visibility::Private,
            None,
        ))
        .await
        .unwrap();
        let (status, _) = h
            .put("sub|bob", json!({ "kind": "machine", "id": "nd_reg" }))
            .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "a node registered by someone else"
        );
        let (status, _) = h
            .put("sub|alice", json!({ "kind": "machine", "id": "nd_reg" }))
            .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = h.put("sub|alice", json!({ "kind": "machine" })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "id is required");
        let (status, _) = h
            .put(
                "sub|alice",
                json!({ "kind": "club-field", "id": "has space" }),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn an_organization_can_own_a_field_only_through_membership() {
        let h = hub().await;
        let dave = h.usr("sub|dave").await;
        h.st.add_member(ORG, &dave, "member").await.unwrap();
        let field = json!({ "kind": "club-field", "id": "fld_stage", "owner": "@anycreative", "visibility": "public" });
        let (status, card) = h.put("sub|dave", field.clone()).await;
        assert_eq!(status, StatusCode::OK, "{card}");
        assert_eq!(card["owner"], ORG);
        let (status, _) = h.put("sub|carol", field).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = h
            .call(
                "DELETE",
                "/v1/presence/club-field/fld_stage",
                Some("sub|carol"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = h
            .call(
                "DELETE",
                "/v1/presence/club-field/fld_stage",
                Some("sub|dave"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn shared_audience_resolves_handles_and_limits_who_sees() {
        let h = hub().await;
        let bob = h.usr("sub|bob").await;
        h.st.claim_handle(&bob, "bobby").await.unwrap();
        let dave = h.usr("sub|dave").await;
        h.st.add_member(ORG, &dave, "guest").await.unwrap();

        let (status, card) = h
            .put(
                "sub|alice",
                json!({
                    "kind": "human", "visibility": "shared",
                    "audience": { "users": ["@bobby"], "groups": ["anycreative"] },
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{card}");
        assert_eq!(card["audience"]["users"], json!([bob]));
        assert_eq!(card["audience"]["groups"], json!([ORG]));

        let seen_by_bob = h.list(Some("sub|bob")).await;
        assert_eq!(seen_by_bob.len(), 1);
        assert!(
            seen_by_bob[0].get("audience").is_none(),
            "audience is owner-only"
        );
        assert_eq!(
            h.list(Some("sub|dave")).await.len(),
            1,
            "any membership counts as a group"
        );
        assert!(h.list(Some("sub|carol")).await.is_empty());
        assert!(h.list(None).await.is_empty());

        for (audience, why) in [
            (json!({ "users": ["@nobody-here"] }), "unknown handle"),
            (
                json!({ "users": ["@anycreative"] }),
                "an organization is not a user",
            ),
            (
                json!({ "groups": ["@bobby"] }),
                "a user is not an organization",
            ),
            (json!({ "friends": [] }), "unknown audience field"),
        ] {
            let (status, v) = h
                .put(
                    "sub|alice",
                    json!({ "kind": "human", "visibility": "shared", "audience": audience }),
                )
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{why}: {v}");
        }
        let (status, _) = h
            .put("sub|alice", json!({ "kind": "human", "visibility": "public", "audience": { "users": ["@bobby"] } }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "audience requires shared");
    }

    #[tokio::test]
    async fn http_never_trusts_a_self_declared_node_id() {
        let h = hub().await;
        let (status, _) = h
            .put(
                "sub|alice",
                json!({ "kind": "machine", "id": "nd_a", "visibility": "shared", "audience": { "machines": ["nd_bob"] } }),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        let req = Request::builder()
            .uri("/v1/presence?node_id=nd_bob&verified_machines=nd_bob")
            .header("authorization", format!("Bearer {}", user_jwt("sub|bob")))
            .header("x-node-id", "nd_bob")
            .body(Body::empty())
            .unwrap();
        let resp = h.r.clone().oneshot(req).await.unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["presence"], json!([]));
    }

    #[tokio::test]
    async fn reads_reject_a_bad_bearer_and_a_bad_kind() {
        let h = hub().await;
        let req = Request::builder()
            .uri("/v1/presence")
            .header("authorization", "Bearer not-a-jwt")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            h.r.clone().oneshot(req).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let req = Request::builder()
            .uri("/v1/presence/events")
            .header("authorization", "Basic abc")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            h.r.clone().oneshot(req).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let (status, _) = h.call("GET", "/v1/presence?kind=planet", None, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        h.put(
            "sub|alice",
            json!({ "kind": "human", "visibility": "public" }),
        )
        .await;
        h.put(
            "sub|alice",
            json!({ "kind": "machine", "id": "nd_a", "visibility": "public" }),
        )
        .await;
        let (_, v) = h.call("GET", "/v1/presence?kind=machine", None, None).await;
        assert_eq!(v["presence"].as_array().unwrap().len(), 1);
        assert_eq!(v["presence"][0]["id"], "nd_a");
    }

    #[tokio::test]
    async fn invalid_bodies_are_400() {
        let h = hub().await;
        for body in [
            json!({ "kind": "human", "summary": { "mood": "x" } }),
            json!({ "kind": "human", "summary": { "app": "x".repeat(257) } }),
            json!({ "kind": "machine", "id": "nd_a", "summary": { "lanes": vec!["l"; 33] } }),
            json!({ "kind": "human", "visibility": "friends" }),
            json!({ "kind": "human", "colour": "red" }),
            json!({ "kind": "planet" }),
        ] {
            let (status, v) = h.put("sub|alice", body.clone()).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body} -> {v}");
        }
        let req = Request::builder()
            .method("PUT")
            .uri("/v1/presence")
            .header("authorization", format!("Bearer {}", user_jwt("sub|alice")))
            .body(Body::from("{not json"))
            .unwrap();
        assert_eq!(
            h.r.clone().oneshot(req).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }

    // Quint inv_downgrade_revokes_immediately / Lean downgrade_to_private_revokes_during_grace
    #[tokio::test]
    async fn sse_sends_a_snapshot_and_removed_on_downgrade() {
        let h = hub().await;
        let (status, _) = h
            .put("sub|alice", json!({ "kind": "machine", "id": "nd_a", "visibility": "public", "summary": { "name": "A" } }))
            .await;
        assert_eq!(status, StatusCode::OK);

        let mut carol = h.sse(Some("sub|carol")).await;
        let (event, data) = carol.next().await;
        assert_eq!(event, "snapshot");
        assert_eq!(data["presence"][0]["id"], "nd_a");

        h.put(
            "sub|alice",
            json!({ "kind": "machine", "id": "nd_a", "visibility": "private" }),
        )
        .await;
        let (event, data) = carol.next().await;
        assert_eq!(event, "removed");
        assert_eq!(
            data,
            json!({ "kind": "machine", "id": "nd_a" }),
            "no summary in removed"
        );

        h.put("sub|alice", json!({ "kind": "machine", "id": "nd_a", "visibility": "public", "summary": { "name": "B" } }))
            .await;
        let (event, data) = carol.next().await;
        assert_eq!(event, "upserted");
        assert_eq!(data["summary"]["name"], "B");

        let mut anon = h.sse(None).await;
        assert_eq!(anon.next().await.1["presence"].as_array().unwrap().len(), 1);
        h.call(
            "DELETE",
            "/v1/presence/machine/nd_a",
            Some("sub|alice"),
            None,
        )
        .await;
        assert_eq!(
            anon.next().await,
            (
                "removed".to_string(),
                json!({ "kind": "machine", "id": "nd_a" })
            )
        );
    }

    // Quint inv_no_flap_within_grace（HTTP lease の期限切れ = 不意の切断）
    #[tokio::test]
    async fn sse_reports_lease_expiry_as_grace_then_removed() {
        let h = hub_with(PresenceConfig {
            grace: Duration::from_millis(300),
            lease: Duration::from_millis(200),
        })
        .await;
        h.put(
            "sub|alice",
            json!({ "kind": "human", "visibility": "public" }),
        )
        .await;
        let mut sse = h.sse(None).await;
        assert_eq!(sse.next().await.0, "snapshot");
        let (event, data) = sse.next().await;
        assert_eq!(event, "upserted");
        assert_eq!(data["liveness"], "grace");
        assert!(data["graceUntil"].as_i64().is_some());
        let (event, _) = sse.next().await;
        assert_eq!(event, "removed");
        assert!(h.list(None).await.is_empty());
    }
}

// ---------------------------------------------------------------------------
// Unison: presence channel + nodes の shared / verified machine
// ---------------------------------------------------------------------------

mod unison_surface {
    use super::*;

    use std::sync::Arc;
    use std::time::Duration;

    use chronista_hub_server::auth::StubVerifier;
    use chronista_hub_server::config::UnisonCert;
    use chronista_hub_server::presence::{PresenceConfig, PresenceHub};
    use chronista_hub_server::unison_server::spawn_unison_with_presence;
    use serde_json::{Value, json};
    use tokio::time::timeout;
    use unison::ProtocolClient;
    use unison::ServerHandle;
    use unison::network::channel::UnisonChannel;

    const WAIT: Duration = Duration::from_secs(5);

    async fn spawn(cfg: PresenceConfig) -> Result<(ServerHandle, String, Storage)> {
        spawn_with(PresenceHub::new(cfg)).await
    }

    async fn spawn_with(presence: PresenceHub) -> Result<(ServerHandle, String, Storage)> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let st = storage().await;
        let handle = spawn_unison_with_presence(
            "[::1]:0",
            UnisonCert::Dev,
            None,
            Arc::new(StubVerifier),
            false,
            st.clone(),
            presence,
        )
        .await?;
        let local = handle.local_addr();
        Ok((handle, format!("[{}]:{}", local.ip(), local.port()), st))
    }

    async fn client(addr: &str, sub: Option<&str>) -> Result<ProtocolClient> {
        let c = ProtocolClient::insecure_localhost()?;
        match sub {
            Some(s) => {
                c.connect_with_credential(addr, super::http::user_jwt(s).as_bytes())
                    .await?
            }
            None => c.connect(addr).await?,
        }
        Ok(c)
    }

    async fn req(ch: &UnisonChannel, method: &str, body: Value) -> Result<Value> {
        Ok(ch.request(method, &body).await?)
    }

    async fn list(ch: &UnisonChannel) -> Result<Vec<Value>> {
        let v = req(ch, "List", json!({})).await?;
        Ok(v["presence"].as_array().cloned().unwrap_or_default())
    }

    async fn discover_ids(ch: &UnisonChannel) -> Result<Vec<String>> {
        let v = req(ch, "Discover", json!({})).await?;
        let mut ids: Vec<String> = v["nodes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|n| n["node_id"].as_str().map(str::to_string))
            .collect();
        ids.sort();
        Ok(ids)
    }

    async fn eventually<F, Fut>(mut f: F) -> Result<()>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<bool>>,
    {
        timeout(WAIT, async {
            loop {
                if f().await? {
                    return Ok::<(), anyhow::Error>(());
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await?
    }

    #[tokio::test]
    async fn presence_channel_upsert_list_and_leave() -> Result<()> {
        let (handle, addr, st) = spawn(PresenceConfig::default()).await?;
        let alice_id = st.ensure_user("sub|alice").await?.usr_id;
        let alice = client(&addr, Some("sub|alice")).await?;
        let a: UnisonChannel = alice.open_channel("presence").await?;
        let card = req(
            &a,
            "Upsert",
            json!({ "kind": "human", "visibility": "public", "summary": { "app": "vp" } }),
        )
        .await?;
        assert_eq!(card["id"], alice_id, "{card}");
        assert_eq!(card["liveness"], "connected");

        let bob = client(&addr, Some("sub|bob")).await?;
        let b: UnisonChannel = bob.open_channel("presence").await?;
        assert_eq!(list(&b).await?.len(), 1);
        let anon = client(&addr, None).await?;
        let n: UnisonChannel = anon.open_channel("presence").await?;
        assert_eq!(list(&n).await?.len(), 1, "anonymous sees public cards");
        let denied = req(&n, "Upsert", json!({ "kind": "human" })).await?;
        assert!(denied["error"].is_string(), "upsert needs a user: {denied}");

        let other = req(&b, "Upsert", json!({ "kind": "human", "id": alice_id })).await?;
        assert!(
            other["error"].is_string(),
            "bob cannot describe alice: {other}"
        );
        let left = req(&b, "Leave", json!({ "kind": "human", "id": alice_id })).await?;
        assert!(left["error"].is_string(), "bob cannot remove alice: {left}");

        let left = req(&a, "Leave", json!({ "kind": "human" })).await?;
        assert_eq!(left, json!({ "removed": true }));
        assert!(list(&b).await?.is_empty(), "leave is immediate");
        let unknown = req(&a, "Teleport", json!({})).await?;
        assert!(unknown["error"].is_string());

        for c in [&alice, &bob, &anon] {
            c.disconnect().await?;
        }
        handle.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn subscribe_pushes_upserted_and_removed_on_downgrade() -> Result<()> {
        let (handle, addr, _st) = spawn(PresenceConfig::default()).await?;
        let alice = client(&addr, Some("sub|alice")).await?;
        let a: UnisonChannel = alice.open_channel("presence").await?;
        req(
            &a,
            "Upsert",
            json!({ "kind": "machine", "id": "nd_a", "visibility": "public" }),
        )
        .await?;

        let carol = client(&addr, Some("sub|carol")).await?;
        let c: UnisonChannel = carol.open_channel("presence").await?;
        let snap = req(&c, "Subscribe", json!({ "kind": "machine" })).await?;
        assert_eq!(snap["event"], "snapshot");
        assert_eq!(snap["presence"][0]["id"], "nd_a");

        req(&a, "Upsert", json!({ "kind": "machine", "id": "nd_a", "visibility": "public", "summary": { "activeLanes": 3 } })).await?;
        let ev = timeout(WAIT, c.recv()).await??;
        assert_eq!(ev.method, "upserted");
        assert_eq!(ev.payload_as_value()?["summary"]["activeLanes"], 3);

        req(
            &a,
            "Upsert",
            json!({ "kind": "machine", "id": "nd_a", "visibility": "private" }),
        )
        .await?;
        let ev = timeout(WAIT, c.recv()).await??;
        assert_eq!(ev.method, "removed");
        assert_eq!(
            ev.payload_as_value()?,
            json!({ "kind": "machine", "id": "nd_a" })
        );

        assert!(
            list(&c).await?.is_empty(),
            "requests still work while subscribed"
        );
        alice.disconnect().await?;
        carol.disconnect().await?;
        handle.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn account_changes_reach_presence_subscribers() -> Result<()> {
        let (handle, addr, _st) = spawn(PresenceConfig::default()).await?;
        let alice = client(&addr, Some("sub|alice")).await?;
        let a: UnisonChannel = alice.open_channel("presence").await?;
        let account: UnisonChannel = alice.open_channel("account").await?;
        let card = req(
            &a,
            "Upsert",
            json!({ "kind": "human", "visibility": "public" }),
        )
        .await?;
        assert!(card.get("handle").is_none() && card.get("displayName").is_none());

        let bob = client(&addr, Some("sub|bob")).await?;
        let b: UnisonChannel = bob.open_channel("presence").await?;
        req(&b, "Subscribe", json!({ "kind": "human" })).await?;

        for (method, body, want) in [
            (
                "UpdateDisplayName",
                json!({ "display_name": "Alice" }),
                json!([null, "Alice"]),
            ),
            (
                "ClaimInitialHandle",
                json!({ "handle": "alice" }),
                json!(["alice", "Alice"]),
            ),
            (
                "ChangeHandle",
                json!({ "handle": "alice2" }),
                json!(["alice2", "Alice"]),
            ),
        ] {
            let me = req(&account, method, body).await?;
            assert!(me.get("error").is_none(), "{method}: {me}");
            let ev = timeout(WAIT, b.recv()).await??;
            assert_eq!(ev.method, "upserted", "{method}");
            let card = ev.payload_as_value()?;
            assert_eq!(json!([card["handle"], card["displayName"]]), want, "{card}");
        }

        let listed = list(&b).await?;
        assert_eq!(listed[0]["handle"], "alice2");
        assert_eq!(listed[0]["displayName"], "Alice");
        let snap = req(&b, "Subscribe", json!({ "kind": "human" })).await?;
        assert_eq!(snap["presence"], json!(listed));

        alice.disconnect().await?;
        bob.disconnect().await?;
        handle.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn unison_upserts_and_name_changes_use_the_identity_gate() -> Result<()> {
        let hub = PresenceHub::new(PresenceConfig::default());
        let (handle, addr, st) = spawn_with(hub.clone()).await?;
        let alice_id = st.ensure_user("sub|alice").await?.usr_id;
        let alice = client(&addr, Some("sub|alice")).await?;
        let a: UnisonChannel = alice.open_channel("presence").await?;
        let account: UnisonChannel = alice.open_channel("account").await?;
        let blocked = Duration::from_millis(150);

        let change = hub.identity_gate().write().await;
        let mut upsert = Box::pin(req(&a, "Upsert", json!({ "kind": "human" })));
        assert!(timeout(blocked, &mut upsert).await.is_err());
        assert!(
            timeout(WAIT, req(&account, "GetMe", json!({})))
                .await?
                .is_ok(),
            "reads do not wait"
        );
        st.set_display_name(&alice_id, Some("New")).await?;
        drop(change);
        assert_eq!(upsert.await?["displayName"], "New");

        for (method, body) in [
            ("UpdateDisplayName", json!({ "display_name": "Newer" })),
            ("ClaimInitialHandle", json!({ "handle": "alice" })),
            ("ChangeHandle", json!({ "handle": "alice2" })),
        ] {
            let running = hub.identity_gate().read().await;
            let mut change = Box::pin(req(&account, method, body));
            assert!(
                timeout(blocked, &mut change).await.is_err(),
                "{method} waits for the running upsert"
            );
            drop(running);
            let me = change.await?;
            assert!(me.get("error").is_none(), "{method}: {me}");
        }
        let card = &list(&a).await?[0];
        assert_eq!(card["handle"], "alice2");
        assert_eq!(card["displayName"], "Newer");

        alice.disconnect().await?;
        handle.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn closing_without_leave_enters_grace_then_expires() -> Result<()> {
        let (handle, addr, _st) = spawn(PresenceConfig {
            grace: Duration::from_millis(400),
            lease: Duration::from_secs(60),
        })
        .await?;
        let bob = client(&addr, Some("sub|bob")).await?;
        let b: UnisonChannel = bob.open_channel("presence").await?;

        let alice = client(&addr, Some("sub|alice")).await?;
        let a: UnisonChannel = alice.open_channel("presence").await?;
        req(
            &a,
            "Upsert",
            json!({ "kind": "machine", "id": "nd_a", "visibility": "public" }),
        )
        .await?;
        assert_eq!(list(&b).await?[0]["liveness"], "connected");

        alice.disconnect().await?;
        eventually(|| async {
            Ok(list(&b)
                .await?
                .first()
                .is_some_and(|c| c["liveness"] == "grace"))
        })
        .await?;
        eventually(|| async { Ok(list(&b).await?.is_empty()) }).await?;
        bob.disconnect().await?;
        handle.shutdown().await?;
        Ok(())
    }

    // Quint inv_no_unverified_machine_spoof / Lean naive_claimed_machines_leak_shared
    #[tokio::test]
    async fn shared_node_reaches_only_verified_machines() -> Result<()> {
        let (handle, addr, _st) = spawn(PresenceConfig::default()).await?;

        let bob = client(&addr, Some("sub|bob")).await?;
        let bob_nodes: UnisonChannel = bob.open_channel("nodes").await?;
        let r = req(
            &bob_nodes,
            "Register",
            json!({ "node_id": "nd_bob", "handle": "bob-node" }),
        )
        .await?;
        assert_eq!(r["visibility"], "private", "{r}");

        let alice = client(&addr, Some("sub|alice")).await?;
        let alice_nodes: UnisonChannel = alice.open_channel("nodes").await?;
        let r = req(
            &alice_nodes,
            "Register",
            json!({
                "node_id": "nd_alice", "handle": "alice-node", "name": "Alice",
                "endpoints": ["[::1]:1"], "visibility": "shared", "audience": { "machines": ["nd_bob"] },
            }),
        )
        .await?;
        assert_eq!(r["visibility"], "shared", "{r}");
        assert_eq!(r["audience"]["machines"], json!(["nd_bob"]));

        assert_eq!(discover_ids(&bob_nodes).await?, vec!["nd_alice", "nd_bob"]);
        let mine: Value = req(&alice_nodes, "Discover", json!({})).await?;
        let own = mine["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["node_id"] == "nd_alice")
            .unwrap();
        assert_eq!(
            own["audience"]["machines"],
            json!(["nd_bob"]),
            "owner sees the audience"
        );
        let seen_by_bob: Value = req(&bob_nodes, "Discover", json!({})).await?;
        let theirs = seen_by_bob["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["node_id"] == "nd_alice")
            .unwrap();
        assert!(theirs.get("audience").is_none(), "audience is owner-only");

        let carol = client(&addr, Some("sub|carol")).await?;
        let carol_nodes: UnisonChannel = carol.open_channel("nodes").await?;
        let spoof = req(
            &carol_nodes,
            "Register",
            json!({ "node_id": "nd_bob", "handle": "fake" }),
        )
        .await?;
        assert!(
            spoof["error"].is_string(),
            "carol cannot claim bob's node: {spoof}"
        );
        assert!(
            discover_ids(&carol_nodes).await?.is_empty(),
            "a failed claim verifies nothing"
        );

        let bob_presence: UnisonChannel = bob.open_channel("presence").await?;
        let cards = list(&bob_presence).await?;
        let machine = cards
            .iter()
            .find(|c| c["id"] == "nd_alice")
            .expect("machine card reflected");
        assert_eq!(machine["kind"], "machine");
        assert_eq!(machine["summary"]["name"], "Alice");
        let carol_presence: UnisonChannel = carol.open_channel("presence").await?;
        assert!(
            list(&carol_presence)
                .await?
                .iter()
                .all(|c| c["id"] != "nd_alice")
        );

        let anon = client(&addr, None).await?;
        let anon_nodes: UnisonChannel = anon.open_channel("nodes").await?;
        assert!(discover_ids(&anon_nodes).await?.is_empty());

        for c in [&alice, &bob, &carol, &anon] {
            c.disconnect().await?;
        }
        handle.shutdown().await?;
        Ok(())
    }

    // RelayRegistry は即時（物理）、PresenceHub は猶予（気配）。Unregister は両方即時。
    #[tokio::test]
    async fn disconnect_drops_relay_at_once_but_presence_keeps_grace() -> Result<()> {
        let (handle, addr, _st) = spawn(PresenceConfig::default()).await?;
        let observer = client(&addr, Some("sub|alice")).await?;
        let obs_nodes: UnisonChannel = observer.open_channel("nodes").await?;
        let obs_presence: UnisonChannel = observer.open_channel("presence").await?;

        let node = client(&addr, Some("sub|alice")).await?;
        let nodes: UnisonChannel = node.open_channel("nodes").await?;
        req(
            &nodes,
            "Register",
            json!({ "node_id": "nd_a", "handle": "a", "visibility": "public" }),
        )
        .await?;
        let connected = |v: &Value| {
            v["nodes"].as_array().and_then(|a| {
                a.iter()
                    .find(|n| n["node_id"] == "nd_a")
                    .map(|n| n["connected"].clone())
            })
        };
        assert_eq!(
            connected(&req(&obs_nodes, "Discover", json!({})).await?),
            Some(json!(true))
        );

        node.disconnect().await?;
        eventually(|| async {
            Ok(connected(&req(&obs_nodes, "Discover", json!({})).await?) == Some(json!(false)))
        })
        .await?;
        let cards = list(&obs_presence).await?;
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0]["liveness"], "grace", "presence stays within grace");

        let r = req(&obs_nodes, "Unregister", json!({ "node_id": "nd_a" })).await?;
        assert_eq!(r["removed"], 1);
        assert!(
            list(&obs_presence).await?.is_empty(),
            "unregister removes presence at once"
        );

        observer.disconnect().await?;
        handle.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn register_validates_shared_audience() -> Result<()> {
        let (handle, addr, _st) = spawn(PresenceConfig::default()).await?;
        let anon = client(&addr, None).await?;
        let anon_nodes: UnisonChannel = anon.open_channel("nodes").await?;
        let r = req(
            &anon_nodes,
            "Register",
            json!({ "node_id": "nd_x", "handle": "x", "visibility": "shared" }),
        )
        .await?;
        assert!(
            r["error"].is_string(),
            "shared needs an authenticated owner: {r}"
        );

        let alice = client(&addr, Some("sub|alice")).await?;
        let nodes: UnisonChannel = alice.open_channel("nodes").await?;
        for (body, why) in [
            (
                json!({ "node_id": "nd_y", "handle": "y", "visibility": "public", "audience": { "machines": ["nd_z"] } }),
                "audience needs shared",
            ),
            (
                json!({ "node_id": "nd_y", "handle": "y", "visibility": "shared", "audience": { "users": ["@nobody-here"] } }),
                "unknown handle",
            ),
            (
                json!({ "node_id": "nd_y", "handle": "y", "visibility": "shared", "audience": { "pets": [] } }),
                "unknown field",
            ),
        ] {
            let r = req(&nodes, "Register", body).await?;
            assert!(r["error"].is_string(), "{why}: {r}");
        }
        anon.disconnect().await?;
        alice.disconnect().await?;
        handle.shutdown().await?;
        Ok(())
    }
}
