//! Keep the physical tty drained while protocol dispatch is busy.
use std::{
    collections::VecDeque,
    io::{self, Read},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const MAX_PENDING_BYTES: usize = 256 * 1024;
const WAIT: Duration = Duration::from_millis(40);

#[derive(Default)]
struct Pending {
    bytes: VecDeque<u8>,
    end: Option<io::Result<()>>,
    stats: RxStats,
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Pending>,
    ready: Condvar,
    closed: AtomicBool,
}

pub(super) struct ReceiveBuffer {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

// Counts cover all physical reads between parser observations. Serial
// read-ahead and unrelated messages mean these are not PCM byte counts.
#[derive(Default)]
pub(super) struct RxStats {
    pub reads: usize,
    pub bytes: usize,
    pub largest: usize,
    pub peak: usize,
}

pub(super) struct RxMonitor(Arc<Shared>);
impl RxMonitor {
    pub(super) fn take(&self) -> RxStats {
        let mut pending = self.0.pending.lock().unwrap();
        std::mem::take(&mut pending.stats)
    }
}

impl ReceiveBuffer {
    pub(super) fn monitor(&self) -> RxMonitor {
        RxMonitor(self.shared.clone())
    }

    pub(super) fn start(
        mut source: impl Read + Send + 'static,
        cancel: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        // Allocate once before accepting the link. A full tty burst should not
        // trigger a resize under the lock shared with the protocol reader.
        let shared = Arc::new(Shared {
            pending: Mutex::new(Pending {
                bytes: VecDeque::with_capacity(MAX_PENDING_BYTES),
                end: None,
                stats: RxStats::default(),
            }),
            ..Shared::default()
        });
        let input = shared.clone();
        let worker = thread::Builder::new()
            .name("p4-serial-physical-rx".into())
            .spawn(move || {
                // An auto-connection can originate from a background worker.
                // A 4 Mbaud bridge has no backpressure while this thread is
                // descheduled. Only the physical drain gets interactive-work
                // QoS, never callbacks, JSON parsing, or the rest of the app.
                #[cfg(target_os = "macos")]
                {
                    // SAFETY: sets a public QoS class on this worker only.
                    // A rejected scheduling hint leaves normal I/O intact.
                    let _ = unsafe {
                        libc::pthread_set_qos_class_self_np(
                            libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0,
                        )
                    };
                }
                let mut block = [0; 8192];
                let end = loop {
                    if input.closed.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
                        break Ok(());
                    }
                    match source.read(&mut block) {
                        Ok(0) => break Ok(()),
                        Ok(n) => {
                            let mut pending = input.pending.lock().unwrap();
                            if n > MAX_PENDING_BYTES - pending.bytes.len() {
                                break Err(io::Error::new(
                                    io::ErrorKind::InvalidData,
                                    "serial receive backlog exceeded",
                                ));
                            }
                            pending.bytes.extend(&block[..n]);
                            pending.stats.reads = pending.stats.reads.saturating_add(1);
                            pending.stats.bytes = pending.stats.bytes.saturating_add(n);
                            pending.stats.largest = pending.stats.largest.max(n);
                            pending.stats.peak = pending.stats.peak.max(pending.bytes.len());
                            input.ready.notify_one();
                        }
                        // EINTR consumed no bytes. Retry a transient signal
                        // immediately instead of sleeping through a USB burst.
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => match super::serial_read_recovery_delay(&e) {
                            Some(delay) => {
                                if !delay.is_zero() {
                                    thread::sleep(delay);
                                }
                            }
                            None => break Err(e),
                        },
                    }
                };
                // Publish EOF only after closing this generation's OS handle.
                drop(source);
                input.pending.lock().unwrap().end = Some(end);
                input.ready.notify_one();
            })?;
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }
}

impl Read for ReceiveBuffer {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let pending = self.shared.pending.lock().unwrap();
        let (mut pending, _) = self
            .shared
            .ready
            .wait_timeout_while(pending, WAIT, |state| {
                state.bytes.is_empty() && state.end.is_none()
            })
            .unwrap();
        let n = out.len().min(pending.bytes.len());
        if n != 0 {
            let (first, second) = pending.bytes.as_slices();
            let split = first.len().min(n);
            out[..split].copy_from_slice(&first[..split]);
            out[split..n].copy_from_slice(&second[..n - split]);
            pending.bytes.drain(..n);
            return Ok(n);
        }
        match pending.end.take() {
            Some(end) => end.map(|()| 0),
            None => Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

impl Drop for ReceiveBuffer {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drains_before_the_parser_starts_and_preserves_byte_order() {
        let data: Vec<_> = (0..96_000).map(|n| (n % 251) as u8).collect();
        let mut rx = ReceiveBuffer::start(
            io::Cursor::new(data.clone()),
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        rx.worker.take().unwrap().join().unwrap();
        let mut actual = Vec::new();
        rx.read_to_end(&mut actual).unwrap();
        assert_eq!(actual, data);
        let monitor = rx.monitor();
        let counts = monitor.take();
        assert_eq!((counts.reads, counts.bytes, counts.largest, counts.peak), (12, 96_000, 8192, 96_000));
        assert_eq!(monitor.take().bytes, 0);
    }

    #[test]
    fn backlog_overflow_terminates_instead_of_skipping_bytes() {
        let data = vec![b'a'; MAX_PENDING_BYTES + 8192];
        let mut rx =
            ReceiveBuffer::start(io::Cursor::new(data), Arc::new(AtomicBool::new(false))).unwrap();
        rx.worker.take().unwrap().join().unwrap();
        let mut actual = Vec::new();
        let error = rx.read_to_end(&mut actual).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(actual.len(), MAX_PENDING_BYTES);
    }
}
