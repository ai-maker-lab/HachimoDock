//! Framed requests and streaming replies on the owned child's private pipes.
//! Never log a frame, retry an operation or share a queue across launches.
use super::{revisions::Revisions, Bootstrap};
use base64::{engine::general_purpose::STANDARD, Engine};
use hachimi_agent::Kind;
use hyper::body::Bytes;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Read, Write},
    process::{ChildStdin, ChildStdout},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{sync_channel, SyncSender},
        Arc, Mutex,
    },
    thread,
};
use tokio::sync::{mpsc, watch, OwnedSemaphorePermit, Semaphore};

const LINE: usize = 1024 * 1024;
const BYTE_BUDGET: usize = LINE * 8;
type Payload = (Vec<u8>, OwnedSemaphorePermit);

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Incoming {
    Ready,
    Head {
        id: u64,
        status: u16,
        headers: HashMap<String, Value>,
    },
    Data {
        id: u64,
        body: String,
    },
    End {
        id: u64,
    },
    Abort {
        id: u64,
    },
    Revision {
        kind: Kind,
        #[serde(default)]
        keys: Vec<String>,
    },
    Log {
        id: u64,
        request: Value,
    },
}

pub(super) enum Reply {
    Head(u16, HashMap<String, Value>),
    Data(Bytes, OwnedSemaphorePermit),
    End,
}

pub(super) struct Exchange {
    pub(super) auth: Bootstrap,
    pub(super) ready: AtomicBool,
    pub(super) revisions: Revisions,
    closed: watch::Sender<bool>,
    next: AtomicU64,
    replies: Mutex<HashMap<u64, mpsc::Sender<Reply>>>,
    input: SyncSender<Payload>,
    input_budget: Arc<Semaphore>,
    output_budget: Arc<Semaphore>,
    requests: Arc<Semaphore>,
    health: Arc<Semaphore>,
}

pub(super) struct Pending {
    pub(super) replies: mpsc::Receiver<Reply>,
    exchange: Arc<Exchange>,
    id: u64,
    _permit: OwnedSemaphorePermit,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.exchange.cancel(self.id);
    }
}

fn encode(frame: &Value) -> Option<Vec<u8>> {
    let mut bytes = serde_json::to_vec(frame).ok()?;
    if bytes.len() >= LINE {
        return None;
    }
    bytes.push(b'\n');
    Some(bytes)
}

impl Exchange {
    fn new(auth: Bootstrap, input: SyncSender<Payload>) -> Self {
        Self {
            auth,
            ready: AtomicBool::new(false),
            revisions: Revisions::new(),
            closed: watch::channel(false).0,
            next: AtomicU64::new(1),
            replies: Mutex::new(HashMap::new()),
            input,
            input_budget: Arc::new(Semaphore::new(BYTE_BUDGET)),
            output_budget: Arc::new(Semaphore::new(BYTE_BUDGET)),
            // A burst of streams must not make the two readiness probes fail
            // and trigger replacement of an otherwise healthy adapter.
            requests: Arc::new(Semaphore::new(46)),
            health: Arc::new(Semaphore::new(2)),
        }
    }

    pub(super) fn subscribe(&self) -> watch::Receiver<bool> {
        self.closed.subscribe()
    }

    pub(super) fn shutdown(&self) {
        if self.closed.send_replace(true) {
            return;
        }
        self.ready.store(false, Ordering::Release);
        self.revisions.stop();
        self.replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        // Wake the blocked writer. A full queue already has work to wake it.
        let _ = self.send(json!({}));
    }

    pub(super) fn active(&self) -> bool {
        self.ready.load(Ordering::Acquire) && !*self.closed.borrow()
    }

    fn send(&self, frame: Value) -> Option<()> {
        let bytes = encode(&frame)?;
        let permit = self
            .input_budget
            .clone()
            .try_acquire_many_owned(bytes.len() as u32)
            .ok()?;
        self.input.try_send((bytes, permit)).ok()
    }

    pub(super) fn dispatch(self: &Arc<Self>, mut frame: Value) -> Option<Pending> {
        let probe = frame["method"] == "GET"
            && matches!(
                (frame["service"].as_str(), frame["url"].as_str()),
                (Some("hook"), Some("/state")) | (Some("bus"), Some("/agent/health"))
            );
        let slots = if probe { &self.health } else { &self.requests };
        let permit = slots.clone().try_acquire_owned().ok()?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        frame["id"] = json!(id);
        let (tx, rx) = mpsc::channel(128);
        let mut replies = self.replies.lock().ok()?;
        if !self.active() {
            return None;
        }
        replies.insert(id, tx);
        if self.send(frame).is_none() {
            replies.remove(&id);
            return None;
        }
        Some(Pending {
            replies: rx,
            exchange: self.clone(),
            id,
            _permit: permit,
        })
    }

    fn cancel(&self, id: u64) {
        let removed = self
            .replies
            .lock()
            .is_ok_and(|mut map| map.remove(&id).is_some());
        if removed && self.send(json!({"type":"cancel","id":id})).is_none() {
            // A blocked pipe must not leave abandoned injections running.
            self.shutdown();
        }
    }

    fn forward(&self, id: u64, part: Reply) {
        let Ok(mut map) = self.replies.lock() else {
            return;
        };
        if matches!(part, Reply::End) {
            if let Some(sender) = map.remove(&id) {
                let _ = sender.try_send(part);
            }
        } else if map
            .get(&id)
            .is_some_and(|sender| sender.try_send(part).is_err())
        {
            drop(map);
            self.cancel(id);
        }
    }

    fn log_reply(&self, id: u64, response: Value) {
        if self
            .send(json!({"type":"log","id":id,"response":response}))
            .is_none()
        {
            let _ = self.send(json!({"type":"log","id":id,"response":null}));
        }
    }

    fn log_worker(self: &Arc<Self>) -> Option<SyncSender<(u64, Value)>> {
        let (tx, rx) = sync_channel::<(u64, Value)>(8);
        let owner = self.clone();
        thread::Builder::new()
            .name("agent-log-reader".into())
            .spawn(move || {
                let mut worker = crate::bridge_log_worker::Worker::default();
                while let Ok((id, request)) = rx.recv() {
                    if *owner.closed.borrow() {
                        break;
                    }
                    owner.log_reply(id, worker.handle(request));
                }
            })
            .ok()?;
        Some(tx)
    }

    fn read(self: &Arc<Self>, output: impl Read) -> Option<()> {
        let mut reader = BufReader::new(output);
        let mut line = Vec::new();
        let mut logs = None;
        loop {
            line.clear();
            let count = (&mut reader)
                .take(LINE as u64)
                .read_until(b'\n', &mut line)
                .ok()?;
            if count == 0 || line.last() != Some(&b'\n') || *self.closed.borrow() {
                return None;
            }
            match serde_json::from_slice(&line).ok()? {
                Incoming::Ready => self.ready.store(true, Ordering::Release),
                Incoming::Revision { kind, keys } => self.revisions.publish(kind, keys),
                Incoming::Head {
                    id,
                    status,
                    headers,
                } => self.forward(id, Reply::Head(status, headers)),
                Incoming::End { id } => self.forward(id, Reply::End),
                Incoming::Abort { id } => {
                    self.replies.lock().ok()?.remove(&id);
                }
                Incoming::Data { id, body } => {
                    let data = STANDARD.decode(body).ok()?;
                    if data.len() > 48 * 1024 {
                        return None;
                    }
                    match self
                        .output_budget
                        .clone()
                        .try_acquire_many_owned(data.len() as u32)
                    {
                        Ok(permit) => self.forward(id, Reply::Data(data.into(), permit)),
                        Err(_) => self.cancel(id),
                    }
                }
                Incoming::Log { id, request } => {
                    let queue = logs.get_or_insert_with(|| self.log_worker());
                    if !queue
                        .as_ref()
                        .is_some_and(|s| s.try_send((id, request)).is_ok())
                    {
                        self.log_reply(id, Value::Null);
                    }
                }
            }
        }
    }

    pub(super) fn start(
        auth: Bootstrap,
        mut input: ChildStdin,
        output: ChildStdout,
    ) -> io::Result<Arc<Self>> {
        serde_json::to_writer(&mut input, &auth)?;
        input.write_all(b"\n")?;
        let (tx, rx) = sync_channel::<Payload>(96);
        let owner = Arc::new(Self::new(auth, tx));
        let reader = owner.clone();
        thread::Builder::new()
            .name("agent-replies".into())
            .spawn(move || {
                reader.read(output);
                reader.shutdown();
            })?;
        let writer = owner.clone();
        if let Err(e) = thread::Builder::new()
            .name("agent-requests".into())
            .spawn(move || {
                while let Ok((bytes, _permit)) = rx.recv() {
                    if *writer.closed.borrow() || input.write_all(&bytes).is_err() {
                        break;
                    }
                }
                writer.shutdown();
            })
        {
            owner.shutdown();
            return Err(e);
        }
        Ok(owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_stream_capacity_preserves_two_health_probes_and_a_hard_limit() {
        let (tx, _rx) = sync_channel(100);
        let ex = Arc::new(Exchange::new(
            crate::bridge_capability::managed::fresh().unwrap(),
            tx,
        ));
        ex.ready.store(true, Ordering::Release);
        let streams: Vec<_> = (0..46).map(|_| ex.dispatch(json!({})).unwrap()).collect();
        assert!(ex
            .dispatch(json!({"service":"hook","method":"POST","url":"/state"}))
            .is_none());
        let probe = json!({"service":"hook","method":"GET","url":"/state"});
        let first = ex.dispatch(probe.clone()).unwrap();
        let second = ex
            .dispatch(json!({"service":"bus","method":"GET","url":"/agent/health"}))
            .unwrap();
        assert!(ex.dispatch(probe.clone()).is_none());
        drop((streams, first, second));
        assert!(ex.dispatch(probe).is_some());
        assert!(ex.dispatch(json!({})).is_some());
    }

    #[test]
    fn cancellation_releases_slot_and_late_replies_are_not_replayed() {
        let (tx, rx) = sync_channel(8);
        let ex = Arc::new(Exchange::new(
            crate::bridge_capability::managed::fresh().unwrap(),
            tx,
        ));
        ex.ready.store(true, Ordering::Release);
        let pending = ex.dispatch(json!({"type":"request"})).unwrap();
        let first = pending.id;
        drop(pending);
        let frames: Vec<Value> = rx
            .try_iter()
            .map(|(b, _)| serde_json::from_slice(&b).unwrap())
            .collect();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1], json!({"type":"cancel","id":first}));
        let mut second = ex.dispatch(json!({})).unwrap();
        ex.forward(first, Reply::End);
        assert!(second.replies.try_recv().is_err());
        ex.shutdown();
        assert!(ex.dispatch(json!({})).is_none());
    }

    #[test]
    fn pipe_rejects_truncated_and_oversized_records_before_dispatch() {
        for line in [br#"{"type":"ready"}"#.to_vec(), vec![b' '; LINE + 1]] {
            let (tx, _) = sync_channel(2);
            let ex = Arc::new(Exchange::new(
                crate::bridge_capability::managed::fresh().unwrap(),
                tx,
            ));
            let mut bytes = io::Cursor::new(line);
            ex.read(&mut bytes);
            assert!(!ex.active());
            assert!(bytes.position() <= LINE as u64);
        }
    }
}
