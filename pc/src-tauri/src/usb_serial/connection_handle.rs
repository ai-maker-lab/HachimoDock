/*
 * [Input] Serial port names/baud rates plus verified connection metadata.
 * [Output] Paired reader/writer handles (overlapped on Windows), retry-safe opens, and owned live connection state.
 * [Pos] OS handle and connection-ownership boundary beneath usb_serial.rs.
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

#[path = "probe_lifetime.rs"]
mod probe_lifetime;
pub(super) use probe_lifetime::port_key;

use super::SerialMessage;
use serde_json::Value;
use std::io::{BufReader, Read, Write};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub(super) struct ProbedSerialPort<W = Box<dyn serialport::SerialPort>, R = Box<dyn serialport::SerialPort>> {
    pub(super) writer: W,
    pub(super) reader: BufReader<R>,
    pub(super) baud: u32,
    pub(super) hello: SerialMessage,
}

impl<W, R: Read> ProbedSerialPort<W, R> {
    // Move the SAME reader across the verified handshake boundary. into_inner
    // would discard bytes already read from the driver after the hello line.
    pub(super) fn from_verified_reader(writer: W, reader: BufReader<R>, baud: u32, hello: SerialMessage) -> Self {
        Self { writer, reader, baud, hello }
    }
}

type SerialPortHandle = Box<dyn serialport::SerialPort>;
pub(super) type SerialPortPair = (SerialPortHandle, SerialPortHandle);
pub(super) type SerialPortPairResult = Result<SerialPortPair, String>;
pub(super) type ProbeHandles = probe_lifetime::Pending<(SerialPortHandle, BufReader<SerialPortHandle>)>;
pub(super) type ProbeResult = Result<ProbeHandles, String>;

#[cfg(windows)]
const SERIAL_IO_TIMEOUT: Duration = Duration::from_millis(20);
#[cfg(not(windows))]
const SERIAL_IO_TIMEOUT: Duration = Duration::from_millis(100);

pub(super) struct UsbConnection {
    pub(super) connection_id: u64,
    pub(super) port_name: String,
    pub(super) baud_rate: u32,
    pub(super) writer: Box<dyn Write + Send>,
    pub(super) board_device_id: String,
    pub(super) runtime: String,
    pub(super) device_model: String,
    pub(super) firmware: String,
    pub(super) build_id: String,
    pub(super) git_sha: String,
    pub(super) build_dirty: bool,
    pub(super) protocol_schema: u32,
    pub(super) wire_protocol: String,
    pub(super) capabilities: Value,
    pub(super) connected: bool,
    pub(super) cancel_reader: Arc<AtomicBool>,
    pub(super) capture_active: Arc<AtomicBool>,
}

pub(super) fn serial_open_error_is_transient(error: &str) -> bool {
    error.contains("Access is denied")
        || error.contains("Unable to acquire exclusive lock")
        || error.contains("Resource busy")
        || error.contains("Device or resource busy")
        || error.contains("Device busy")
        || error.contains("拒绝访问")
}

// A newly enumerated macOS WCH port can reject even the baseline termios
// setup with EDEVERR/EINVAL. Only retry the open, before any bind or data.
// Never turn an unsupported high baud, driver timeout, or OTA deadline into
// another open. A persistent error returns to the normal discovery backoff.
fn open_retry_delay(port: &str, baud: u32, error: &str, attempt: usize, mac_discovery: bool) -> Option<Duration> {
    // Same-port recovery can arrive before the old reader's 100 ms timeout.
    // Recheck its claim once, under the existing cancellation and OTA deadline.
    if error == probe_lifetime::HANDLE_BUSY {
        return (attempt == 0).then_some(Duration::from_millis(150));
    }
    if attempt >= 5 || error.contains("timed out after") {
        return None;
    }
    if serial_open_error_is_transient(error) {
        return Some(Duration::from_millis(220));
    }
    if !mac_discovery || baud != 115_200 || attempt >= 2 {
        return None;
    }
    let name = port.strip_prefix("/dev/cu.").or_else(|| port.strip_prefix("/dev/tty."))?;
    let name = name.to_ascii_lowercase();
    if !(name.starts_with("wchusbserial") || name.starts_with("usb-enhanced-serial")) {
        return None;
    }
    let error = error.to_ascii_lowercase();
    (error.starts_with("device error") || error.starts_with("invalid argument")
        || error.starts_with("input/output error"))
        .then_some(Duration::from_millis([180, 420][attempt]))
}

fn retry_fits_deadline(now: Instant, delay: Duration, deadline: Option<Instant>) -> bool {
    deadline.is_none_or(|end| delay < end.saturating_duration_since(now))
}

#[cfg(windows)]
fn clear_serial_handle_inheritance(port: &impl std::os::windows::io::AsRawHandle) -> Result<(), String> {
    use std::ffi::c_void;

    const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }

    let ok = unsafe { SetHandleInformation(port.as_raw_handle().cast(), HANDLE_FLAG_INHERIT, 0) };
    if ok == 0 {
        Err(format!(
            "failed to make serial handle non-inheritable: {}",
            std::io::Error::last_os_error()
        ))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn open_serial_pair(port_name: &str, baud: u32, _timeout: Duration) -> ProbeResult {
    let port = super::windows_serial::WindowsSerialPort::open(port_name, baud, SERIAL_IO_TIMEOUT)
        .map_err(|error| error.to_string())?;
    clear_serial_handle_inheritance(&port)?;

    // serialport's Windows clone requests an inheritable duplicate, so clear
    // the flag on both handles before any Bridge/voice child can be spawned.
    let reader = port.try_clone_native().map_err(|error| error.to_string())?;
    clear_serial_handle_inheritance(&reader)?;
    Ok(ProbeHandles::direct((Box::new(port), BufReader::new(Box::new(reader)))))
}

const SERIAL_OPEN_DEADLINE: Duration = Duration::from_secs(5);

// Keep the exact serialport API for baud probing, explicit reset, and the
// one-shot RTS wake. Only destruction of the underlying handle is deferred.
#[cfg(target_os = "macos")]
mod managed_port {
    use super::{probe_lifetime::Pending, SerialPortHandle};
    use serialport::{ClearBuffer, DataBits, FlowControl, Parity, Result, SerialPort, StopBits};
    use std::{io::{self, Read, Write}, ops::Deref, time::Duration};

    impl Read for Pending<SerialPortHandle> {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            self.handles().read(output)
        }
    }

    impl Write for Pending<SerialPortHandle> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.handles().write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.handles().flush()
        }
    }

    impl SerialPort for Pending<SerialPortHandle> {
        fn name(&self) -> Option<String> { self.deref().name() }
        fn baud_rate(&self) -> Result<u32> { self.deref().baud_rate() }
        fn data_bits(&self) -> Result<DataBits> { self.deref().data_bits() }
        fn flow_control(&self) -> Result<FlowControl> { self.deref().flow_control() }
        fn parity(&self) -> Result<Parity> { self.deref().parity() }
        fn stop_bits(&self) -> Result<StopBits> { self.deref().stop_bits() }
        fn timeout(&self) -> Duration { self.deref().timeout() }
        fn set_baud_rate(&mut self, value: u32) -> Result<()> { self.handles().set_baud_rate(value) }
        fn set_data_bits(&mut self, value: DataBits) -> Result<()> { self.handles().set_data_bits(value) }
        fn set_flow_control(&mut self, value: FlowControl) -> Result<()> { self.handles().set_flow_control(value) }
        fn set_parity(&mut self, value: Parity) -> Result<()> { self.handles().set_parity(value) }
        fn set_stop_bits(&mut self, value: StopBits) -> Result<()> { self.handles().set_stop_bits(value) }
        fn set_timeout(&mut self, value: Duration) -> Result<()> { self.handles().set_timeout(value) }
        fn write_request_to_send(&mut self, value: bool) -> Result<()> { self.handles().write_request_to_send(value) }
        fn write_data_terminal_ready(&mut self, value: bool) -> Result<()> { self.handles().write_data_terminal_ready(value) }
        fn read_clear_to_send(&mut self) -> Result<bool> { self.handles().read_clear_to_send() }
        fn read_data_set_ready(&mut self) -> Result<bool> { self.handles().read_data_set_ready() }
        fn read_ring_indicator(&mut self) -> Result<bool> { self.handles().read_ring_indicator() }
        fn read_carrier_detect(&mut self) -> Result<bool> { self.handles().read_carrier_detect() }
        fn bytes_to_read(&self) -> Result<u32> { self.deref().bytes_to_read() }
        fn bytes_to_write(&self) -> Result<u32> { self.deref().bytes_to_write() }
        fn clear(&self, value: ClearBuffer) -> Result<()> { self.deref().clear(value) }
        fn try_clone(&self) -> Result<SerialPortHandle> {
            Ok(Box::new(self.sibling(self.deref().try_clone()?)))
        }
        fn set_break(&self) -> Result<()> { self.deref().set_break() }
        fn clear_break(&self) -> Result<()> { self.deref().clear_break() }
    }
}

#[cfg(not(windows))]
fn open_serial_pair(port_name: &str, baud: u32, timeout: Duration) -> ProbeResult {
    let name = port_name.to_owned();
    let pair = probe_lifetime::open(port_name, timeout, cfg!(target_os = "macos"), move || {
        let mut port = serialport::new(&name, baud)
            .timeout(SERIAL_IO_TIMEOUT)
            .dtr_on_open(true)
            .open()
            .map_err(|error| error.to_string())?;
        // Runtime discovery is not a flashing/reset operation. Best
        // effort keeps CDC drivers without modem-line ioctls compatible.
        let _ = port.write_request_to_send(true);
        let _ = port.write_data_terminal_ready(true);
        let reader = port.try_clone().map_err(|error| error.to_string())?;
        Ok((port, reader))
    })?;
    #[cfg(target_os = "macos")]
    let (writer, reader) = {
        let (writer, reader) = pair.split();
        (Box::new(writer) as SerialPortHandle, Box::new(reader) as SerialPortHandle)
    };
    #[cfg(not(target_os = "macos"))]
    let (writer, reader) = pair.accept();
    Ok(ProbeHandles::direct((writer, BufReader::new(reader))))
}

pub(super) fn open_serial_pair_with_retry(port_name: &str, baud: u32) -> SerialPortPairResult {
    // Explicit reset and the standalone probe take immediate ownership.
    // Nothing has read from the new buffer here.
    let (writer, reader) = open_serial_pair_until(port_name, baud, None, None)?.accept();
    Ok((writer, reader.into_inner()))
}

pub(super) fn open_serial_pair_until(
    port_name: &str, baud: u32, deadline: Option<Instant>, closing: Option<&AtomicBool>,
) -> ProbeResult {
    let mut last_open_error = String::new();
    let mac_discovery = cfg!(target_os = "macos") && deadline.is_none() && closing.is_some();
    for attempt in 0..6 {
        if closing.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
            return Err("USB shutdown in progress".into());
        }
        let timeout = deadline.map_or(SERIAL_OPEN_DEADLINE, |end|
            SERIAL_OPEN_DEADLINE.min(end.saturating_duration_since(Instant::now())));
        if timeout.is_zero() { return Err("serial open deadline expired".into()); }
        match open_serial_pair(port_name, baud, timeout) {
            Ok(ports) => return Ok(ports),
            Err(error) => {
                last_open_error = error;
                // A wedged-device open timeout will not heal within one probe
                // cycle; return it to the caller immediately instead of
                // burning the full retry budget on repeated 5s deadlines.
                if let Some(retry) = open_retry_delay(
                    port_name, baud, &last_open_error, attempt, mac_discovery,
                ) {
                    if !retry_fits_deadline(Instant::now(), retry, deadline) { break; }
                    thread::sleep(retry);
                    continue;
                }
                break;
            }
        }
    }
    Err(format!(
        "failed to open {port_name} at {baud} baud: {last_open_error}"
    ))
}

#[cfg(test)]
mod open_tests {
    use super::*;

    #[test]
    fn closing_handles_allow_only_one_short_same_port_recheck() {
        let port = "/dev/cu.probe-closing";
        let busy = probe_lifetime::HANDLE_BUSY;
        let delay = open_retry_delay(port, 115200, busy, 0, true).unwrap();
        assert_eq!(delay, Duration::from_millis(150));
        assert_eq!(open_retry_delay(port, 115200, busy, 1, true), None);
        assert_eq!(open_retry_delay(port, 115200, "open timed out after 5s", 0, true), None);
        let now = Instant::now();
        assert!(!retry_fits_deadline(now, delay, Some(now + delay)));
        assert!(!retry_fits_deadline(now, delay, Some(now)));
        assert!(retry_fits_deadline(now, delay, Some(now + Duration::from_secs(1))));
    }

    #[test]
    fn wch_baseline_retry_is_local_bounded_and_never_reopens_a_timed_out_driver() {
        let port = "/dev/cu.wchusbserial-1";
        let fault = "Device error, e.g. paper out";
        assert_eq!(open_retry_delay(port, 115200, fault, 0, true), Some(Duration::from_millis(180)));
        assert_eq!(open_retry_delay(port, 115200, "Invalid argument", 1, true), Some(Duration::from_millis(420)));
        assert_eq!(open_retry_delay(port, 115200, fault, 2, true), None);
        assert_eq!(open_retry_delay(port, 4000000, fault, 0, true), None);
        assert_eq!(open_retry_delay(port, 115200, fault, 0, false), None);
        assert_eq!(open_retry_delay("COM5", 115200, fault, 0, true), None);
        assert_eq!(open_retry_delay(port, 115200, "open timed out after 5s", 0, true), None);
        assert_eq!(open_retry_delay(port, 115200, "permission denied", 0, true), None);
        assert_eq!(open_retry_delay("COM5", 115200, "Resource busy", 4, false), Some(Duration::from_millis(220)));
        assert_eq!(open_retry_delay("COM5", 115200, "Resource busy", 5, false), None);
        // serialport 4.9 returns this spelling for macOS WCH exclusivity.
        let busy = "Device or resource busy";
        assert_eq!(open_retry_delay(port, 115200, busy, 0, true), Some(Duration::from_millis(220)));
        assert_eq!(open_retry_delay(port, 4_000_000, busy, 4, false), Some(Duration::from_millis(220)));
        assert_eq!(open_retry_delay(port, 115200, busy, 5, true), None);
    }
}
