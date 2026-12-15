//! USB-only OTA extensions. Legacy links keep the original transaction.
//! The framed payload goes through the same writer lock as a JSON chunk.
use super::{control_integrity, firmware_transaction, transfer_log, UsbConnectionStatus};
use serde_json::Value;
use std::time::Duration;

const ERASE_WINDOW: usize = 64 * 1024;

/// Bound the longer ACK deadline to an explicitly agreed flash operation.
/// Offsets are decoded image bytes, independent of encoding and chunk size.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ErasePlan {
    Sequential,
    Windowed,
}

impl ErasePlan {
    pub fn request(status: &UsbConnectionStatus, payload: &mut Value) -> Self {
        if binary_offered(status)
            && payload["binaryChunk"] == "p4-bin1"
            && status.capabilities["firmwareUpdate"]["eraseWindowBytes"].as_u64()
                == Some(ERASE_WINDOW as u64)
        {
            payload["eraseWindowBytes"] = ERASE_WINDOW.into();
            Self::Windowed
        } else {
            Self::Sequential
        }
    }

    pub fn confirmed(self, ack: &Value) -> Self {
        if self == Self::Windowed
            && ack["binaryChunk"] == "p4-bin1"
            && ack["eraseWindowBytes"].as_u64() == Some(ERASE_WINDOW as u64)
        {
            self
        } else {
            Self::Sequential
        }
    }

    pub fn chunk_timeout(self, start: usize, end: usize) -> Duration {
        let opens_window = start < end
            && (start % ERASE_WINDOW == 0 || start / ERASE_WINDOW != (end - 1) / ERASE_WINDOW);
        if self == Self::Windowed && opens_window {
            // Slow flash may take seconds to erase a block. ACKs still
            // release the sender immediately. Never add a fixed sleep.
            Duration::from_secs(5)
        } else {
            firmware_transaction::P4_FIRMWARE_CHUNK_ACK_TIMEOUT
        }
    }
}

fn extensions_allowed(status: &UsbConnectionStatus) -> bool {
    status.transport == "usb"
        && status.protocol_schema >= 6
        && !status.boot_id.is_empty()
        && status.capabilities["serialControlIntegrity"] == control_integrity::ENGINE
}

pub(super) fn binary_offered(status: &UsbConnectionStatus) -> bool {
    extensions_allowed(status)
        && status.capabilities["firmwareUpdate"]["binaryChunk"] == "p4-bin1"
        && status.capabilities["firmwareUpdate"]["chunkBytes"]
            .as_u64()
            .is_some_and(|n| n >= firmware_transaction::P4_FIRMWARE_FAST_CHUNK_SIZE as u64)
}

pub(super) fn receipt_offered(status: &UsbConnectionStatus) -> bool {
    extensions_allowed(status)
        && status.capabilities["firmwareUpdate"]["commitReceipt"] == "p4-receipt1"
}

#[derive(Clone, Copy)]
pub(super) struct ChunkFrame<'a> {
    pub binary: Option<&'a [u8]>,
    pub slice_bytes: usize,
    pub gap: Duration,
}

#[derive(Default)]
pub(super) struct UploadTiming {
    binary: usize,
    json: usize,
    write: Duration,
    ack: Duration,
    max_slice: usize,
    window_attempts: usize,
    window_ack: Duration,
}

impl UploadTiming {
    pub fn observe(
        &mut self,
        frame: ChunkFrame<'_>,
        write: Duration,
        ack: Duration,
        timeout: Duration,
    ) {
        if frame.binary.is_some() {
            self.binary += 1;
        } else {
            self.json += 1;
        }
        self.write += write;
        self.ack += ack;
        if timeout > firmware_transaction::P4_FIRMWARE_CHUNK_ACK_TIMEOUT {
            self.window_attempts += 1;
            self.window_ack += ack;
        }
        self.max_slice = self.max_slice.max(frame.slice_bytes);
    }

    pub fn record(&self, elapsed: Duration, attempts: usize) {
        // One aggregate per upload. Never include the peer ID, transfer ID,
        // binary content, image digest, serial device or file location.
        let details = serde_json::json!({
            "attempts":attempts, "binaryFrames":self.binary, "jsonFrames":self.json,
            "writeMs":self.write.as_millis(), "ackWaitMs":self.ack.as_millis(),
            "maxSliceBytes":self.max_slice, "elapsedMs":elapsed.as_millis(),
            "eraseWindowAttempts":self.window_attempts, "eraseWindowAckMs":self.window_ack.as_millis(),
        });
        #[cfg(test)]
        eprintln!("[ota-metrics] {details}");
        transfer_log::record("firmware", "upload_timing", details);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn erase_windows_require_both_offers_and_the_exact_begin_ack() {
        use serde_json::json;
        let mut status = super::super::disconnected_usb_status();
        status.transport = "usb".into();
        status.protocol_schema = 7;
        status.boot_id = "0123456789abcdef".into();
        status.capabilities = json!({
            "serialControlIntegrity":control_integrity::ENGINE,
            "firmwareUpdate":{"binaryChunk":"p4-bin1","chunkBytes":4096}
        });
        let mut req = json!({"binaryChunk":"p4-bin1"});
        let old = ErasePlan::request(&status, &mut req);
        assert_eq!(old, ErasePlan::Sequential);
        assert!(req.get("eraseWindowBytes").is_none());
        status.capabilities["firmwareUpdate"]["eraseWindowBytes"] = ERASE_WINDOW.into();
        assert_eq!(
            ErasePlan::request(&status, &mut json!({})),
            ErasePlan::Sequential
        );
        let offered = ErasePlan::request(&status, &mut req);
        assert_eq!(req["eraseWindowBytes"], 65536);
        assert_eq!(old.confirmed(&req), ErasePlan::Sequential);
        assert_eq!(offered.confirmed(&req), ErasePlan::Windowed);
        for invalid in [
            json!({"binaryChunk":"p4-bin1"}),
            json!({"eraseWindowBytes":65536}),
            json!({"binaryChunk":"p4-bin1","eraseWindowBytes":32768}),
            json!({"binaryChunk":"p4-bin1","eraseWindowBytes":"65536"}),
        ] {
            assert_eq!(offered.confirmed(&invalid), ErasePlan::Sequential);
        }
        status.transport = "ble".into();
        assert_eq!(ErasePlan::request(&status, &mut req), ErasePlan::Sequential);
    }

    #[test]
    fn window_deadlines_follow_unaligned_offsets_even_after_json_fallback() {
        let w = ErasePlan::Windowed;
        let normal = firmware_transaction::P4_FIRMWARE_CHUNK_ACK_TIMEOUT;
        for (start, end) in [
            (0, 4092),
            (65472, 69564),
            (65536, 65537),
            (131071, 131072 + 512),
        ] {
            assert_eq!(w.chunk_timeout(start, end), Duration::from_secs(5));
            assert_eq!(ErasePlan::Sequential.chunk_timeout(start, end), normal);
        }
        for (start, end) in [(0, 0), (61444, 65536), (65537, 67000), (65536, 65536)] {
            assert_eq!(w.chunk_timeout(start, end), normal);
        }
        for step in [512, 1024, 2046, 4092] {
            let size = 2_963_984;
            assert_eq!(
                (0..size)
                    .step_by(step)
                    .filter(|&start| w.chunk_timeout(start, (start + step).min(size)) > normal)
                    .count(),
                46
            );
        }
    }
    #[test]
    fn binary_and_receipt_require_explicit_independent_features_on_a_bound_usb_peer() {
        let mut status = super::super::disconnected_usb_status();
        status.transport = "usb".into();
        status.protocol_schema = 7;
        status.boot_id = "0123456789abcdef".into();
        status.capabilities = serde_json::json!({
            "serialControlIntegrity": control_integrity::ENGINE,
            "firmwareUpdate":{"binaryChunk":"p4-bin1","chunkBytes":4096}
        });
        assert!(binary_offered(&status) && !receipt_offered(&status));
        status.capabilities["firmwareUpdate"]["chunkBytes"] = 2048.into();
        status.capabilities["firmwareUpdate"]["commitReceipt"] = "p4-receipt1".into();
        assert!(!binary_offered(&status) && receipt_offered(&status));
        status.capabilities["firmwareUpdate"]["chunkBytes"] = 4096.into();
        status.boot_id.clear();
        assert!(!binary_offered(&status) && !receipt_offered(&status));
        status.boot_id = "0123456789abcdef".into();
        status.transport = "ble".into();
        assert!(!binary_offered(&status) && !receipt_offered(&status));
    }
}
