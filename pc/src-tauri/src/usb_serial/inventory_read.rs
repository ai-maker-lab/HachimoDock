//! Only a standalone USB inventory read may repeat. Mutations and their
//! verification requests retain the original single-attempt exchange.
use super::{transfer_log, DeviceResponseWaiter, UsbConnectionStatus, UsbSerialManager};
use serde_json::{json, Value};
use std::sync::{atomic::Ordering, mpsc};
use std::time::{Duration, Instant};

const REPLY: &str = "widget/inventory";
const TIMEOUT: &str = "device response timed out for widget/list";

impl UsbSerialManager {
    pub(super) fn read_usb_inventory(
        &self,
        status: &UsbConnectionStatus,
        generation: u64,
        timeout: Duration,
    ) -> Result<Value, String> {
        let board = &status.board_device_id;
        for attempt in 1..=2 {
            let (current, live) = self.connected_board_snapshot(board)?;
            if !current.connected || generation != live || current.boot_id != status.boot_id {
                return Err("设备连接已变化，请重新读取组件清单".into());
            }
            let start = Instant::now();
            let result = self.inventory_attempt(board, generation, &status.boot_id, timeout);
            let outcome = match &result {
                Ok(Some(reply)) if reply["ok"] == false => "rejected",
                Ok(Some(_)) => "accepted",
                Ok(None) => "timeout",
                Err(_) => "failed",
            };
            transfer_log::record(
                "widget",
                "inventory_read",
                json!({
                    "generation": generation, "attempt": attempt, "outcome": outcome,
                    "elapsedMs": start.elapsed().as_millis(), "ok": outcome == "accepted",
                }),
            );
            match result? {
                None if attempt == 1 => continue,
                None => return Err(TIMEOUT.into()),
                Some(reply) if reply["ok"] == false => {
                    return Err(reply
                        .get("message")
                        .or_else(|| reply.get("error"))
                        .and_then(Value::as_str)
                        .unwrap_or("device rejected the request")
                        .into());
                }
                Some(reply) => return Ok(reply),
            }
        }
        unreachable!()
    }

    // Only recv_timeout reaching the deadline returns None. A channel close,
    // rejected write, stale peer or explicit negative receipt cannot retry.
    fn inventory_attempt(
        &self,
        board: &str,
        generation: u64,
        boot: &str,
        timeout: Duration,
    ) -> Result<Option<Value>, String> {
        let id = format!("device-request-{}", uuid::Uuid::new_v4());
        let (sender, receiver) = mpsc::channel();
        self.device_response_waiters
            .lock()
            .map_err(|e| e.to_string())?
            .push(DeviceResponseWaiter {
                request_id: id.clone(),
                response_topic: REPLY.into(),
                sender,
            });
        let result = (|| {
            self.send_inner_for_boot(
                "widget/list",
                &json!({"requestId":id}),
                true,
                Some(board),
                Some(generation),
                None,
                None,
                false,
                Some(boot),
            )?;
            let deadline = Instant::now() + timeout;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                match receiver.recv_timeout(remaining.min(Duration::from_millis(40))) {
                    Ok(reply) => {
                        let (current, live) = self.connected_board_snapshot(board)?;
                        if !current.connected
                            || live != generation
                            || current.boot_id != boot
                            || reply["boardDeviceId"]
                                .as_str()
                                .is_some_and(|id| !id.is_empty() && id != board)
                        {
                            return Err("设备连接已变化，未采用旧组件清单".into());
                        }
                        return Ok(Some(reply));
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err("设备连接已断开，请重新读取组件清单".into());
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                // The caller owns the asset guard. Yield well within the
                // media request admission budget, including during a retry.
                if self.media_requests_pending.load(Ordering::Acquire) != 0
                    || self.is_capture_active()
                {
                    return Err("音频传输优先，请稍后刷新组件清单".into());
                }
                if Instant::now() >= deadline {
                    return Ok(None);
                }
            }
        })();
        self.remove_device_response_waiter(&id, REPLY);
        result
    }
}
