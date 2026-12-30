//! Read-only desktop device projection. The USB manager owns USB/BLE handshakes
//! and authenticated LAN observations. Snapshots never confer write authority.
use crate::{lan_agent, usb_serial::UsbSerialManager, DesktopUsbStatus};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};

use hachimi_core::route::{select_route, Route};

pub(crate) fn observed_route(
    usb: &UsbSerialManager,
    status: &crate::usb_serial::UsbConnectionStatus,
) -> Route {
    select_route(
        status.connected.then_some((
            status.transport.as_str(),
            status.board_device_id.as_str(),
            status.boot_id.as_str(),
            status.connection_id.as_str(),
        )),
        usb.paired_wifi_identity(),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DirectStatus {
    #[serde(flatten)]
    link: DesktopUsbStatus,
    needs_font_check: bool,
}

#[derive(Serialize)]
pub(crate) struct DeviceSnapshot {
    // Decimal string, just like 64-bit native connection IDs.
    generation: String,
    route: Route,
    direct: DirectStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    lan: Option<lan_agent::ConnectionSnapshot>,
}

/// Direct refreshes are local, even during a slow LAN query. When asked for a
/// paired status, perform the existing authenticated read first, then sample
/// the current link so a USB hot-plug during the read wins the same snapshot.
#[tauri::command]
pub(crate) async fn device_connection_snapshot(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, UsbSerialManager>,
    refresh_wifi: bool,
) -> Result<DeviceSnapshot, String> {
    static GENERATION: AtomicU64 = AtomicU64::new(1);
    let lan = if refresh_wifi {
        Some(lan_agent::lan_connection_snapshot(app, usb_manager.clone()).await?)
    } else {
        None
    };
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed).to_string();
    let link = crate::usb_get_status(usb_manager.clone()).await?;
    let status = &link.status;
    let route = observed_route(usb_manager.inner(), status);
    let needs_font_check = crate::shared_font::supports(&status.firmware);
    Ok(DeviceSnapshot {
        generation,
        route,
        direct: DirectStatus {
            link,
            needs_font_check,
        },
        lan,
    })
}
