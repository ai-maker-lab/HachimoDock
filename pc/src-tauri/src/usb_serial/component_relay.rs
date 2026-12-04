//! Per-physical-reader opaque TLS transport. Only the board terminates TLS.
//! Each exchange has one sequence number; a missing receipt closes the stream.
use super::UsbSerialManager;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};

const CHUNK: usize = 1024;
const STREAMS: usize = 3;

struct Stream {
    tx: Option<SyncSender<(u32, Vec<u8>)>>,
    worker: std::thread::JoinHandle<()>,
    closed: Arc<AtomicBool>,
}
impl Stream {
    fn close(&mut self) {
        self.closed.store(true, Ordering::Release);
        self.tx.take();
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Default)]
pub(super) struct Relay {
    last_id: u32,
    recent: u64,
    streams: HashMap<u32, Stream>,
}

fn endpoints(host: &str, port: u16, deadline: Instant) -> Option<Vec<SocketAddr>> {
    if !matches!(port, 443 | 8883)
        || host.len() > 95
        || !host.contains('.')
        || !host.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
    {
        return None;
    }
    let addresses = crate::media_dns::relay_addresses(host, port, deadline).ok()?;
    if addresses
        .iter()
        .any(|a| !crate::pc_fetch::public_ip(a.ip()))
    {
        return None;
    }
    Some(addresses)
}

fn decode(raw: &str) -> Option<Vec<u8>> {
    if raw.len() > CHUNK * 2 || raw.len() % 2 != 0 {
        return None;
    }
    raw.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let nibble = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                _ => None,
            };
            Some(nibble(pair[0])? << 4 | nibble(pair[1])?)
        })
        .collect()
}

fn exchange(socket: &mut TcpStream, bytes: &[u8]) -> io::Result<String> {
    socket.write_all(bytes)?;
    let mut buf = [0; CHUNK];
    let n = match socket.read(&mut buf) {
        Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
        Ok(n) => n,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) =>
        {
            0
        }
        Err(e) => return Err(e),
    };
    let digits = b"0123456789abcdef";
    let mut encoded = String::with_capacity(n * 2);
    for b in &buf[..n] {
        encoded.push(digits[(b >> 4) as usize] as char);
        encoded.push(digits[(b & 15) as usize] as char);
    }
    Ok(encoded)
}

impl Relay {
    fn new_id(&mut self, id: u32) -> bool {
        if id > self.last_id {
            self.recent = self.recent.checked_shl(id - self.last_id).unwrap_or(0);
            self.last_id = id;
        }
        let Some(bit) = 1u64.checked_shl(self.last_id - id) else {
            return false;
        };
        if self.recent & bit != 0 {
            return false;
        }
        self.recent |= bit;
        true
    }

    pub(super) fn receive(
        &mut self,
        manager: &UsbSerialManager,
        board: String,
        connection: u64,
        canceled: Arc<AtomicBool>,
        nonce: &str,
        p: &Value,
    ) {
        let number = |name: &str| p[name].as_u64().and_then(|n| u32::try_from(n).ok());
        let (Some(id), Some(seq)) = (number("id"), number("seq")) else {
            return;
        };
        if id == 0 || p["session"].as_str() != Some(nonce) {
            return;
        }
        match p["op"].as_str() {
            Some("open") if seq == 0 && self.new_id(id) => {
                self.streams
                    .retain(|_, stream| !stream.worker.is_finished());
                if self.streams.len() >= STREAMS {
                    return;
                }
                let Some(host) = p["host"]
                    .as_str()
                    .filter(|s| s.len() <= 95)
                    .map(str::to_owned)
                else {
                    return;
                };
                let Some(port) = number("port").and_then(|n| u16::try_from(n).ok()) else {
                    return;
                };
                let (tx, rx) = sync_channel::<(u32, Vec<u8>)>(1);

                let manager = manager.clone();
                let nonce = nonce.to_owned();
                let closed = Arc::new(AtomicBool::new(false));
                let retired = closed.clone();
                let worker = std::thread::spawn(move || {
                    let reply = |seq, data: Option<String>| {
                        if retired.load(Ordering::Acquire) || canceled.load(Ordering::Acquire) {
                            return false;
                        }
                        manager
                            .send_inner(
                                "component/net-reply",
                                &json!({"session":nonce,"id":id,
                            "seq":seq,"ok":data.is_some(),"data":data}),
                                true,
                                Some(&board),
                                Some(connection),
                                None,
                            )
                            .is_ok()
                    };
                    let deadline = Instant::now() + Duration::from_secs(4);
                    let socket = endpoints(&host, port, deadline).and_then(|addresses| {
                        let count = addresses.len();
                        for (index, addr) in addresses.into_iter().enumerate() {
                            if retired.load(Ordering::Acquire) || canceled.load(Ordering::Acquire) {
                                break;
                            }
                            let remaining = deadline.checked_duration_since(Instant::now())?;
                            let timeout = remaining / (count - index) as u32;
                            if let Ok(socket) = TcpStream::connect_timeout(&addr, timeout) {
                                return Some(socket);
                            }
                        }
                        None
                    });
                    let Some(mut socket) = socket else {
                        reply(0, None);
                        return;
                    };
                    if socket
                        .set_read_timeout(Some(Duration::from_millis(12)))
                        .is_err()
                        || socket
                            .set_write_timeout(Some(Duration::from_secs(2)))
                            .is_err()
                    {
                        reply(0, None);
                        return;
                    }
                    if !reply(0, Some(String::new())) {
                        return;
                    }
                    let mut expected = 1;
                    while let Ok((seq, bytes)) = rx.recv_timeout(Duration::from_secs(8)) {
                        if seq != expected
                            || retired.load(Ordering::Acquire)
                            || canceled.load(Ordering::Acquire)
                        {
                            reply(seq, None);
                            break;
                        }
                        let data = exchange(&mut socket, &bytes).ok();
                        let ok = data.is_some();
                        if !reply(seq, data) || !ok || seq == u32::MAX {
                            break;
                        }
                        expected += 1;
                    }
                });
                self.streams.insert(
                    id,
                    Stream {
                        tx: Some(tx),
                        worker,
                        closed,
                    },
                );
            }
            Some("exchange") if seq > 0 => {
                if let Some(stream) = self.streams.get_mut(&id) {
                    if p["data"].as_str().and_then(decode).is_none_or(|data| {
                        stream
                            .tx
                            .as_ref()
                            .is_none_or(|tx| tx.try_send((seq, data)).is_err())
                    }) {
                        stream.close();
                    }
                }
            }
            Some("close") => {
                if let Some(stream) = self.streams.get_mut(&id) {
                    stream.close();
                }
            }
            _ => (),
        }
    }
}
