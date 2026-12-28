mod common;
use common::connect_test;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use base64::Engine;
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::db::run_pending_migrations;
use chronista_hub_server::storage::Storage;
use chronista_hub_server::unison_server::spawn_unison;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::timeout;
use unison::ProtocolClient;
use unison::ServerHandle;
use unison::network::channel::UnisonChannel;

const WAIT: Duration = Duration::from_secs(5);

async fn spawn_hub() -> Result<(ServerHandle, String)> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_test("chronista", "hub").await?;
    run_pending_migrations(
        &db,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let handle = spawn_unison(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        Storage::new(db),
    )
    .await?;
    let local = handle.local_addr();
    let addr = format!("[{}]:{}", local.ip(), local.port());
    Ok((handle, addr))
}

// relay の from は認証済みで Register した node_id に限るため、全員が同じ持ち主としてつなぐ。
async fn connect(client: &ProtocolClient, addr: &str) -> Result<()> {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    let jwt = format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(r#"{"sub":"sub|owner"}"#)
    );
    client.connect_with_credential(addr, jwt.as_bytes()).await?;
    Ok(())
}

async fn register(client: &ProtocolClient, node_id: &str) -> Result<UnisonChannel> {
    let nodes = client.open_channel("nodes").await?;
    let reply: Value = nodes
        .request(
            "Register",
            &json!({ "node_id": node_id, "handle": node_id }),
        )
        .await?;
    assert!(reply.get("error").is_none(), "{reply}");
    Ok(nodes)
}

fn payload(msg: &unison::network::ProtocolMessage) -> Value {
    msg.payload_as_value().unwrap_or_default()
}

#[tokio::test]
async fn relay_forwards_frames_to_registered_target_in_order() -> Result<()> {
    const N: i64 = 50;
    let (handle, addr) = spawn_hub().await?;

    let (tx, mut rx) = mpsc::unbounded_channel::<(String, Value)>();
    let target = ProtocolClient::insecure_localhost()?;
    target
        .register_server_channel("relay", move |stream| {
            let tx = tx.clone();
            async move {
                while let Ok(msg) = stream.recv_frame().await {
                    let _ = tx.send((msg.method.clone(), payload(&msg)));
                }
                Ok(())
            }
        })
        .await;
    connect(&target, &addr).await?;
    let nodes: UnisonChannel = target.open_channel("nodes").await?;
    let _: Value = nodes
        .request(
            "Register",
            &json!({ "node_id": "nd_target", "handle": "relay-target", "name": "T", "endpoints": [] }),
        )
        .await?;

    let source = ProtocolClient::insecure_localhost()?;
    connect(&source, &addr).await?;
    let _source_nodes = register(&source, "nd_source").await?;
    let relay: UnisonChannel = source.open_channel("relay").await?;
    relay
        .send_event("open", &json!({ "to": "nd_target", "from": "nd_source" }))
        .await?;
    let status = timeout(WAIT, relay.recv()).await??;
    assert_eq!(
        payload(&status)["status"],
        "established",
        "registry に居る target へは stream が確立するべき: {:?}",
        payload(&status)
    );

    let (method, open) = timeout(WAIT, rx.recv()).await?.expect("target stream");
    assert_eq!(method, "open");
    assert_eq!(open["from"], "nd_source");

    for i in 0..N {
        relay.send_event("msg", &json!({ "seq": i })).await?;
    }
    let mut got = Vec::new();
    for _ in 0..N {
        let (_, v) = timeout(WAIT, rx.recv()).await?.expect("frame");
        got.push(v["seq"].as_i64().unwrap_or(-1));
    }
    assert_eq!(
        got,
        (0..N).collect::<Vec<_>>(),
        "relay は同順・全件で forward するべき"
    );

    relay.close().await?;
    nodes.close().await?;
    source.disconnect().await?;
    target.disconnect().await?;
    handle.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn relay_reports_offline_for_unregistered_target() -> Result<()> {
    let (handle, addr) = spawn_hub().await?;

    let source = ProtocolClient::insecure_localhost()?;
    connect(&source, &addr).await?;
    let _source_nodes = register(&source, "nd_source").await?;
    let relay: UnisonChannel = source.open_channel("relay").await?;
    relay
        .send_event("open", &json!({ "to": "nd_nobody", "from": "nd_source" }))
        .await?;
    let status = timeout(WAIT, relay.recv()).await??;
    assert_eq!(payload(&status)["status"], "offline");
    assert_eq!(payload(&status)["detail"], "nd_nobody");

    source.disconnect().await?;
    handle.shutdown().await?;
    Ok(())
}

// mem_1Chp8p1abRhBbok2oXtJFH
#[tokio::test]
async fn stale_connection_close_preserves_reconnected_node_in_registry() -> Result<()> {
    let (handle, addr) = spawn_hub().await?;

    let target_old = ProtocolClient::insecure_localhost()?;
    connect(&target_old, &addr).await?;
    let nodes_old: UnisonChannel = target_old.open_channel("nodes").await?;
    for (id, h) in [
        ("nd_target", "relay-target"),
        ("nd_old_sentinel", "old-sentinel"),
    ] {
        let _: Value = nodes_old
            .request(
                "Register",
                &json!({ "node_id": id, "handle": h, "name": h, "endpoints": [] }),
            )
            .await?;
    }

    let (tx_new, mut rx_new) = mpsc::unbounded_channel::<(String, Value)>();
    let target_new = ProtocolClient::insecure_localhost()?;
    target_new
        .register_server_channel("relay", move |stream| {
            let tx = tx_new.clone();
            async move {
                while let Ok(msg) = stream.recv_frame().await {
                    let _ = tx.send((msg.method.clone(), payload(&msg)));
                }
                Ok(())
            }
        })
        .await;
    connect(&target_new, &addr).await?;
    let nodes_new: UnisonChannel = target_new.open_channel("nodes").await?;
    let _: Value = nodes_new
        .request(
            "Register",
            &json!({ "node_id": "nd_target", "handle": "relay-target", "name": "T2", "endpoints": [] }),
        )
        .await?;

    nodes_old.close().await?;
    target_old.disconnect().await?;

    let observer = ProtocolClient::insecure_localhost()?;
    connect(&observer, &addr).await?;
    let observer_nodes = register(&observer, "nd_observer").await?;

    let find_connected = |reply: &Value, id: &str| -> Option<bool> {
        reply["nodes"]
            .as_array()?
            .iter()
            .find(|n| n["node_id"] == id)
            .and_then(|n| n["connected"].as_bool())
    };

    timeout(WAIT, async {
        loop {
            let disc: Value = observer_nodes.request("Discover", &json!({})).await?;
            if find_connected(&disc, "nd_old_sentinel") == Some(false) {
                assert_eq!(
                    find_connected(&disc, "nd_target"),
                    Some(true),
                    "旧接続の遅延クローズで再接続済みの nd_target が道連れ削除されてはならない"
                );
                return Ok::<(), anyhow::Error>(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await??;

    let relay: UnisonChannel = observer.open_channel("relay").await?;
    relay
        .send_event("open", &json!({ "to": "nd_target", "from": "nd_observer" }))
        .await?;
    let status = timeout(WAIT, relay.recv()).await??;
    assert_eq!(payload(&status)["status"], "established");

    let (method, open) = timeout(WAIT, rx_new.recv())
        .await?
        .expect("new target stream");
    assert_eq!(method, "open");
    assert_eq!(open["from"], "nd_observer");

    relay.close().await?;
    nodes_new.close().await?;
    target_new.disconnect().await?;

    timeout(WAIT, async {
        loop {
            let disc: Value = observer_nodes.request("Discover", &json!({})).await?;
            if find_connected(&disc, "nd_target") == Some(false) {
                return Ok::<(), anyhow::Error>(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await??;

    observer_nodes.close().await?;
    observer.disconnect().await?;
    handle.shutdown().await?;
    Ok(())
}
