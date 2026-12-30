import React from "react";
import Button from "../shell/Button.jsx";
import "./device-setting.css";

export default function DeviceSettingActions({ status, alert, pending, dirty, blocked, onUndo, onSave, retryLabel }) {
  return <div className="device-setting-actions">
    <p role={alert ? "alert" : "status"}>{status}</p>
    {dirty && <Button size="small" variant="ghost" disabled={pending} onClick={onUndo}>撤销</Button>}
    <Button variant="primary" size="small" disabled={blocked || (!dirty && !retryLabel) || pending}
      loading={pending} loadingLabel="保存中…" onClick={onSave}>{retryLabel || "保存到设备"}</Button>
  </div>;
}
