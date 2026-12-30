import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { RefreshCw } from "lucide-react";
import Button from "../shell/Button.jsx";
import Card from "../shell/Card.jsx";
import { useExitProtection } from "../lib/exit-protection.js";
import { requestSessionDeviceInventory } from "../component-center/device-inventory.js";
import { bootTarget, listBootComponents, saveBootTarget } from "./boot-target.js";
import { useSettingDraft, useSettingReadback } from "./use-setting-draft.js";
import DeviceSettingActions from "./DeviceSettingActions.jsx";

export default function BootTargetPanel({ usb, wifi, active }) {
  const target = bootTarget(usb, wifi);
  const drafts = useSettingDraft(target, "开机设置尚未保存");
  return <Card id="device-settings-boot" title="开机进入"
    subtitle="设备开机或定时唤醒时自动进入所选界面。组件已移除或无法启动时，会回到宠物主界面。">
    <BootEditor key={target.key || "unavailable"} target={target} drafts={drafts} active={active} />
  </Card>;
}

// The inventory client shares in-flight requests. Use the full normalized
// response for comparisons and the existing boot-target rules for choices.
async function readInventory(target) {
  if (target.reason || (target.wifi && !target.wifi.componentDelivery)) {
    throw Error(target.reason || "当前设备无法通过 Wi-Fi 读取组件，请连接 USB。");
  }
  const [items, live] = await Promise.all([
    listBootComponents(invoke, target),
    requestSessionDeviceInventory(target.inventory, invoke),
  ]);
  const revision = JSON.stringify(live.items.map(({ id, name, version, manifestState }) =>
    [id, name, version, manifestState]).sort(([a], [b]) => a.localeCompare(b)));
  return { items, revision };
}

function BootEditor({ target, active = true, drafts }) {
  const { entry, update } = drafts;
  const { saved = "", confirm, checking, readError, retry, checkBeforeWrite } =
    useSettingReadback(target, entry, bootTarget, Object.is, active);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [inventory, setInventory] = useState(null);
  const [listError, setListError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const saving = useRef(null);

  useLayoutEffect(() => () => saving.current?.abort(), []);
  // The editor is keyed by board and session. Ordinary heartbeats must not trigger a new query.
  useEffect(() => {
    if (!active || target.reason) return;
    let stale = false;
    setInventory(null);
    setListError("");
    readInventory(target).then(next => {
      if (!stale) setInventory(next);
    }).catch(err => {
      if (!stale) setListError(err.message);
    });
    return () => { stale = true; };
  }, [active, target.key, target.wifi?.componentDelivery, refresh]);

  const { reason } = target;
  const items = inventory?.items;
  const loading = checking || (!reason && !items && !listError);
  const dirty = Boolean(entry && entry.id !== saved);
  const needsList = !!entry?.revision && !inventory;
  const changedList = !!entry?.revision && !!inventory && entry.revision !== inventory.revision;
  const conflict = dirty && !loading && !readError && !needsList && (entry.baseline !== saved || changedList);
  const selected = dirty && !loading && !needsList && !readError && !conflict ? entry.id : saved;
  const missing = selected && !items?.some(item => item.id === selected);
  const blocked = Boolean(reason || loading || readError || needsList || conflict || pending || missing);
  useExitProtection(pending ? "正在保存开机设置" : "");
  useLayoutEffect(() => {
    if (entry && !dirty && !checking && !readError) update(null);
  }, [entry, dirty, checking, readError]);

  function edit(id) {
    update(id == null || id === saved ? null : { id, baseline: saved, revision: inventory?.revision,
      label: id ? items?.find(item => item.id === id)?.label || id : "宠物主界面" });
    setError("");
  }

  async function save() {
    if (!dirty || blocked || saving.current) return;
    const request = new AbortController();
    saving.current = request;
    setPending(true);
    setError("");
    try {
      // A status refresh can take several seconds. Check the full inventory
      // last, sharing saveBootTarget's live query right before the bound write.
      await checkBeforeWrite(request.signal);
      if (request.signal.aborted) return;
      const latest = selected ? readInventory(target).catch(() => null) : null;
      const guardedInvoke = async (command, args) => {
        if (command === "usb_set_boot_target" || args?.operation === "setBootTarget") {
          if (selected && (await latest)?.revision !== entry.revision) {
            throw Error("组件列表已变化，请重新核对。");
          }
          if (request.signal.aborted) throw Error("设备连接已改变，未保存开机设置。");
        }
        return invoke(command, args);
      };
      const result = await saveBootTarget(guardedInvoke, target, selected, request.signal);
      if (request.signal.aborted) return;
      confirm(result);
      update(null);
    } catch (err) {
      if (request.signal.aborted) return;
      setError(String(err?.message || err));
      if (selected) setRefresh(n => n + 1);
    } finally {
      if (!request.signal.aborted) {
        saving.current = null;
        setPending(false);
      }
    }
  }

  function statusText() {
    if (reason || readError) return reason || readError;
    if (pending) return "正在等待设备确认…";
    if (checking) return "正在核对设备开机设置…";
    if (loading) return "正在读取设备已安装的组件…";
    const savedLabel = saved ? items?.find(item => item.id === saved)?.label || saved : "宠物主界面";
    if (conflict) return `${changedList ? "设备组件列表" : "设备开机设置"}已变化。设备当前为「${savedLabel}」，草稿为「${entry.label}」。请重新选择或撤销草稿。`;
    if (error) return error;
    if (dirty && !selected && !needsList) return "保存后，设备开机将进入宠物主界面。";
    if (listError) return saved ? listError : `开机进入宠物主界面。${listError}`;
    if (missing) return "所选组件已移除或不可用，请重新选择开机界面。";
    if (dirty) return `尚未保存。设备当前设置为「${savedLabel}」。`;
    if (!items.length) return "开机进入宠物主界面。可在组件中心安装组件后再选择。";
    return `设备已确认，下次开机进入「${savedLabel}」。`;
  }
  return <>
    <div className="boot-target">
      <select className="ui-control" aria-label="开机进入" value={selected}
        disabled={Boolean(reason || pending || loading || readError || needsList)} onChange={event => edit(event.target.value)}>
        <option value="">宠物主界面（默认）</option>
        {missing && <option value={selected} disabled>{selected}（{items ? "不可用" : "待核对"}）</option>}
        {items?.length > 0 && <optgroup label="这台设备已安装的组件">
          {items.map(({ id, label }) => <option key={id} value={id}>{label}</option>)}
        </optgroup>}
      </select>
      <Button size="small" variant="ghost" disabled={Boolean(reason || pending || loading)}
        onClick={() => { setError(""); if (readError) retry(); setRefresh(n => n + 1); }}>
        <RefreshCw size={14} aria-hidden="true" />{readError ? "重新核对" : "刷新列表"}
      </Button>
    </div>
    <DeviceSettingActions status={statusText()} alert={Boolean(conflict || readError || error || listError)} pending={pending}
      dirty={dirty && !checking} blocked={blocked} onUndo={() => edit(null)} onSave={save} />
  </>;
}
