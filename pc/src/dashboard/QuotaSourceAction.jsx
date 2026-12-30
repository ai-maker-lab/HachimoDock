/**
 * [Input] Source choices assigned to this Agent by Rust.
 * [Output] Native source selection and provider sign-in. No renderer-side tokens or account data.
 * [Sync] pc/src/dashboard/.folder.md
 */
import React, { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { hasQuotaPage } from "./agent-quota.js";
import "./quota-source.css";

function StatusLineHelp() {
  const [command, setCommand] = useState("");
  const [notice, setNotice] = useState("");
  async function prepare() {
    try {
      const text = await invoke("agent_quota_claude_command");
      if (!text) throw Error();
      setCommand(text);
      try {
        await navigator.clipboard.writeText(text);
        setNotice("命令已复制");
      } catch {
        setNotice("请选中并复制命令");
      }
    } catch {
      setNotice("无法定位客户端，请检查安装路径");
    }
  }
  return <>
    <p className="agent-quota__extra">将命令填入 Claude Code 的 statusLine.command。已有状态栏时，请保留原命令，将相同输入另送给此命令并追加 --quiet。</p>
    <button className="agent-quota__action" type="button" onClick={prepare}>复制状态栏命令</button>
    {command && <textarea aria-label="状态栏命令" rows={3} readOnly onFocus={e => e.target.select()} value={command} />}
    {notice && <p className="agent-quota__extra" role="status">{notice}</p>}
  </>;
}

export default function QuotaSourceAction({ agentId, quota, onRefresh }) {
  const [chosen, setChosen] = useState(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const { options, selectedSource } = quota;
  const authorizing = connecting || quota.connecting === true;
  const official = hasQuotaPage(agentId, selectedSource, quota.quotaPage);
  if (!options?.length) return null;
  const selection = options.find(o => o.value === chosen);
  async function connect() {
    if (busy || authorizing || !official) return;
    setConnecting(true);
    try {
      // Rust owns the destination, the account window and all data validation.
      await invoke("agent_quota_connect", { agentId });
    } catch {
      // The snapshot contains the safe cancellation or failure message.
    } finally {
      setConnecting(false);
      onRefresh();
    }
  }
  async function apply() {
    if (busy || !selection || chosen === selectedSource) return;
    setBusy(true);
    setError(false);
    try {
      await invoke("agent_quota_set_source", { agentId, source: chosen });
      setChosen(null);
      onRefresh();
    } catch {
      setError(true);
    } finally {
      setBusy(false);
    }
  }
  return <div className="quota-source">
    {official && !selection && <button type="button" disabled={busy || authorizing} className="agent-quota__action"
      onClick={connect}>{authorizing ? quota.quotaPage.waitingLabel : quota.quotaPage.openLabel}</button>}
    <button type="button" disabled={busy || authorizing} aria-expanded={!!selection} className="agent-quota__action"
      onClick={() => {
        setError(false);
        setChosen(selection ? null : selectedSource === "off" ? options[0].value : selectedSource);
      }}>{selection ? "收起来源" : "额度来源"}</button>
    {selection && <>
      <select aria-label="选择额度来源" value={chosen} onChange={e => setChosen(e.target.value)} disabled={busy}>
        {options.map(o => <option key={o.value} value={o.value}>{o.label}</option>)}
      </select>
      <p className="agent-quota__extra">{selection.note}</p>
      {agentId === "claude-code" && chosen === "native" && <StatusLineHelp />}
      {chosen !== selectedSource && <button type="button" disabled={busy} className="agent-quota__action"
        onClick={apply}>{busy ? "正在保存…" : "应用"}</button>}
      {error && <p className="agent-quota__extra" role="alert">无法保存来源，请检查配置目录权限</p>}
    </>}
  </div>;
}
