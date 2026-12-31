import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { deadlineIso, localDateTime, todoMutation, todoDateLabel } from "./local-widget-model.js";
import "./local-data.css";

export default function LocalDataPanel({ source, active = true, onSnapshot, deviceChecklist = false }) {
  const isLocation = source === "location.current";
  const isUsage = source === "agent.usage";
  const isMedia = source === "media.now_playing";
  const isTodos = source === "todos.upcoming";
  const [items, setItems] = useState([]);
  const [snapshot, setSnapshot] = useState(null);
  const [error, setError] = useState("");
  const [pollError, setPollError] = useState("");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [title, setTitle] = useState("");
  const [due, setDue] = useState("");
  const [editing, setEditing] = useState(null);
  const [filter, setFilter] = useState("pending");
  const [query, setQuery] = useState("");
  const [deleting, setDeleting] = useState(null);
  const [mediaEnabled, setMediaEnabled] = useState(false);
  const [mediaSettingsBusy, setMediaSettingsBusy] = useState(false);
  const [mediaSettingsError, setMediaSettingsError] = useState("");
  const epoch = useRef(0);
  const writing = useRef(false);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  useEffect(() => {
    if (!isMedia || !window.__TAURI_INTERNALS__) return undefined;
    let stopped = false;
    invoke("media_now_playing_enabled")
      .then(value => { if (!stopped) setMediaEnabled(Boolean(value)); })
      .catch(error => { if (!stopped) setMediaSettingsError(String(error)); });
    return () => { stopped = true; };
  }, [isMedia]);
  useEffect(() => {
    if (!isTodos) onSnapshot?.({ source, value: pollError ? { ...snapshot, status: "error", message: "数据暂不可用" } : snapshot });
  }, [source, isTodos, snapshot, pollError, onSnapshot]);
  useEffect(() => {
    if (!active) return;
    let stopped = false;
    let timer;
    async function poll() {
      const request = epoch.current;
      if (!writing.current) {
        try {
          const next = isTodos
            ? await invoke("local_tool_execute", { name: "todo_manage", input: { operation: "list", filter: "all" } })
            : await invoke("local_widget_snapshot", { source });
          if (!stopped && request === epoch.current) {
            if (isTodos) setItems(next); else setSnapshot(next);
            setPollError("");
          }
        } catch (e) { if (!stopped && request === epoch.current) setPollError(String(e)); }
        finally { if (!stopped) setLoading(false); }
      }
      if (!stopped) timer = setTimeout(poll, 2000);
    }
    poll();
    return () => { stopped = true; clearTimeout(timer); };
  }, [source, isTodos, active]);
  async function mutate(input, reset = false) {
    if (writing.current) return;
    writing.current = true; ++epoch.current; setBusy(true); setError("");
    try {
      const next = await invoke("local_tool_execute", { name: "todo_manage", input });
      if (mounted.current) {
        setItems(next); setDeleting(null);
        if (reset) { setTitle(""); setDue(""); setEditing(null); }
      }
    } catch (e) { if (mounted.current) setError(String(e)); }
    finally { writing.current = false; if (mounted.current) setBusy(false); }
  }
  async function toggleMediaAccess() {
    if (mediaSettingsBusy) return;
    setMediaSettingsBusy(true);
    setMediaSettingsError("");
    try {
      await invoke("media_now_playing_set_enabled", { enabled: !mediaEnabled });
      if (mounted.current) setMediaEnabled(!mediaEnabled);
    } catch (error) {
      if (mounted.current) setMediaSettingsError(String(error));
    } finally {
      if (mounted.current) setMediaSettingsBusy(false);
    }
  }
  const visible = items.filter(item => (filter === "all" || item.completed === (filter === "completed")) && item.title.includes(query.trim()));
  function submit(event) {
    event.preventDefault();
    try { mutate(todoMutation(editing ? "update" : "add", editing, { title: title.trim(), dueAt: deadlineIso(due) }), true); }
    catch (e) { setError(String(e)); }
  }
  return <section className="local-data-panel" aria-label={isTodos ? "近期待办管理" : isMedia ? "正在播放详情" : isUsage ? "Agent 用量详情" : "电脑状态详情"}>
    <header><h4>{isTodos ? "近期待办" : isMedia ? "正在播放" : isLocation ? "共享位置" : isUsage ? "Agent 用量" : "电脑状态"}</h4><span>{isTodos ? `${items.filter(i => !i.completed).length} 项未完成` : isLocation ? "城市级位置" : "每 2 秒更新"}</span></header>
    <p>{isTodos ? (deviceChecklist?"与设备、实时对话共用一份待办。设备每页显示 5 项，可点选全文、确认完成和撤销；切换筛选查看已完成事项，最多保存 500 项。修改后会自动刷新设备，断线时不会冒充操作成功。":"进入设备实时对话后，可以说“添加待办：明天下午三点交报告”“把交报告改到周五”或“完成买牛奶”。也可在这里管理；设备优先显示未完成事项，最多 20 项，蓝色未完成、绿色已完成。退出实时对话后同步设备列表。") : isMedia ? "读取 Windows 系统媒体会话中的歌曲信息，仅用于本机组件和已连接设备。默认关闭。" : isLocation ? "与宠物对话共用设置页里的城市。IP 位置是估算，VPN 可能影响结果；可到设置手动校正或关闭。" : isUsage ? "显示今日累计 Token 和近 60 秒的增量。数据来自能上报用量的 Agent。" : "请保持 Pet Manager 运行，通过 USB 或受信 Wi-Fi 同步。设备首页显示当前负载，下一页显示可用内存、交换空间与本次运行的 CPU 采样峰值。网络速率合计所有接口，包含虚拟接口。"}</p>
    {isMedia && <div className="local-data-setting">
      <label><input type="checkbox" checked={mediaEnabled} disabled={mediaSettingsBusy} onChange={toggleMediaAccess} /> 允许读取系统正在播放</label>
      <p className="local-data-footnote">开关作用于本机所有使用 `media.now_playing` 的组件。关闭后组件显示备用状态，不会读取歌曲信息。</p>
      {mediaSettingsError && <p role="alert">{mediaSettingsError}</p>}
    </div>}
    {(error || pollError) && <p role="alert" className="local-data-error">{error || pollError}</p>}
    {loading && <p role="status">正在读取…</p>}
    {!isTodos && snapshot?.message && <p role="status">{snapshot.message}</p>}
    {isTodos ? <>
      <form onSubmit={submit} className="local-todo-form">
        <label>待办内容<input required maxLength={120} value={title} onChange={e => setTitle(e.target.value)} placeholder="例如：准备周会材料" disabled={busy} /></label>
        <label>截止时间（可不填）<input type="datetime-local" value={due} onChange={e => setDue(e.target.value)} disabled={busy} /></label>
        <button type="submit" disabled={busy || loading || !title.trim()}>{busy ? "保存中…" : editing ? "保存修改" : "添加待办"}</button>
        {editing && <button type="button" disabled={busy} onClick={() => { setEditing(null); setTitle(""); setDue(""); }}>取消编辑</button>}
      </form>
      <div className="local-todo-filters"><select aria-label="待办筛选" value={filter} onChange={e => setFilter(e.target.value)}><option value="pending">未完成</option><option value="completed">已完成</option><option value="all">全部</option></select><input aria-label="搜索待办" placeholder="搜索待办" value={query} onChange={e => setQuery(e.target.value)} /></div>
      {!loading && !visible.length && <p className="local-data-empty">{items.length ? "没有符合条件的待办" : "还没有待办，添加一项开始吧"}</p>}
      <ul className="local-todo-list">{visible.map(item => <li key={item.id}>
        <label className="local-todo-check"><input type="checkbox" checked={item.completed} disabled={busy || editing?.id === item.id} aria-label={`${item.completed ? "恢复" : "完成"}${item.title}`} onChange={() => mutate(todoMutation(item.completed ? "reopen" : "complete", item))} /></label>
        <div className="local-todo-content"><strong className={item.completed ? "is-done" : "is-pending"}>{item.title}</strong><small>{todoDateLabel(item.dueAt)} · {item.completed ? "已完成" : item.dueAt && new Date(item.dueAt) < new Date() ? "已逾期" : "待完成"}</small></div>
        {deleting?.id === item.id ? <div className="local-todo-actions"><span>删除这项？</span><button disabled={busy} onClick={() => mutate(todoMutation("delete", deleting))}>确认删除</button><button disabled={busy} onClick={() => setDeleting(null)}>取消</button></div> : <div className="local-todo-actions"><button disabled={busy} onClick={() => { setEditing(item); setTitle(item.title); setDue(localDateTime(item.dueAt)); }}>编辑</button><button disabled={busy || editing?.id === item.id} onClick={() => setDeleting(item)}>删除</button></div>}
      </li>)}</ul>
      <p className="local-data-footnote">保存在这台电脑，不跨电脑同步。截止时间用于排序与展示，暂不提供到点提醒。实时对话会把完成请求所需的待办内容发送给你配置的大模型。</p>
    </> : <div className="local-metrics">{snapshot?.rows?.map(row => <div key={row.id}><span>{row.label}</span><strong>{row.value}</strong><small>{row.detail || row.meta}</small></div>)}</div>}
  </section>;
}
