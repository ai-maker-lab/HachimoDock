//! A COM name may be reassigned, even to the same CH343 after unplugging it.
//! Only read PnP metadata. No serial handles or modem control lines are touched.
use std::{io, mem::size_of, ptr};

#[repr(C)]
#[derive(Default)]
struct Guid(u32, u16, u16, [u8; 8]);
#[repr(C)]
struct PropertyKey(Guid, u32);
#[repr(C)]
#[derive(Default)]
struct DeviceInfo {
    size: u32,
    class: Guid,
    dev_inst: u32,
    reserved: usize,
}

// devguid.h and devpkey.h in the Windows SDK.
const PORTS: Guid = Guid(
    0x4d36e978,
    0xe325,
    0x11ce,
    [0xbf, 0xc1, 8, 0, 0x2b, 0xe1, 3, 0x18],
);
const LAST_ARRIVAL: PropertyKey = PropertyKey(
    Guid(
        0x83da6326,
        0x97a6,
        0x4088,
        [0x94, 0x53, 0xa1, 0x92, 0x3f, 0x57, 0x3b, 0x29],
    ),
    102,
);
const DIGCF_PRESENT: u32 = 2;
const ERROR_NO_MORE_ITEMS: i32 = 259;
const DEVPROP_TYPE_FILETIME: u32 = 0x10;

#[link(name = "setupapi")]
unsafe extern "system" {
    fn SetupDiGetClassDevsW(
        class: *const Guid,
        enumerator: *const u16,
        hwnd: isize,
        flags: u32,
    ) -> isize;
    fn SetupDiDestroyDeviceInfoList(set: isize) -> i32;
    fn SetupDiEnumDeviceInfo(set: isize, index: u32, info: *mut DeviceInfo) -> i32;
    fn SetupDiGetDeviceInstanceIdW(
        set: isize,
        info: *mut DeviceInfo,
        id: *mut u16,
        count: u32,
        used: *mut u32,
    ) -> i32;
    fn SetupDiOpenDevRegKey(
        set: isize,
        info: *mut DeviceInfo,
        scope: u32,
        profile: u32,
        kind: u32,
        access: u32,
    ) -> isize;
    fn SetupDiGetDevicePropertyW(
        set: isize,
        info: *mut DeviceInfo,
        key: *const PropertyKey,
        ty: *mut u32,
        data: *mut u8,
        len: u32,
        used: *mut u32,
        flags: u32,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        subkey: *const u16,
        name: *const u16,
        flags: u32,
        ty: *mut u32,
        data: *mut u8,
        len: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}

struct Devices(isize);
impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: This object uniquely owns a successfully created information set.
        unsafe {
            SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

fn utf16z(buffer: &[u16], count: u32) -> Option<String> {
    let text = buffer.get(..count as usize)?.strip_suffix(&[0])?;
    if text.is_empty() || text.contains(&0) {
        return None;
    }
    String::from_utf16(text).ok()
}

fn port_name(set: &Devices, dev: &mut DeviceInfo) -> Option<String> {
    let name: Vec<u16> = "PortName\0".encode_utf16().collect();
    let mut buf = [0u16; 64];
    let mut bytes = size_of::<[u16; 64]>() as u32;
    // SAFETY: dev belongs to set. DICS_FLAG_GLOBAL, DIREG_DEV, KEY_QUERY_VALUE.
    // Only REG_SZ is accepted. The string is terminated and size is in bytes.
    unsafe {
        let key = SetupDiOpenDevRegKey(set.0, dev, 1, 0, 1, 1);
        if key == -1 || key == 0 {
            return None;
        }
        let rc = RegGetValueW(
            key,
            ptr::null(),
            name.as_ptr(),
            2,
            ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        );
        RegCloseKey(key);
        if rc != 0 || bytes % 2 != 0 {
            return None;
        }
    }
    utf16z(&buf, bytes / 2)
}

fn bridge_id(instance: &str, arrival: u64) -> Option<String> {
    let instance = instance.to_ascii_uppercase();
    let serial = instance.strip_prefix(r"USB\VID_1A86&PID_55D3\")?;
    if arrival == 0 || serial.is_empty() || serial.contains('\\') {
        return None;
    }
    Some(format!("{instance}|{arrival:016x}"))
}

/// Return a continuity marker only for a unique, currently present CH343.
/// Re-query on each use. A matching marker alone is not a sleep notification.
pub(super) fn attachment(port: &str) -> Option<String> {
    let port = port.to_ascii_uppercase();
    let digits = port.strip_prefix("COM")?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|n| n.is_ascii_digit()) {
        return None;
    }
    // SAFETY: No enumerator filter or owner window. Only present Ports devices.
    let handle = unsafe { SetupDiGetClassDevsW(&PORTS, ptr::null(), 0, DIGCF_PRESENT) };
    if handle == -1 || handle == 0 {
        return None;
    }
    let set = Devices(handle);
    let mut found = None;
    for index in 0..u32::MAX {
        let mut dev = DeviceInfo {
            size: size_of::<DeviceInfo>() as u32,
            ..Default::default()
        };
        // SAFETY: dev is initialized to the SDK layout and the set is live.
        if unsafe { SetupDiEnumDeviceInfo(set.0, index, &mut dev) } == 0 {
            return if io::Error::last_os_error().raw_os_error() == Some(ERROR_NO_MORE_ITEMS) {
                found
            } else {
                None
            };
        }
        if !port_name(&set, &mut dev)?.eq_ignore_ascii_case(&port) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let mut instance = [0u16; 256];
        let (mut chars, mut ty, mut bytes, mut arrival) = (0, 0, 0, 0u64);
        // SAFETY: dev was enumerated in this set. Instance capacity is in UTF-16
        // units, property capacity in bytes. FILETIME is two little-endian DWORDs.
        unsafe {
            if SetupDiGetDeviceInstanceIdW(
                set.0,
                &mut dev,
                instance.as_mut_ptr(),
                instance.len() as u32,
                &mut chars,
            ) == 0
                || SetupDiGetDevicePropertyW(
                    set.0,
                    &mut dev,
                    &LAST_ARRIVAL,
                    &mut ty,
                    ptr::addr_of_mut!(arrival).cast(),
                    8,
                    &mut bytes,
                    0,
                ) == 0
                || ty != DEVPROP_TYPE_FILETIME
                || bytes != 8
            {
                return None;
            }
        }
        found = Some(bridge_id(&utf16z(&instance, chars)?, arrival)?);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_binds_instance_and_arrival() {
        let id = r"USB\VID_1A86&PID_55D3\ABC";
        let first = bridge_id(id, 123).unwrap();
        assert_eq!(Some(&first), bridge_id(&id.to_lowercase(), 123).as_ref());
        assert_ne!(first, bridge_id(id, 124).unwrap());
        assert_ne!(first, bridge_id(&id.replace("ABC", "DEF"), 123).unwrap());
        assert!(bridge_id(id, 0).is_none());
        assert!(bridge_id(&id.replace("55D3", "55D4"), 123).is_none());
        assert!(bridge_id(&id.replace("1A86", "1234"), 123).is_none());
    }

    #[test]
    fn rejects_noncanonical_ports() {
        for port in [
            "",
            "COM",
            "COM0",
            "COM057",
            "COM57:",
            "COM57\0",
            "COM-1",
            r"\\.\COM57",
        ] {
            assert_eq!(attachment(port), None);
        }
    }
}
