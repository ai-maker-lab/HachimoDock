//! Shared policy for the bundled USB and paired Wi-Fi firmware offers.
//! A preview never authorizes a write. Each installer checks the live target,
//! selected image, version and rollback record again immediately before use.
use std::cmp::Ordering as VersionOrdering;

fn parse_firmware_version(value: &str) -> Option<Vec<u64>> {
    let normalized = value.trim().trim_start_matches(['v', 'V']);
    let core = normalized
        .split_once('-')
        .map_or(normalized, |(core, _)| core);
    let parts = core
        .split('.')
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    Some(parts)
}

/// Build revision `-rNNN` of a P4 label (`0.7.103-p4-r144`, `0.7.103-p4-r142-framework`).
/// Labels without one count as revision 0, so a revisioned build of the same numeric
/// core is newer than an unrevisioned one.
pub fn parse_firmware_revision(value: &str) -> u64 {
    value
        .trim()
        .split('-')
        .skip(1)
        .find_map(|segment| {
            let digits = segment.strip_prefix('r')?;
            if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            digits.parse::<u64>().ok()
        })
        .unwrap_or(0)
}

pub fn compare_firmware_versions(
    left: &str,
    right: &str,
) -> Result<VersionOrdering, String> {
    let mut left_parts = parse_firmware_version(left)
        .ok_or_else(|| format!("invalid device firmware version: {left}"))?;
    let mut right_parts = parse_firmware_version(right)
        .ok_or_else(|| format!("invalid bundled firmware version: {right}"))?;
    let width = left_parts.len().max(right_parts.len());
    left_parts.resize(width, 0);
    right_parts.resize(width, 0);
    Ok(left_parts
        .cmp(&right_parts)
        .then_with(|| parse_firmware_revision(left).cmp(&parse_firmware_revision(right))))
}

#[derive(Debug, Clone, Copy)]
pub enum Link {
    Usb,
    Wifi {
        supported: bool,
        trusted: bool,
        usb_busy: bool,
    },
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Disposition {
    Unknown,
    Latest,
    Blocked,
    NeedsUsb,
    UsbBusy,
    NeedsTrust,
    Update,
}

pub fn disposition(
    current: &str,
    bundled: Option<&str>,
    blocked: bool,
    link: Link,
) -> Disposition {
    use Disposition::*;
    match bundled.and_then(|version| compare_firmware_versions(current, version).ok()) {
        None => Unknown,
        Some(VersionOrdering::Greater | VersionOrdering::Equal) => Latest,
        Some(VersionOrdering::Less) if blocked => Blocked,
        Some(VersionOrdering::Less) => match link {
            Link::Wifi {
                supported: false, ..
            } => NeedsUsb,
            Link::Wifi { usb_busy: true, .. } => UsbBusy,
            Link::Wifi { trusted: false, .. } => NeedsTrust,
            _ => Update,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{disposition, Disposition::*, Link};

    #[test]
    fn usb_and_wifi_use_one_version_policy_including_revision_and_build_metadata() {
        for board in ["wifi6", "pico"] {
            let bundled = format!("0.7.148-p4-r349-{board}");
            for link in [
                Link::Usb,
                Link::Wifi {
                    supported: true,
                    trusted: true,
                    usb_busy: false,
                },
            ] {
                let preview = |current: &str| disposition(current, Some(&bundled), false, link);
                assert_eq!(preview(&format!("{bundled}+abcdef012345")), Latest);
                assert_eq!(preview(&bundled.replace("r349", "r348")), Update);
                assert_eq!(preview(&bundled.replace("r349", "r350")), Latest);
                assert_eq!(preview("unknown"), Unknown);
                assert_eq!(
                    disposition("0.7.9", Some("v0.7.29-p4"), false, link),
                    Update
                );
                assert_eq!(disposition(&bundled, None, false, link), Unknown);
                assert_eq!(disposition(&bundled, Some(""), false, link), Unknown);
                assert_eq!(
                    disposition("9007199254740992", Some("9007199254740993"), false, link),
                    Update
                );
                assert_eq!(
                    disposition("18446744073709551616", Some("1"), false, link),
                    Unknown
                );
                assert_eq!(disposition("1", Some("2"), true, link), Blocked);
                assert_eq!(disposition("2", Some("2"), true, link), Latest);
            }
        }
    }

    #[test]
    fn wireless_offers_obey_capabilities_trust_and_usb_lease() {
        let preview = |supported, trusted, usb_busy| {
            disposition(
                "1",
                Some("2"),
                false,
                Link::Wifi {
                    supported,
                    trusted,
                    usb_busy,
                },
            )
        };
        assert_eq!(preview(false, true, false), NeedsUsb);
        assert_eq!(preview(true, true, true), UsbBusy);
        assert_eq!(preview(true, false, true), UsbBusy);
        assert_eq!(preview(true, false, false), NeedsTrust);
        assert_eq!(preview(true, true, false), Update);
        assert_eq!(serde_json::to_value(UsbBusy).unwrap(), "usbBusy");
    }
}
