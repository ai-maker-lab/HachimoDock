import React, { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Button from "../shell/Button";
import "./wasm-config.css";

function utf8Bytes(str) {
  return new TextEncoder().encode(str || "").length;
}

function initialValues(fields, slotMap) {
  const out = {};
  for (const field of fields) {
    const raw = slotMap?.[String(field.slot)];
    if (field.type === "multi_select") {
      if (typeof raw === "string") {
        out[field.id] = raw.split(",").filter(Boolean);
      } else if (Array.isArray(field.default)) {
        out[field.id] = field.default.map(String);
      } else {
        out[field.id] = [];
      }
    } else if (field.type === "toggle") {
      if (raw === "1" || raw === "true") out[field.id] = true;
      else if (raw === "0" || raw === "false") out[field.id] = false;
      else out[field.id] = raw === "" ? null : Boolean(field.default);
    } else if (typeof raw === "string") {
      out[field.id] = raw;
    } else {
      out[field.id] = typeof field.default === "string" ? field.default : "";
    }
  }
  return out;
}

export default function WasmConfigPanel({ component, boardDeviceId = "" }) {
  const config = component?.wasmConfig;
  const fields = useMemo(
    () => (Array.isArray(config?.fields) ? config.fields : []),
    [config]
  );
  const slotNumbers = useMemo(() => fields.map((f) => Number(f.slot)), [fields]);

  const layout = useMemo(() => JSON.stringify(fields.map(({ id, type, slot, options }) =>
    [slot, id, type, Array.isArray(options) ? options.map(option => option?.value).sort() : null]
  ).sort(([a], [b]) => a - b)), [fields]);

  const [values, setValues] = useState(() => initialValues(fields, {}));
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [localDraft, setLocalDraft] = useState(null);
  const [deviceSynced, setDeviceSynced] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [transport, setTransport] = useState("offline");
  const [status, setStatus] = useState("");
  const [isError, setIsError] = useState(false);

  const loadFromHost = useCallback(async () => {
    if (!component?.id || !slotNumbers.length) return;
    setLoading(true);
    setLoaded(false);
    setStatus("");
    try {
      const res = await invoke("wasm_component_config_read", {
        widgetId: component.id, layout,
        slots: slotNumbers,
        expectedBoardDeviceId: boardDeviceId || null,
      });
      const slots = res?.slots || {};
      setValues(initialValues(fields, slots));
      const local = res?.localSlots;
      const hasDraft = res?.deviceSynced && local && fields.some(field =>
        Object.hasOwn(local, field.slot) && local[field.slot] !== (slots[field.slot] ?? ""));
      setLocalDraft(hasDraft ? { ...slots, ...local } : null);
      setLoaded(true);
      setDeviceSynced(Boolean(res?.deviceSynced));
      setTransport(res?.transport || "offline");
      setStatus(res?.deviceSynced ? "已从设备读取当前配置" : boardDeviceId
        ? "当前显示本机配置。重新读取设备成功后即可同步。" : "当前显示本机配置");
      setIsError(false);
    } catch (err) {
      setStatus(String(err || "读取组件配置失败"));
      setIsError(true);
    } finally {
      setLoading(false);
    }
  }, [boardDeviceId, component?.id, fields, slotNumbers, layout]);

  useEffect(() => {
    loadFromHost();
  }, [loadFromHost]);

  if (!config || config.engine !== "p4-wasm-config-v1" || !fields.length) return null;

  const toggleMulti = (field, optValue) => {
    setValues((prev) => {
      const current = Array.isArray(prev[field.id]) ? prev[field.id] : [];
      const exists = current.includes(optValue);
      if (exists) {
        return { ...prev, [field.id]: current.filter((v) => v !== optValue) };
      }
      const maxSelect = field.maxSelect ?? field.options?.length ?? 64;
      if (current.length >= maxSelect) {
        setStatus(`「${field.label}」最多选择 ${maxSelect} 项，请先取消一项再选`);
        setIsError(true);
        return prev;
      }
      setStatus("");
      setIsError(false);
      return { ...prev, [field.id]: [...current, optValue] };
    });
  };

  const handleSave = async () => {
    const slotPayload = {};
    for (const field of fields) {
      const v = values[field.id];
      if (field.type === "text") {
        const text = typeof v === "string" ? v.trim() : "";
        const maxB = field.maxBytes || 128;
        if (utf8Bytes(text) > maxB) {
          setStatus(`「${field.label}」超过 ${maxB} 字节上限`);
          setIsError(true);
          return;
        }
        slotPayload[String(field.slot)] = text;
      } else if (field.type === "multi_select") {
        const arr = Array.isArray(v) ? v : [];
        const minS = field.minSelect || 0;
        const maxS = field.maxSelect ?? field.options?.length ?? 64;
        if (arr.length > 0 && (arr.length < minS || arr.length > maxS)) {
          setStatus(
            minS === maxS
              ? `「${field.label}」需要选择正好 ${minS} 项（或全部清空使用设备默认）`
              : `「${field.label}」需要选择 ${minS}–${maxS} 项`
          );
          setIsError(true);
          return;
        }
        if (utf8Bytes(arr.join(",")) > 512) {
          setStatus(`「${field.label}」选项合计超过 512 字节，请减少选择`);
          setIsError(true);
          return;
        }
        slotPayload[String(field.slot)] = arr.join(",");
      } else if (field.type === "toggle") {
        slotPayload[String(field.slot)] = v === null ? "" : v ? "1" : "0";
      } else {
        slotPayload[String(field.slot)] = typeof v === "string" ? v : "";
      }
    }
    setSaving(true);
    setStatus("");
    setIsError(false);
    try {
      const res = await invoke("wasm_component_config_save", {
        widgetId: component.id, layout,
        slots: slotPayload,
        expectedBoardDeviceId: deviceSynced ? boardDeviceId : null,
      });
      setLocalDraft(null);
      setDeviceSynced(Boolean(res?.deviceSynced));
      setStatus(res?.message || "已保存组件配置");
      setIsError(false);
    } catch (err) {
      setStatus(String(err || "保存组件配置失败"));
      setIsError(true);
    } finally {
      setSaving(false);
    }
  };

  const handleReset = async () => {
    const emptySlots = {};
    for (const field of fields) emptySlots[String(field.slot)] = "";
    setSaving(true);
    try {
      const res = await invoke("wasm_component_config_save", {
        widgetId: component.id, layout,
        slots: emptySlots,
        expectedBoardDeviceId: deviceSynced ? boardDeviceId : null,
      });
      setValues(initialValues(fields, emptySlots));
      setLocalDraft(null);
      setDeviceSynced(Boolean(res?.deviceSynced));
      setStatus(res?.deviceSynced ? "设备已恢复默认设置" : "已清除本机覆盖项，设备端默认设置尚未确认");
      setIsError(false);
    } catch (err) {
      setStatus(String(err || "恢复默认失败"));
      setIsError(true);
    } finally {
      setSaving(false);
    }
  };

  const fieldsDisabled = saving || loading || !loaded;
  const liveBadge = deviceSynced
    ? `已连接（${transport === "wifi" ? "Wi-Fi" : "USB"}）· 保存实时同步`
    : "可选增强 · 设备端可独立运行";

  return (
    <section className="wasm-config-panel" aria-label={config.title || "组件快捷配置"}>
      <div className="wasm-config-panel__head">
        <div>
          <h4>{config.title || "组件快捷配置（可选）"}</h4>
          <p>
            {config.note ||
              "设备端无需电脑即可独立使用；在这里填写或勾选后可实时同步到设备。"}
          </p>
        </div>
        <span className={`wasm-config-panel__badge${deviceSynced ? " is-live" : ""}`}>
          {liveBadge}
        </span>
      </div>

      {localDraft && <Button variant="ghost" size="small" disabled={fieldsDisabled} onClick={() => {
        setValues(initialValues(fields, localDraft));
        setStatus(`已载入本机配置，请核对内容。保存后将同步到设备 ${boardDeviceId}`);
      }}>载入本机配置</Button>}

      <div className="wasm-config-panel__fields">
        {fields.map((field) => {
          if (field.type === "text") {
            const val = values[field.id] || "";
            const maxB = field.maxBytes || 128;
            return (
              <div className="wasm-config-panel__field" key={field.id}>
                <label htmlFor={`wasm-cfg-${field.id}`}>
                  <span>{field.label}</span>
                  <small>
                    {utf8Bytes(val)} / {maxB} 字节
                  </small>
                </label>
                <input
                  id={`wasm-cfg-${field.id}`}
                  className="wasm-config-panel__input"
                  type="text"
                  value={val}
                  placeholder={field.placeholder || ""}
                  disabled={fieldsDisabled}
                  onChange={(e) => {
                    setValues((prev) => ({ ...prev, [field.id]: e.target.value }));
                  }}
                />
              </div>
            );
          }
          if (field.type === "select") {
            return (
              <div className="wasm-config-panel__field" key={field.id}>
                <label htmlFor={`wasm-cfg-${field.id}`}>
                  <span>{field.label}</span>
                </label>
                <select
                  id={`wasm-cfg-${field.id}`}
                  className="wasm-config-panel__select"
                  value={values[field.id] || ""}
                  disabled={fieldsDisabled}
                  onChange={(e) =>
                    setValues((prev) => ({ ...prev, [field.id]: e.target.value }))
                  }
                >
                  <option value="">跟随设备端默认</option>
                  {(field.options || []).map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            );
          }
          if (field.type === "multi_select") {
            const selected = Array.isArray(values[field.id]) ? values[field.id] : [];
            const targetHint =
              field.minSelect && field.maxSelect && field.minSelect === field.maxSelect
                ? `已选 ${selected.length} / ${field.maxSelect} 项`
                : `已选 ${selected.length} 项`;
            return (
              <div className="wasm-config-panel__field" key={field.id}>
                <label>
                  <span>{field.label}</span>
                  <small>{targetHint}</small>
                </label>
                <div className="wasm-config-panel__chips">
                  {(field.options || []).map((opt) => {
                    const active = selected.includes(opt.value);
                    return (
                      <button
                        type="button"
                        key={opt.value}
                        aria-pressed={active}
                        className={`wasm-config-panel__chip${active ? " is-active" : ""}`}
                        disabled={fieldsDisabled}
                        onClick={() => toggleMulti(field, opt.value)}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          }
          if (field.type === "toggle") {
            return (
              <div className="wasm-config-panel__field" key={field.id}>
                <label className="wasm-config-panel__toggle">
                  <input
                    type="checkbox"
                    checked={Boolean(values[field.id] ?? field.default)}
                    disabled={fieldsDisabled}
                    onChange={(e) =>
                      setValues((prev) => ({ ...prev, [field.id]: e.target.checked }))
                    }
                  />
                  <span>{field.label}</span>
                </label>
              </div>
            );
          }
          return null;
        })}
      </div>

      <div className="wasm-config-panel__actions">
        <Button variant="primary" size="small" onClick={handleSave} disabled={fieldsDisabled}>
          {saving ? "保存中..." : deviceSynced ? "保存并同步到设备" : "保存到本机"}
        </Button>
        <Button variant="ghost" size="small" onClick={loadFromHost} disabled={saving || loading}>
          重新读取
        </Button>
        <Button variant="ghost" size="small" onClick={handleReset} disabled={fieldsDisabled}>
          恢复设备默认
        </Button>
      </div>
      {status && (
        <p className={`wasm-config-panel__status${isError ? " is-error" : ""}`} role="status">
          {status}
        </p>
      )}
    </section>
  );
}
