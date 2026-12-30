//! Desktop write boundary. The UI supplies the exact target it reviewed.
//! Each operation selects one native transport once. A failed or uncertain
//! commit is returned unchanged, never retried through another link.
use crate::{
    device_snapshot::observed_route,
    lan_agent::{component, ota},
    usb_serial::{ComponentCenterTitle, FirmwareUpdateResult, UsbSerialManager},
    InstallClawpkgInput, InstallClawpkgResult,
};
use hachimi_core::route::{Route, Transport, WriteOperation};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const TARGET_CHANGED: &str = "目标设备或连接已变化，请刷新后重新确认。";

fn checked_route(
    usb: &UsbSerialManager,
    target: &Route,
    operation: WriteOperation,
) -> Result<Route, String> {
    let route = observed_route(usb, &usb.link_status());
    route
        .accepts_write(target, operation)
        .then_some(route)
        .ok_or_else(|| TARGET_CHANGED.to_owned())
}

// A missing or malformed file selection must never select the bundled image.
#[derive(Deserialize)]
#[serde(tag = "source", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum FirmwareImage {
    Bundled {},
    File { path: String },
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum FirmwareReceipt {
    Usb(FirmwareUpdateResult),
    Wifi(ota::WirelessUpdateResult),
}

#[tauri::command]
pub(crate) async fn device_update_firmware(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, UsbSerialManager>,
    target: Route,
    image: FirmwareImage,
    update_id: String,
    confirmed_board_model: Option<String>,
) -> Result<FirmwareReceipt, String> {
    uuid::Uuid::parse_str(&update_id).map_err(|_| "固件升级任务标识无效。")?;
    let route = checked_route(usb_manager.inner(), &target, WriteOperation::Firmware)?;
    let board = route.board_device_id;
    match route.transport {
        Transport::Usb => match image {
            FirmwareImage::Bundled {} => crate::usb_update_bundled_firmware(
                app,
                usb_manager,
                board,
                route.connection_id,
                confirmed_board_model,
                Some(update_id),
            )
            .await
            .map(FirmwareReceipt::Usb),
            FirmwareImage::File { path } => crate::usb_update_firmware(
                app,
                usb_manager,
                path,
                board,
                route.connection_id,
                Some(update_id),
                confirmed_board_model,
            )
            .await
            .map(FirmwareReceipt::Usb),
        },
        Transport::Wifi if confirmed_board_model.is_none() => match image {
            FirmwareImage::Bundled {} => ota::lan_update_bundled_firmware(
                app,
                board,
                route.boot_id,
                Some(update_id),
                usb_manager,
            )
            .await
            .map(FirmwareReceipt::Wifi),
            FirmwareImage::File { path } => ota::lan_update_firmware_file(
                app,
                board,
                route.boot_id,
                path,
                update_id,
                usb_manager,
            )
            .await
            .map(FirmwareReceipt::Wifi),
        },
        _ => Err(TARGET_CHANGED.into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WirelessPreview {
    id: String,
    digest: String,
    expected_association: Option<u32>,
    expected_installed_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ComponentInstall {
    target: Route,
    clawpkg_path: String,
    expected_version_hash: Option<String>,
    footer_override: Option<String>,
    center_title: Option<ComponentCenterTitle>,
    binding_overrides: Option<HashMap<String, String>>,
    preview: Option<WirelessPreview>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum InstallReceipt {
    Direct(InstallClawpkgResult),
    Wifi(serde_json::Value),
}

#[tauri::command]
pub(crate) async fn device_install_component(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, UsbSerialManager>,
    input: ComponentInstall,
) -> Result<InstallReceipt, String> {
    let route = checked_route(
        usb_manager.inner(),
        &input.target,
        WriteOperation::Component,
    )?;
    match (route.transport, input.preview) {
        (Transport::Usb | Transport::Ble, None) => {
            let direct = InstallClawpkgInput {
                clawpkg_path: input.clawpkg_path,
                expected_board_device_id: Some(route.board_device_id),
                expected_connection_id: Some(route.connection_id),
                expected_version_hash: input.expected_version_hash,
                footer_override: input.footer_override,
                center_title: input.center_title,
                binding_overrides: input.binding_overrides.unwrap_or_default(),
            };
            crate::install_clawpkg_over_usb(app, usb_manager, direct)
                .await
                .map(InstallReceipt::Direct)
        }
        (Transport::Wifi, Some(preview)) if input.footer_override.is_none() => {
            component::lan_component_install(
                input.clawpkg_path,
                preview.id,
                preview.digest,
                route.board_device_id,
                route.boot_id,
                preview.expected_association,
                preview.expected_installed_version,
                input.expected_version_hash,
                input.binding_overrides,
                input.center_title,
                usb_manager,
            )
            .await
            .map(InstallReceipt::Wifi)
        }
        _ => Err(TARGET_CHANGED.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn image_source_is_explicit_and_exclusive() {
        assert!(from_value::<FirmwareImage>(json!({"source": "bundled"})).is_ok());
        assert!(
            from_value::<FirmwareImage>(json!({"source": "file", "path": "firmware.bin"})).is_ok()
        );
        for invalid in [
            json!({}),
            json!({"source": "file"}),
            json!({"source": "bundled", "path": "firmware.bin"}),
        ] {
            assert!(from_value::<FirmwareImage>(invalid).is_err());
        }
    }

    #[test]
    fn wireless_install_keeps_reviewed_identity_and_package_constraints() {
        let mut request = json!({
            "target": { "transport":"wifi", "boardDeviceId":"p4-a", "connectionId":"", "bootId":"1234567890abc123" },
            "clawpkgPath":"test.clawpkg", "expectedVersionHash":"version-hash",
            "preview":{"id":"test", "digest":"reviewed", "expectedAssociation":0, "expectedInstalledVersion":"2.0.0"}
        });
        let input = from_value::<ComponentInstall>(request.clone()).unwrap();
        let preview = input.preview.unwrap();
        assert_eq!(preview.expected_association, Some(0));
        assert_eq!(preview.expected_installed_version.as_deref(), Some("2.0.0"));
        assert_eq!(preview.digest, "reviewed");
        assert_eq!(input.expected_version_hash.as_deref(), Some("version-hash"));
        request["preview"].as_object_mut().unwrap().remove("digest");
        assert!(from_value::<ComponentInstall>(request).is_err());
    }
}
