//! USB OTA chunk framing and per-transfer pacing. Delivery still requires
//! the existing sequence/offset receipt and final image checks.
use super::firmware_transaction::P4_FIRMWARE_FAST_CHUNK_SIZE;
use super::{P4_CH343_SERIAL_WRITE_GAP, P4_CH343_SERIAL_WRITE_SLICE_BYTES};
use std::io::Write;
use std::time::Duration;

const ESC: u8 = 0x1b;

fn valid_transfer_id(id: &str) -> bool {
    let Some(uuid) = id.strip_prefix("firmware-") else {
        return false;
    };
    uuid.len() == 36
        && uuid.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

// Reflected CRC-32/ISO-HDLC (zlib), over the header through the length
// delimiter and the original bytes. The CRC field itself is excluded.
fn crc32(header: &[u8], data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in header.iter().chain(data) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// Returns one complete LF-terminated line, including all byte stuffing.
pub(super) fn encode(id: &str, seq: u64, data: &[u8]) -> Result<Vec<u8>, String> {
    if !valid_transfer_id(id)
        || seq > u64::from(u32::MAX)
        || !(1..=P4_FIRMWARE_FAST_CHUNK_SIZE).contains(&data.len())
    {
        return Err("invalid binary firmware chunk".into());
    }
    let mut line = Vec::with_capacity(75 + 2 * data.len() + 1);
    write!(line, "~P4B1:{id}:{seq:08x}:{:04x}:", data.len()).map_err(|e| e.to_string())?;
    let crc = crc32(&line, data);
    write!(line, "{crc:08x}:").map_err(|e| e.to_string())?;
    // Keep the original line parser, C strings, software flow control and
    // JSON dispatch safe even if an incomplete frame loses its prefix.
    for &byte in data {
        match byte {
            0 | b'\n' | b'\r' | ESC | b'{' | b'}' | b'"' | 0x11 | 0x13 => {
                line.extend_from_slice(&[ESC, byte ^ 0x40]);
            }
            _ => line.push(byte),
        }
    }
    line.push(b'\n');
    Ok(line)
}

/// Created once per transfer. Only an identified 4 Mbaud CH343 on macOS
/// can move beyond the ordinary control-frame schedule.
pub(super) struct Pacing {
    enabled: bool,
    binary: bool,
    acknowledged: u8,
}

impl Pacing {
    pub(super) fn new(fast_link: bool, binary: bool) -> Self {
        Self {
            enabled: cfg!(target_os = "macos") && fast_link,
            binary,
            acknowledged: 0,
        }
    }

    pub(super) fn current(&self) -> (usize, Duration) {
        if !self.enabled || self.acknowledged < 8 {
            return (P4_CH343_SERIAL_WRITE_SLICE_BYTES, P4_CH343_SERIAL_WRITE_GAP);
        }
        // 8N1 at 4 Mbaud needs 2.5 us per byte. At the higher rates keep
        // at least one slice's wire time between writes to the USB bridge.
        match self.acknowledged {
            8..=15 => (64, Duration::from_micros(200)),
            16..=31 => (128, Duration::from_micros(360)),
            // Bound bursts to two USB packets. A lost byte in a longer
            // binary burst costs a whole frame, even on a healthy link.
            _ if self.binary => (128, Duration::from_micros(360)),
            _ => (128, Duration::from_micros(320)),
        }
    }

    /// Call only for a directly acknowledged chunk.
    pub(super) fn success(&mut self) {
        self.acknowledged = self.acknowledged.saturating_add(1);
    }

    /// Never probe the faster rates again after a fault in this transaction.
    pub(super) fn degrade(&mut self) {
        self.enabled = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "firmware-12345678-9abc-4def-8123-456789abcdef";

    #[test]
    fn zlib_and_firmware_golden_frame() {
        assert_eq!(crc32(b"1234", b"56789"), 0xcbf4_3926);
        let data = b"\0\n\r\x1b{}\"\x11\x13A\x80\xff";
        assert_eq!(
            encode(ID, 0x123, data).unwrap(),
            b"~P4B1:firmware-12345678-9abc-4def-8123-456789abcdef:00000123:000c:32111b76:\
              \x1b@\x1bJ\x1bM\x1b[\x1b;\x1b=\x1bb\x1bQ\x1bSA\x80\xff\n"
        );
    }

    #[test]
    fn all_octets_round_trip_without_ambiguous_line_boundaries() {
        let data: Vec<u8> = (0..=255).collect();
        let frame = encode(ID, u64::from(u32::MAX), &data).unwrap();
        assert_eq!(&frame[52..75], b"ffffffff:0100:738ff5b3:");
        let body = &frame[75..frame.len() - 1];
        assert_eq!(body.len(), data.len() + 9);
        assert!(!body.iter().any(|b| b"\0\n\r{}\"\x11\x13".contains(b)));
        let mut bytes = body.iter().copied();
        for expected in data {
            let value = match bytes.next().unwrap() {
                ESC => bytes.next().unwrap() ^ 0x40,
                raw => raw,
            };
            assert_eq!(value, expected);
        }
        assert_eq!(bytes.next(), None);
        assert_eq!(frame.last(), Some(&b'\n'));
    }

    #[test]
    fn bounds_and_bad_transfer_ids_fail_before_writing() {
        let worst = encode(ID, u64::from(u32::MAX), &[0; 4092]).unwrap();
        assert_eq!(worst.len(), 75 + 4092 * 2 + 1);
        assert_eq!(&worst[66..75], b"29facd4d:");
        assert!(encode(ID, 0, &[0]).is_ok());
        assert!(encode(ID, 0, &[]).is_err());
        assert!(encode(ID, 0, &[0; 4093]).is_err());
        assert!(encode(ID, 1 << 32, &[0]).is_err());
        for invalid in [
            ID[1..].to_owned(),
            ID.replace("78-", "780"),
            ID.replace('b', "\n"),
            ID.replace('d', "D"),
            format!("{ID}:"),
        ] {
            assert!(encode(&invalid, 0, &[0]).is_err());
        }
    }

    #[test]
    fn only_an_eligible_link_accelerates_and_never_recovers_after_degrade() {
        let initial = (
            64,
            Duration::from_micros(if cfg!(windows) { 400 } else { 250 }),
        );
        for binary in [false, true] {
            let mut unknown = Pacing::new(false, binary);
            let mut known = Pacing::new(true, binary);
            for n in 0..724 {
                assert_eq!(unknown.current(), initial);
                let expected = match n {
                    _ if !cfg!(target_os = "macos") => initial,
                    0..=7 => initial,
                    8..=15 => (64, Duration::from_micros(200)),
                    16..=31 => (128, Duration::from_micros(360)),
                    _ if binary => (128, Duration::from_micros(360)),
                    _ => (128, Duration::from_micros(320)),
                };
                assert_eq!(known.current(), expected);
                unknown.success();
                known.success();
            }
            known.degrade();
            for _ in 0..724 {
                assert_eq!(known.current(), initial);
                known.success();
            }
        }
    }
}
