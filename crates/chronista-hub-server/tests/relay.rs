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

async fn connect_as(client: &ProtocolClient, addr: &str, sub: &str) -> Result<()> {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    let jwt = format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    );
    client.connect_with_credential(addr, jwt.as_bytes()).await?;
    Ok(())
}

#[tokio::test]
async fn relay_rejects_open_received_after_account_deletion() -> Result<()> {
    let (handle, addr) = spawn_hub().await?;

    let target = ProtocolClient::insecure_localhost()?;
    connect_as(&target, &addr, "sub|relay-open-target").await?;
    let target_nodes = target.open_channel("nodes").await?;
    let reply: Value = target_nodes
        .request(
            "Register",
            &json!({
                "node_id": "nd_open_target",
                "handle": "relay-open-target",
                "visibility": "public"
            }),
        )
        .await?;
    assert!(reply.get("error").is_none(), "{reply}");

    let source = ProtocolClient::insecure_localhost()?;
    connect_as(&source, &addr, "sub|relay-open-source").await?;
    let _source_nodes = register(&source, "nd_open_source").await?;
    // Open the relay stream BEFORE deletion so handle_relay's initial auth check passes.
    let relay = source.open_channel("relay").await?;
    let account = source.open_channel("account").await?;
    let del: Value = account.request("DeleteAccount", &json!({})).await?;
    assert_eq!(del["deleted"], true, "{del}");

    relay
        .send_event(
            "open",
            &json!({ "to": "nd_open_target", "from": "nd_open_source" }),
        )
        .await?;
    let status = timeout(WAIT, relay.recv()).await??;
    assert_eq!(
        payload(&status)["status"],
        "error",
        "{:?}",
        payload(&status)
    );
    assert_eq!(
        payload(&status)["detail"],
        "unauthorized",
        "{:?}",
        payload(&status)
    );

    relay.close().await?;
    target_nodes.close().await?;
    source.disconnect().await?;
    target.disconnect().await?;
    handle.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn relay_stops_forwarding_after_account_deletion() -> Result<()> {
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
    connect_as(&target, &addr, "sub|relay-live-target").await?;
    let target_nodes = target.open_channel("nodes").await?;
    let reply: Value = target_nodes
        .request(
            "Register",
            &json!({
                "node_id": "nd_live_target",
                "handle": "relay-live-target",
                "visibility": "public"
            }),
        )
        .await?;
    assert!(reply.get("error").is_none(), "{reply}");

    let source = ProtocolClient::insecure_localhost()?;
    connect_as(&source, &addr, "sub|relay-live-source").await?;
    let _source_nodes = register(&source, "nd_live_source").await?;
    let relay = source.open_channel("relay").await?;
    relay
        .send_event(
            "open",
            &json!({ "to": "nd_live_target", "from": "nd_live_source" }),
        )
        .await?;
    let status = timeout(WAIT, relay.recv()).await??;
    assert_eq!(
        payload(&status)["status"],
        "established",
        "{:?}",
        payload(&status)
    );
    let (method, open) = timeout(WAIT, rx.recv()).await?.expect("open frame");
    assert_eq!(method, "open");
    assert_eq!(open["from"], "nd_live_source");

    // Pre-delete frame arrives normally.
    relay.send_event("msg", &json!({ "seq": 1 })).await?;
    let (_, pre) = timeout(WAIT, rx.recv()).await?.expect("pre-delete frame");
    assert_eq!(pre["seq"], 1);

    // Delete source account; established relay must stop forwarding subsequent frames.
    let account = source.open_channel("account").await?;
    let del: Value = account.request("DeleteAccount", &json!({})).await?;
    assert_eq!(del["deleted"], true, "{del}");

    // Give the version watch wake-up a brief moment, then try sending a post-delete frame.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = relay.send_event("msg", &json!({ "seq": 2 })).await;
    assert!(
        timeout(Duration::from_millis(300), rx.recv())
            .await
            .is_err(),
        "post-delete frame must not be forwarded over an established relay"
    );

    target_nodes.close().await?;
    source.disconnect().await?;
    target.disconnect().await?;
    handle.shutdown().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_preserves_large_frames_during_concurrent_hub_version_bumps() -> Result<()> {
    use chronista_hub_server::presence::PresenceHub;
    use chronista_hub_server::unison_server::spawn_unison_with_presence;
    use std::sync::atomic::{AtomicBool, Ordering};

    const FRAME_COUNT: usize = 20;
    const PAYLOAD_LEN: usize = 256 * 1024;

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_test("chronista", "hub").await?;
    run_pending_migrations(
        &db,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let hub = PresenceHub::default();
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        Storage::new(db),
        hub.clone(),
    )
    .await?;
    let local = server.local_addr();
    let addr = format!("[{}]:{}", local.ip(), local.port());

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
    connect_as(&target, &addr, "sub|relay-burst-target").await?;
    let target_nodes = target.open_channel("nodes").await?;
    let reply: Value = target_nodes
        .request(
            "Register",
            &json!({
                "node_id": "nd_burst_target",
                "handle": "relay-burst-target",
                "visibility": "public"
            }),
        )
        .await?;
    assert!(reply.get("error").is_none(), "{reply}");

    let source = ProtocolClient::insecure_localhost()?;
    connect_as(&source, &addr, "sub|relay-burst-source").await?;
    let _source_nodes = register(&source, "nd_burst_source").await?;
    let relay = source.open_channel("relay").await?;
    relay
        .send_event(
            "open",
            &json!({ "to": "nd_burst_target", "from": "nd_burst_source" }),
        )
        .await?;
    let status = timeout(WAIT, relay.recv()).await??;
    assert_eq!(payload(&status)["status"], "established");
    let (method, _) = timeout(WAIT, rx.recv()).await?.expect("open frame");
    assert_eq!(method, "open");

    let stop = Arc::new(AtomicBool::new(false));
    let stop_bump = Arc::clone(&stop);
    let hub_bump = hub.clone();
    let bumper = std::thread::spawn(move || {
        let mut n = 0usize;
        while !stop_bump.load(Ordering::Relaxed) {
            hub_bump.bump_memberships();
            n += 1;
            if n.is_multiple_of(64) {
                std::thread::yield_now();
            }
        }
        n
    });

    let blob = "x".repeat(PAYLOAD_LEN);
    let send_task = tokio::spawn(async move {
        for seq in 0..FRAME_COUNT {
            relay
                .send_event("msg", &json!({ "seq": seq, "blob": blob }))
                .await?;
        }
        Ok::<unison::network::channel::UnisonChannel, anyhow::Error>(relay)
    });

    let mut received = Vec::with_capacity(FRAME_COUNT);
    let recv_res = async {
        for expected_seq in 0..FRAME_COUNT {
            let (_, v) = timeout(Duration::from_secs(10), rx.recv())
                .await
                .map_err(|_| anyhow::anyhow!("timed out waiting for frame {expected_seq}"))?
                .ok_or_else(|| anyhow::anyhow!("relay stream closed at frame {expected_seq}"))?;
            let seq = v["seq"].as_u64().unwrap_or(u64::MAX) as usize;
            let len = v["blob"].as_str().map(str::len).unwrap_or(0);
            assert_eq!(seq, expected_seq, "frame order corrupted");
            assert_eq!(len, PAYLOAD_LEN, "frame payload truncated/corrupted");
            received.push(seq);
        }
        Ok::<(), anyhow::Error>(())
    }
    .await;

    stop.store(true, Ordering::Relaxed);
    let bumps = bumper.join().expect("bumper thread panicked");
    let relay = send_task.await??;
    let _ = bumps;
    recv_res?;
    assert_eq!(received, (0..FRAME_COUNT).collect::<Vec<_>>());

    relay.close().await?;
    target_nodes.close().await?;
    source.disconnect().await?;
    target.disconnect().await?;
    server.shutdown().await?;
    Ok(())
}
