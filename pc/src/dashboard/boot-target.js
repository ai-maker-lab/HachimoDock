import { inventoryTargetKey, requestSessionDeviceInventory } from "../component-center/device-inventory.js";
import { deviceSettingTarget, writeDeviceSetting } from "./device-setting.js";

// The empty id is the pet screen. All other values use the device's component ID format.
const isComponentId = id => typeof id === "string" && /^[a-z][a-z0-9_-]{0,46}$/.test(id);

export function bootTarget(usb, wifi) {
  const target = deviceSettingTarget(usb, wifi, "设置开机界面", "bootTarget", "p4-boot-target-v1");
  if (target.reason) return target;
  const componentId = target.capabilities.bootTargetValue?.componentId;
  if (componentId !== "" && !isComponentId(componentId)) {
    return { reason: "未读取到有效的开机设置，请重新连接设备。" };
  }
  const { boardDeviceId, bootId, connectionId } = target;
  const inventory = target.wifi
    ? { transport: "wifi", boardDeviceId, bootId, association: target.wifi.componentTarget.association,
        controlTrusted: true, panelControl: true }
    : { transport: "usb", boardDeviceId, bootId, connectionId };
  return { ...target, componentId, inventory };
}

export async function listBootComponents(invoke, target) {
  if (target.reason) throw new Error(target.reason);
  if (target.wifi && target.wifi.componentDelivery !== true) {
    throw new Error("当前设备无法通过 Wi-Fi 读取组件，请连接 USB。");
  }
  // Use the component center's live request, never its stale display cache or a local catalog.
  const inventory = await requestSessionDeviceInventory(target.inventory, invoke);
  if (inventory.freshness !== "live" || inventory.scope !== inventoryTargetKey(target.inventory)
      || inventory.warnings.some(warning => warning.includes("inventory-incomplete"))) {
    throw new Error("未能读取完整的设备组件列表，请刷新重试。");
  }
  const installed = inventory.items.filter(item => isComponentId(item.id) && item.manifestState === "valid");
  const labels = installed.map(item => item.name.trim() || item.id);
  return installed.map(({ id }, index) => {
    const label = labels[index];
    return { id, label: labels.indexOf(label) === labels.lastIndexOf(label) ? label : `${label}（${id}）` };
  });
}

export async function saveBootTarget(invoke, target, componentId, signal) {
  if (target.reason) throw new Error(target.reason);
  if (signal?.aborted) throw new Error("设备连接已改变，未保存开机设置。");
  // A component can be removed while the page is open. Restoring the pet never needs a catalog.
  if (componentId !== "") {
    if (!isComponentId(componentId)) throw new Error("请选择这台设备已安装的组件。");
    const items = await listBootComponents(invoke, target);
    if (!items.some(item => item.id === componentId)) {
      throw new Error("所选组件已移除或不可用，请重新选择。");
    }
  }
  if (signal?.aborted) throw new Error("设备连接已改变，未保存开机设置。");
  const reply = await writeDeviceSetting(invoke, target, "usb_set_boot_target", "setBootTarget", { componentId });
  if (reply?.componentId !== componentId) throw new Error("设备未确认保存，请重新连接后核对开机设置。");
  return componentId;
}
