use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::event_log::EventLog;
use crate::model::{EventKind, StoredEvent};
use crate::storage::Storage;

// 失敗を繰り返す event で処理を塞がないよう、上限後は dead-letter にする。
const MAX_RETRIES: i64 = 5;

pub async fn apply_event(event: &StoredEvent, storage: &Storage) -> anyhow::Result<()> {
    anyhow::ensure!(
        event.publisher_checked,
        "accepted before publisher checks existed; refusing to apply"
    );
    match event.envelope.kind {
        EventKind::ResourceCreated | EventKind::ResourceUpdated => {
            storage.upsert_resource(&event.envelope.resource).await
        }
        EventKind::ResourceDeleted => storage.delete_resource(&event.envelope.resource).await,
    }
}

pub async fn tick(log: &EventLog, storage: &Storage, batch: usize) -> (usize, usize) {
    let pending = match log.unprocessed(Some(batch)).await {
        Ok(p) => p,
        Err(err) => {
            tracing::error!(error = %err, "consumer: unprocessed poll failed");
            if crate::db::is_unavailable(&err) {
                storage.db().kick();
            }
            return (0, 1);
        }
    };
    let mut processed = 0;
    let mut errors = 0;
    for ev in pending {
        match apply_event(&ev, storage).await {
            Ok(()) => match log.mark_processed(&ev.envelope.event_id).await {
                Ok(()) => processed += 1,
                Err(err) => {
                    tracing::error!(event_id = %ev.envelope.event_id, error = %err, "consumer: mark_processed failed");
                    errors += 1;
                }
            },
            Err(err) => {
                tracing::error!(event_id = %ev.envelope.event_id, error = %err, "consumer: apply failed");
                if let Err(e) = log
                    .record_failure(&ev.envelope.event_id, &err.to_string(), MAX_RETRIES)
                    .await
                {
                    tracing::error!(event_id = %ev.envelope.event_id, error = %e, "consumer: record_failure failed");
                }
                errors += 1;
            }
        }
    }
    (processed, errors)
}

pub struct ConsumerHandle {
    stop: watch::Sender<bool>,
    join: JoinHandle<()>,
}

impl ConsumerHandle {
    pub async fn stop(self) {
        let _ = self.stop.send(true);
        let _ = self.join.await;
    }
}

pub fn spawn_consumer(log: EventLog, storage: Storage, interval_ms: u64) -> ConsumerHandle {
    let (stop, mut rx) = watch::channel(false);
    let join = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(interval_ms));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    let _ = tick(&log, &storage, 100).await;
                }
                _ = rx.changed() => {
                    if *rx.borrow() {
                        break;
                    }
                }
            }
        }
    });
    ConsumerHandle { stop, join }
}
