// Version comparison and upgrade eligibility live in Rust firmware_policy.
// Only the verified completion for this exact connection can override a preview.
export function currentFirmwareCompletion(usb, completed) {
  return usb.connected === true && usb.runtime === "esp-p4" && usb.boardDeviceId && usb.connectionId
    && completed?.boardDeviceId === usb.boardDeviceId && completed.connectionId === usb.connectionId
    ? completed : null;
}
