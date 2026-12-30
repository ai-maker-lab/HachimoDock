//! A single in-memory journal serves both native delivery and compatible
//! HTTP long polls. The direct delivery path never serializes a token or
//! re-enters the HTTP server.
use hachimi_agent::{Journal, Kind, Window};
use serde_json::{json, Value};
use std::{
    sync::{Condvar, Mutex},
    time::Duration,
};
use tokio::sync::{watch, Semaphore};

const MAX_WAIT: Duration = Duration::from_secs(15);

struct State {
    history: Journal,
    stopped: bool,
}

pub(super) struct Revisions {
    state: Mutex<State>,
    native: Condvar,
    change: watch::Sender<u64>,
    waiters: Semaphore,
}

impl Revisions {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(State {
                history: Journal::default(),
                stopped: false,
            }),
            native: Condvar::new(),
            change: watch::channel(0).0,
            waiters: Semaphore::new(8),
        }
    }

    pub(super) fn publish(&self, kind: Kind, keys: Vec<String>) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.stopped {
            state.history.publish(kind, keys);
            self.change.send_replace(state.history.revision());
            self.native.notify_all();
        }
    }

    pub(super) fn stop(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.stopped = true;
        self.change.send_replace(state.history.revision());
        self.native.notify_all();
    }

    pub(super) fn native_window(&self, after: Option<u64>) -> Option<Window> {
        let state = self.state.lock().ok()?;
        let (state, _) = self
            .native
            .wait_timeout_while(state, MAX_WAIT, |s| {
                !s.stopped && Some(s.history.revision()) == after
            })
            .ok()?;
        (!state.stopped).then(|| state.history.window(after))
    }

    pub(super) async fn http_window(&self, after: Option<u64>, keys: bool) -> Result<Value, u16> {
        let mut change = self.change.subscribe();
        let current = *change.borrow_and_update();
        if after == Some(current) {
            let _permit = self.waiters.try_acquire().map_err(|_| 429u16)?;
            if self.state.lock().map_err(|_| 503u16)?.stopped {
                return Err(503);
            }
            let _ = tokio::time::timeout(MAX_WAIT, change.changed()).await;
        }
        let state = self.state.lock().map_err(|_| 503u16)?;
        if state.stopped {
            return Err(503);
        }
        Ok(if keys {
            json!(state.history.window(after))
        } else {
            json!({"revision":state.history.revision()})
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn concurrent_native_and_http_readers_share_the_same_change() {
        let rev = Arc::new(Revisions::new());
        let native = rev.clone();
        let worker = std::thread::spawn(move || native.native_window(Some(0)));
        let http = rev.clone();
        let pending = tokio::spawn(async move { http.http_window(Some(0), true).await });
        tokio::task::yield_now().await;
        rev.publish(Kind::Speech, vec!["codex".into()]);
        let expected = json!({"revision":1, "changes":[{"kind":"speech","keys":["codex"]}]});
        assert_eq!(pending.await.unwrap().unwrap(), expected);
        assert_eq!(json!(worker.join().unwrap().unwrap()), expected);
        assert_eq!(
            rev.http_window(None, false).await.unwrap(),
            json!({"revision":1})
        );
        rev.stop();
        assert!(rev.native_window(Some(1)).is_none());
        assert_eq!(rev.http_window(Some(1), true).await, Err(503));
    }

    #[tokio::test]
    async fn a_full_long_poll_queue_does_not_block_catch_up_or_shutdown() {
        let revisions = Arc::new(Revisions::new());
        let mut readers = Vec::new();
        for _ in 0..8 {
            let r = revisions.clone();
            readers.push(tokio::spawn(
                async move { r.http_window(Some(0), true).await },
            ));
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            while revisions.waiters.available_permits() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(revisions.http_window(Some(0), true).await, Err(429));
        assert_eq!(
            revisions.http_window(None, false).await,
            Ok(json!({"revision":0}))
        );
        revisions.stop();
        for reader in readers {
            assert_eq!(reader.await.unwrap(), Err(503));
        }
        assert_eq!(revisions.waiters.available_permits(), 8);
    }
}
