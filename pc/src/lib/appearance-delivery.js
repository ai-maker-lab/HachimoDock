// Each source edit publishes a fresh immutable video path. Bind the whole
// appearance to those paths, not the currently selected action in the detail view.
export function appearanceMediaVersion(record) {
  return JSON.stringify([record.id, record.families.map(row =>
    [row.family, row.ok, row.videoPath || "", row.audioPath || ""])]);
}

export function appearanceTarget(usb, wifi, boundBoard) {
  if (usb?.connected) {
    if (!usb.boardDeviceId || !usb.connectionId || (boundBoard && boundBoard !== usb.boardDeviceId)) return null;
    return { transport: "usb", boardDeviceId: usb.boardDeviceId, connectionId: usb.connectionId,
      bootId: usb.bootId || usb.capabilities?.debugBootId || "" };
  }
  if (wifi?.wifiConnected !== true || wifi.controlTrusted !== true
      || !(Number.isSafeInteger(wifi.appearanceCapacity) && wifi.appearanceCapacity > 0)
      || !/^p4-[0-9a-f]{12}$/.test(wifi.boardDeviceId || "") || !/^[0-9a-f]{16}$/.test(wifi.bootId || "")
      || (boundBoard && boundBoard !== wifi.boardDeviceId)) return null;
  return { transport: "wifi", boardDeviceId: wifi.boardDeviceId, bootId: wifi.bootId };
}

// Detail and recovery actions participate in the provider's one operation.
// The view can disappear while the provider still owns the verified result.
export async function deliverAppearance(apply, target, appearance, requestId, inline) {
  if (!target || !appearance?.id || !requestId) throw new Error("形象传输目标无效。");
  const { notice } = await apply(appearance, { expectedTarget: target, requestId, inline });
  return notice;
}

export function wifiAppearanceProgress(event, owner) {
  if (!owner.requestId || event?.requestId !== owner.requestId
      || event.boardDeviceId !== owner.boardDeviceId || event.bootId !== owner.bootId) return null;
  if (event.stage === "activating") {
    return { text: "正在激活设备上已有的形象…", indeterminate: true };
  }
  if (event.stage === "preparing_slot") {
    return { text: "正在准备设备形象存储槽…", indeterminate: true };
  }
  if (event.stage === "preparing_storage") {
    return { text: "设备正在准备形象存储空间…", indeterminate: true };
  }
  if (event.stage === "verifying_assets") {
    return { text: "素材已传完，正在校验并激活…", indeterminate: true };
  }
  if (event.stage === "preparing") {
    const text = event.reason === "different_pack"
      ? "设备自定义槽中的素材包与所选版本不同，正在核对待传素材…"
      : "设备尚未缓存所选素材包，正在核对待传素材…";
    return { text, indeterminate: true };
  }
  const { bytesSent, bytesTotal } = event;
  if (event.stage !== "transferring" || !Number.isSafeInteger(bytesSent)
      || !Number.isSafeInteger(bytesTotal) || bytesSent <= 0 || bytesSent > bytesTotal) return null;
  if (bytesSent === bytesTotal) return { text: "素材已传完，正在校验并激活…", indeterminate: true };
  return { text: "正在通过 Wi-Fi 传输形象…", bytesSent, bytesTotal,
    percent: Math.floor(bytesSent / bytesTotal * 100) };
}
