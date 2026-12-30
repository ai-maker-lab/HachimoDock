//! Keep macOS driver open/close on a per-port worker. The claim survives the
//! handshake and both descriptors, including any time spent in close(2).

use std::collections::{hash_map::Entry, HashMap};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

// Only a successful handoff gets a short same-port grace period. An open
// that is still inside the driver must never trigger a second open attempt.
static CLAIMS: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
pub(super) const HANDLE_BUSY: &str = "previous serial handles still in use";

struct Claim(String);

// The callout and dial-in names point at the same macOS driver.
pub(crate) fn port_key(port: &str) -> String {
    port.strip_prefix("/dev/tty.")
        .map(|name| format!("/dev/cu.{name}"))
        .unwrap_or_else(|| port.to_owned())
}

impl Claim {
    fn acquire(port: &str) -> Result<Self, String> {
        let key = port_key(port);
        let mut claims = CLAIMS
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| "serial open guard unavailable")?;
        match claims.entry(key.clone()) {
            Entry::Vacant(slot) => {
                slot.insert(false);
                Ok(Self(key))
            }
            Entry::Occupied(slot) if *slot.get() => Err(HANDLE_BUSY.into()),
            Entry::Occupied(_) => {
                Err("serial open timed out after earlier attempt, still waiting for driver".into())
            }
        }
    }

    fn handed_off(&self) {
        if let Some(mut claims) = CLAIMS.get().and_then(|claims| claims.lock().ok()) {
            if let Some(live) = claims.get_mut(&self.0) {
                *live = true;
            }
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(mut claims) = CLAIMS.get().and_then(|claims| claims.lock().ok()) {
            claims.remove(&self.0);
        }
    }
}

pub(crate) struct Pending<T: Send + 'static> {
    handles: Option<T>,
    recycle: Option<mpsc::Sender<Box<dyn Send>>>,
}

impl<T: Send + 'static> Pending<T> {
    pub(crate) fn direct(handles: T) -> Self {
        Self {
            handles: Some(handles),
            recycle: None,
        }
    }

    pub(crate) fn handles(&mut self) -> &mut T {
        self.handles.as_mut().expect("probe owns its handles")
    }

    pub(crate) fn accept(mut self) -> T {
        debug_assert!(self.recycle.is_none(), "cannot detach a managed driver");
        self.handles.take().expect("probe owns its handles")
    }

    #[cfg(any(target_os = "macos", test))]
    pub(super) fn sibling(&self, handles: T) -> Self {
        Self {
            handles: Some(handles),
            recycle: self.recycle.clone(),
        }
    }
}

#[cfg(any(target_os = "macos", test))]
impl<T: Send + 'static> Pending<(T, T)> {
    // Each half may be released independently, on any thread. No extra fd.
    pub(super) fn split(mut self) -> (Pending<T>, Pending<T>) {
        let (writer, reader) = self.handles.take().expect("probe owns its handles");
        let writer = Pending {
            handles: Some(writer),
            recycle: self.recycle.take(),
        };
        let reader = writer.sibling(reader);
        (writer, reader)
    }
}

impl<T: Send + 'static> std::ops::Deref for Pending<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.handles.as_ref().expect("probe owns its handles")
    }
}

impl<T: Send + 'static> Drop for Pending<T> {
    fn drop(&mut self) {
        if let (Some(handles), Some(tx)) = (self.handles.take(), self.recycle.take()) {
            // Unbounded so returning the second half never waits for the first
            // close. Only this port's handles can ever enter the channel.
            let _ = tx.send(Box::new(handles));
        }
    }
}

#[cfg(any(not(windows), test))]
pub(crate) fn open<T: Send + 'static>(
    port: &str,
    timeout: Duration,
    isolate_close: bool,
    open_driver: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Pending<T>, String> {
    let claim = Claim::acquire(port)?;
    // A rendezvous keeps a late successful open on the worker after timeout.
    let (tx, rx) = mpsc::sync_channel(0);
    std::thread::Builder::new()
        .name("pet-serial-open".into())
        .spawn(move || {
            match open_driver() {
                Ok(handles) if isolate_close => {
                    // On macOS a TTYPort destructor can block in close(2) even
                    // with finite read/write timeouts. Keep the per-port claim
                    // until *both* handles finish closing. Never retain a
                    // manager or a global lock while the kernel owns this work.
                    let (return_tx, return_rx) = mpsc::channel();
                    let pending = Pending {
                        handles: Some(handles),
                        recycle: Some(return_tx),
                    };
                    // A timed-out caller returns both handles through Drop here.
                    if tx.send(Ok(pending)).is_ok() {
                        claim.handed_off();
                    }
                    for handle in return_rx {
                        drop(handle);
                    }
                    drop(claim);
                }
                result => {
                    let _claim = claim;
                    let _ = tx.send(result.map(Pending::direct));
                }
            }
        })
        .map_err(|_| "could not start serial open helper")?;
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(format!(
            "open of {port} timed out after {}s (device may be wedged, re-plug USB)",
            timeout.as_secs()
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("serial open helper failed".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const WAIT: Duration = Duration::from_secs(2);

    struct BlockClose {
        started: mpsc::Sender<std::thread::ThreadId>,
        release: mpsc::Receiver<()>,
    }

    impl Drop for BlockClose {
        fn drop(&mut self) {
            let _ = self.started.send(std::thread::current().id());
            let _ = self.release.recv_timeout(WAIT * 2);
        }
    }

    fn assert_released(port: &str) {
        let end = Instant::now() + WAIT;
        while Claim::acquire(port).is_err() {
            assert!(Instant::now() < end, "port claim was not released");
            std::thread::yield_now();
        }
    }

    #[test]
    fn failed_probe_returns_while_driver_closes_and_only_blocks_its_own_port() {
        let (started, worker) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (returned, done) = mpsc::channel();
        let port = "/dev/cu.probe-blocked";
        let scan = std::thread::spawn(move || {
            let pending = open(port, WAIT, true, move || {
                Ok((
                    (),
                    BlockClose {
                        started,
                        release: gate,
                    },
                ))
            })
            .unwrap();
            drop(pending);
            returned.send(std::thread::current().id()).unwrap();
        });
        let closing = worker.recv_timeout(WAIT).unwrap();
        let scanner = done
            .recv_timeout(WAIT)
            .expect("failed probe waited for close");
        assert_ne!(closing, scanner);
        for alias in [port, "/dev/tty.probe-blocked"] {
            assert!(open::<()>(alias, WAIT, true, || panic!("reopened a closing port")).is_err());
        }
        let other = open("/dev/cu.probe-other", WAIT, true, || Ok(17)).unwrap();
        assert_eq!(*other, 17);
        release.send(()).unwrap();
        scan.join().unwrap();
        assert_released(port);
    }

    #[test]
    fn verified_pair_keeps_claim_until_both_driver_closes_finish_off_thread() {
        let port = "/dev/cu.probe-accepted";
        let (started, closing) = mpsc::channel();
        let (release_writer, writer_gate) = mpsc::channel();
        let (release_reader, reader_gate) = mpsc::channel();
        let pending = open(port, WAIT, true, move || {
            Ok((
                (
                    vec![1],
                    BlockClose {
                        started: started.clone(),
                        release: writer_gate,
                    },
                ),
                (
                    vec![2],
                    BlockClose {
                        started,
                        release: reader_gate,
                    },
                ),
            ))
        })
        .unwrap();
        let mut probe = Pending::direct(pending.split());
        probe.handles().0.handles().0.push(3);
        let (writer, reader) = probe.accept();
        assert_eq!(writer.0, [1, 3]);
        assert_eq!(reader.0, [2]);
        assert!(closing.try_recv().is_err());
        assert!(Claim::acquire(port).is_err());

        let (tx, rx) = mpsc::channel();
        let owner = std::thread::spawn(move || {
            drop(writer);
            drop(reader);
            tx.send(std::thread::current().id()).unwrap();
        });
        let worker = closing.recv_timeout(WAIT).unwrap();
        assert_ne!(
            worker,
            rx.recv_timeout(WAIT).expect("owner waited for close")
        );
        owner.join().unwrap();
        assert_eq!(
            Claim::acquire("/dev/tty.probe-accepted").err().as_deref(),
            Some(HANDLE_BUSY)
        );
        let other = open("/dev/cu.probe-independent", WAIT, true, || Ok(())).unwrap();
        drop(other);
        assert_released("/dev/cu.probe-independent");
        release_writer.send(()).unwrap();
        assert_eq!(closing.recv_timeout(WAIT).unwrap(), worker);
        assert!(Claim::acquire(port).is_err());
        release_reader.send(()).unwrap();
        assert_released(port);
        assert!(closing.try_recv().is_err());
    }

    #[test]
    fn timed_out_open_keeps_its_claim_until_late_handles_are_closed() {
        let port = "/dev/cu.probe-late";
        let (opened, wait) = mpsc::channel();
        let (started, worker) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let result = open(port, Duration::from_millis(10), true, move || {
            wait.recv_timeout(WAIT).unwrap();
            Ok(BlockClose {
                started,
                release: gate,
            })
        });
        assert!(matches!(result, Err(ref e) if e.contains("timed out")));
        assert!(Claim::acquire(port).is_err_and(|e| e.contains("timed out")));
        opened.send(()).unwrap();
        assert_ne!(
            worker.recv_timeout(WAIT).unwrap(),
            std::thread::current().id()
        );
        assert!(Claim::acquire(port).is_err());
        release.send(()).unwrap();
        assert_released(port);
    }
}
