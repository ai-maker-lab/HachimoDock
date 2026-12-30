//! Aggregate framecrc in presentation order without retaining packet history.
//! Both pipes must be drained through EOF, even after a malformed timestamp.
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read};
use std::process::{Command, ExitStatus, Stdio};

pub(super) const TRACK: &str = "0:v:0";
// Fields through duration fit in the first 100 bytes. FFmpeg may append long
// packet side-data descriptions, so limit the prefix, not the packet count.
const ROW_BYTES: usize = 1024;
const DIAGNOSTIC_BYTES: usize = 8192;

// Report both line boundaries. Ignore continuation chunks for packet parsing
// but keep them for the error tail, including an unterminated final message.
fn row_chunks(input: impl Read, mut visit: impl FnMut(&[u8], bool, bool)) -> io::Result<()> {
    let mut at_start = true;
    let mut reader = BufReader::new(input);
    let mut row = Vec::with_capacity(ROW_BYTES);
    loop {
        row.clear();
        let n = reader
            .by_ref()
            .take(ROW_BYTES as u64)
            .read_until(b'\n', &mut row)?;
        if n == 0 {
            return Ok(());
        }
        let truncated = n == ROW_BYTES && row.last() != Some(&b'\n');
        visit(&row, at_start, truncated);
        at_start = !truncated;
    }
}

struct Timeline {
    time_base: Option<(u128, u128)>,
    first: i64,
    last: i64,
    previous: i64,
    last_duration: u64,
}

impl Timeline {
    fn new() -> Self {
        Self {
            time_base: None,
            first: i64::MAX,
            last: i64::MIN,
            previous: i64::MIN,
            last_duration: 0,
        }
    }

    fn record(&mut self, row: &[u8], truncated: bool) -> Option<()> {
        if row.starts_with(b"#") && !row.starts_with(b"#tb 0:") {
            return Some(());
        }
        let line = std::str::from_utf8(row).ok()?.trim_end();
        if let Some(value) = line.strip_prefix("#tb 0:") {
            if truncated {
                return None;
            }
            let (num, den) = value.trim().split_once('/')?;
            let (num, den) = (num.parse::<u32>().ok()?, den.parse::<u32>().ok()?);
            if num == 0 || den == 0 {
                return None;
            }
            self.time_base = Some((u128::from(num), u128::from(den)));
        } else if !line.is_empty() {
            // Stream index, DTS, PTS, duration, size, checksum, optional side data.
            let mut fields = line.split(',').map(str::trim);
            if fields.next()? != "0" {
                return None;
            }
            let pts = fields.nth(1)?.parse::<i64>().ok()?;
            let duration = fields.next()?.parse::<u64>().ok()?;
            if pts == i64::MIN || (truncated && fields.next().is_none()) {
                return None;
            }
            self.first = self.first.min(pts);
            if pts > self.last {
                self.previous = self.last;
                self.last = pts;
                self.last_duration = duration;
            } else if pts == self.last {
                self.last_duration = self.last_duration.max(duration);
            } else {
                self.previous = self.previous.max(pts);
            }
        }
        Some(())
    }

    fn duration_ms(self) -> Option<u64> {
        let (num, den) = self.time_base?;
        // Some muxers omit packet duration. Estimate only the missing final interval.
        let final_interval = if self.last_duration != 0 {
            self.last_duration
        } else if self.previous != i64::MIN {
            self.last.abs_diff(self.previous)
        } else {
            return None;
        };
        let ticks = u128::from(self.last.abs_diff(self.first)) + u128::from(final_interval);
        u64::try_from((ticks * num * 1000 + den / 2) / den)
            .ok()
            .filter(|ms| *ms > 0)
    }
}

fn packets(input: impl Read) -> io::Result<(Option<u64>, Vec<u8>)> {
    let mut timing = Some(Timeline::new());
    let mut dimensions = Vec::new();
    row_chunks(input, |row, at_start, truncated| {
        if !at_start {
            return;
        }
        if row.starts_with(b"#dimensions 0:") && !truncated {
            dimensions.clear();
            dimensions.extend_from_slice(row);
        }
        if let Some(state) = &mut timing {
            if state.record(row, truncated).is_none() {
                timing = None;
            }
        }
    })?;
    Ok((timing.and_then(Timeline::duration_ms), dimensions))
}

fn diagnostics(input: impl Read) -> io::Result<(Option<u64>, Vec<u8>)> {
    let mut container = None;
    let mut tail = VecDeque::with_capacity(DIAGNOSTIC_BYTES);
    row_chunks(input, |row, at_start, truncated| {
        if container.is_none() && at_start && !truncated {
            container = super::ffmpeg_container_duration_ms(row);
        }
        let discard = (tail.len() + row.len()).saturating_sub(DIAGNOSTIC_BYTES);
        tail.drain(..discard);
        tail.extend(row.iter().copied());
    })?;
    Ok((container, tail.into()))
}

pub(super) struct Probe {
    pub status: ExitStatus,
    pub duration_ms: Option<u64>,
    pub dimensions: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub(super) fn probe(command: &mut Command) -> io::Result<Probe> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("piped FFmpeg stdout");
    let stderr = child.stderr.take().expect("piped FFmpeg stderr");
    let drain = match std::thread::Builder::new()
        .name("ffmpeg-framecrc-stderr".into())
        .spawn(move || diagnostics(stderr))
    {
        Ok(worker) => worker,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let timing = packets(stdout);
    if timing.is_err() {
        let _ = child.kill();
    }
    let status = child.wait();
    let report = drain
        .join()
        .map_err(|_| io::Error::other("FFmpeg diagnostic reader stopped"))?;
    let (duration_ms, dimensions) = timing?;
    let (fallback, stderr) = report?;
    Ok(Probe {
        status: status?,
        duration_ms: duration_ms.or(fallback),
        dimensions,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duration_ms(bytes: &[u8]) -> Option<u64> {
        packets(bytes).unwrap().0
    }

    #[test]
    fn ignores_decode_order_and_origin_and_includes_final_variable_duration() {
        let rows = b"#tb 0: 1/90000\n0, -9000, -3000, 3000, 0, 0\n0, -6000, 4500, 9000, 0, 0\n0, -3000, 0, 4500, 0, 0\n";
        assert_eq!(duration_ms(rows), Some(183));
        assert_eq!(
            duration_ms(b"#tb 0: 1/24\n0, 99, 100, 120, 0, 0"),
            Some(5000)
        );
    }

    #[test]
    fn missing_last_duration_uses_last_pts_gap_or_falls_back() {
        assert_eq!(
            duration_ms(b"#tb 0: 1/24\n0,0,2,0\n0,1,0,1\n0,2,1,1"),
            Some(125)
        );
        for bad in [
            "",
            "#tb 0: 1/24",
            "#tb 0: 1/24\n0,0,0,0",
            "#tb 0: 1/0\n0,0,1,1",
            "#tb 0: 1/24\n0,0,N/A,1",
            "#tb 0: 1/24\n0,0,-9223372036854775808,1",
        ] {
            assert_eq!(duration_ms(bad.as_bytes()), None);
        }
    }

    #[test]
    fn overlong_side_data_does_not_hide_the_last_packet_or_dimensions() {
        let data = b"#tb 0: 1/24\r\n#dimensions 0: 640x368\r\n0,0,0,1,8,0,"
            .as_slice()
            .chain(io::repeat(b'x').take(8 * 1024 * 1024))
            .chain(b"\n0,0,119,1,8,0".as_slice());
        let (ms, dims) = packets(data).unwrap();
        assert_eq!(ms, Some(5000));
        assert_eq!(dims, b"#dimensions 0: 640x368\r\n");
    }

    #[test]
    fn invalid_row_drains_remaining_traffic_without_returning_partial_timing() {
        let mut input = b"#tb 0: 1/24\n0,0,0,1\n0,0,1,"
            .as_slice()
            .chain(io::repeat(b'0').take(4 * 1024 * 1024))
            .chain(b"1\n0,0,47,1\n".as_slice());
        assert_eq!(packets(&mut input).unwrap().0, None);
        assert_eq!(input.read(&mut [0; 1]).unwrap(), 0);
    }

    #[test]
    fn stderr_preserves_container_duration_and_bounded_error_tail() {
        let input = io::repeat(b'a')
            .take(8 * 1024 * 1024)
            .chain(b"\n  Duration: 00:00:07.50, start: 0\n".as_slice())
            .chain(io::repeat(b'b').take(2 * DIAGNOSTIC_BYTES as u64))
            .chain(b"final error".as_slice());
        let (ms, tail) = diagnostics(input).unwrap();
        assert_eq!(ms, Some(7500));
        assert_eq!(tail.len(), DIAGNOSTIC_BYTES);
        assert!(tail.ends_with(b"final error"));
    }
}
