use std::io::Read;
use std::time::{Duration, Instant};

pub(super) const CANCELLED: &str = "__COMMUNITY_PREVIEW_CANCELLED__";

pub(super) fn receive(reader: impl Read, max: u64, total: Option<u64>,
    report: Option<&dyn Fn(u64, Option<u64>)>) -> Result<Vec<u8>, String> {
    receive_cancellable(reader, max, total, report, &|| false)
}

pub(super) fn receive_cancellable(mut reader: impl Read, max: u64, total: Option<u64>,
    report: Option<&dyn Fn(u64, Option<u64>)>, should_cancel: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    if should_cancel() {
        return Err(CANCELLED.into());
    }
    if total.is_some_and(|length| length > max) {
        return Err("社区响应超过大小限制".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0; 32 * 1024];
    let mut last = Instant::now();
    let mut reported = 0;
    loop {
        if should_cancel() {
            return Err(CANCELLED.into());
        }
        let n = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("社区响应未完整接收".into()),
        };
        if should_cancel() {
            return Err(CANCELLED.into());
        }
        let received = bytes.len() as u64 + n as u64;
        if received > max { return Err("社区响应超过大小限制".into()); }
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(report) = report {
            if reported == 0 || last.elapsed() >= Duration::from_millis(100) {
                report(received, total);
                reported = received;
                last = Instant::now();
            }
        }
    }
    if should_cancel() {
        return Err(CANCELLED.into());
    }
    let received = bytes.len() as u64;
    if total.is_some_and(|length| received != length) { return Err("社区响应未完整接收".into()); }
    if let Some(report) = report {
        if received != reported { report(received, total); }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    #[test]
    fn reports_bytes_for_known_and_unknown_lengths_and_rejects_incomplete_files() {
        let data = vec![1u8; 77_777];
        let size = data.len() as u64;
        for total in [Some(size), None] {
            let events = RefCell::new(Vec::new());
            assert_eq!(receive(data.as_slice(), size, total, Some(&|n, t| events.borrow_mut().push((n, t)))).unwrap(), data);
            let events = events.borrow();
            assert!(events[0].0 < size);
            assert_eq!(events.last(), Some(&(size, total)));
        }
        assert!(receive(data.as_slice(), size-1, None, None).is_err());
        assert!(receive(data.as_slice(), size+1, Some(size+1), None).is_err());
    }
    #[test]
    fn cancels_mid_stream_without_waiting_for_eof() {
        let data = vec![7u8; 128 * 1024];
        let checks = Cell::new(0usize);
        let result = receive_cancellable(
            data.as_slice(),
            data.len() as u64,
            Some(data.len() as u64),
            None,
            &|| {
                let n = checks.get() + 1;
                checks.set(n);
                n >= 3
            },
        );
        assert_eq!(result.unwrap_err(), CANCELLED);
    }
}
