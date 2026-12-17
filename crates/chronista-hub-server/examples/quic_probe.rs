// REST health では QUIC 経路死を検知できないため、publish port へ実接続する。
// 経路の handshake だけを測るため証明書検証を省き、認証 channel は開かない。

use anyhow::{Result, anyhow};
use std::time::Duration;
use unison::ProtocolClient;
use unison::network::{QuicClient, TrustAnchors};

#[tokio::main]
async fn main() {
    // aws-lc-rs と ring の共存で rustls 自動検出が panic するため、club-unison 既定（耐量子優先）と同じ aws-lc-rs を明示する。
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .ok();

    let addr = std::env::var("HUB_ADDR").unwrap_or_else(|_| "localhost:12879".into());
    let timeout_secs = std::env::var("PROBE_TIMEOUT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    // 一過性の瞬断で restart を誘発しないよう、全 retry が失敗してから exit 1 にする。
    let retries = std::env::var("PROBE_RETRIES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3u32);

    match probe(&addr, timeout_secs, retries).await {
        Ok(()) => {
            println!("QUIC probe OK: {addr}");
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("QUIC probe FAILED after {retries} attempts: {addr}: {e}");
            std::process::exit(1);
        }
    }
}

async fn probe(addr: &str, timeout_secs: u64, retries: u32) -> Result<()> {
    let mut last_err = anyhow!("no attempt made");
    for attempt in 0..retries.max(1) {
        match try_connect(addr, timeout_secs).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                if attempt + 1 < retries {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }
    Err(last_err)
}

async fn try_connect(addr: &str, timeout_secs: u64) -> Result<()> {
    let quic = QuicClient::builder()
        .trust_anchors(TrustAnchors::SkipVerification)
        .build()?;
    let client = ProtocolClient::new(quic);

    tokio::time::timeout(Duration::from_secs(timeout_secs), client.connect(addr))
        .await
        .map_err(|_| anyhow!("connect timed out after {timeout_secs}s"))??;

    // 切断の失敗は既に観測した handshake の成否を変えない。
    client.disconnect().await.ok();
    Ok(())
}
