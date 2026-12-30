import { secretInputProps } from "./lib/secret-input.js";
import { useExitProtection } from "./lib/exit-protection.js";
import { pollWhileVisible } from "./lib/visible-poll.js";
/** Smart home: account consent, capability-driven controls, approval queue and execution receipts. */
import { useDialogFocus } from "./component-center/use-dialog-focus.js";
import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Home, RefreshCw, ShieldCheck, Lightbulb, MessageCircle, X, Plus, ArrowUp, Trash2 } from "lucide-react";
import PageShell from "./shell/PageShell.jsx";
import Card from "./shell/Card.jsx";
import { HOME_STATUSES, executionRows, visibleDevices, stepLabel, parsePropertyValue } from "./lib/smart-home.js";
import "./smart-home.css";

const empty = { connected: false, devices: [], scenes: [], tasks: [], pending: [], records: [] };
const request = (operation, input = {}) => invoke("smart_home_request", { operation, input });

function ValueInput({ property, value, onChange }) {
  const values = property.values?.length ? property.values : (property.format === "bool" ? [{ value: true, description: "开启" }, { value: false, description: "关闭" }] : null);
  if (values?.length) return <select aria-label={property.name} value={value} onChange={e => onChange(e.target.value)}><option value="">请选择</option>{values.map(v => <option key={String(v.value)} value={String(v.value)}>{v.description || String(v.value)}</option>)}</select>;
  return <input aria-label={property.name} type={property.format === "string" ? "text" : "number"} value={value} onChange={e => onChange(e.target.value)} min={property.range?.[0]} max={property.range?.[1]} step={property.range?.[2] || "any"} placeholder={property.range ? `${property.range[0]}–${property.range[1]} ${property.unit || ""}` : property.format} />;
}

import { navigateTabs } from "./lib/tab-navigation.js";

function displayValue(property, value) {
  if (value === "" || value === null || value === undefined) return "暂无";
  const listed = property.values?.find(v => String(v.value) === String(value));
  if (listed?.description) return listed.description;
  if (property.format === "bool") return value ? "开启" : "关闭";
  return `${String(value)}${property.unit && property.unit !== "none" ? " " + property.unit : ""}`;
}

function readFailureLabel(code, online) {
  if (code === undefined) return online ? "状态未获取" : "设备离线，暂无数据";
  if (code === -704042011 || !online) return "设备离线，暂无数据";
  if (code === -704053036 || code === -704083036) return "设备响应超时，可重新读取";
  if (code === -704040003 || code === -704040005 || code === -704030023) return "设备不提供这项状态";
  return `暂未读取到（代码 ${code}）`;
}
export default function SmartHome({ active = true }) {
  const [data, setData] = useState(empty), [tab, setTab] = useState("devices");
  const [busy, setBusy] = useState(false), [error, setError] = useState(""), [notice, setNotice] = useState("");
  const [login, setLogin] = useState(""), [payload, setPayload] = useState("");
  const [home, setHome] = useState(""), [room, setRoom] = useState(""), [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState(null), [spec, setSpec] = useState(null), [props, setProps] = useState([]), [values, setValues] = useState({});
  const selected = data.connected ? data.devices.find(device => device.did === selectedId) : null;
  const [propertiesStale, setPropertiesStale] = useState(false);
  const [readFailures, setReadFailures] = useState({});
  const [steps, setSteps] = useState([]), [title, setTitle] = useState("我的家居任务");
  const [text, setText] = useState(""), [messages, setMessages] = useState([]);
  const lock = useRef(false), alive = useRef(true);
  const account = useRef(null);
  const [controlling, setControlling] = useState(false);
  const [stopping, setStopping] = useState(false);
  const stopRequest = useRef(null);
  useExitProtection(controlling ? "智能家居任务正在处理" : steps.length ? "智能家居任务草稿尚未保存" : data.pending.length ? "有待确认的智能家居任务" : "");
  function clearAccount() {
    setSelectedId(null); setSpec(null); setMessages([]); setSteps([]);
    setProps([]); setValues({}); setReadFailures({}); setPayload(""); setLogin("");
    setText(""); setTitle("我的家居任务"); setHome(""); setRoom(""); setQuery(""); setTab("devices");
  }
  function invalidateStatus() {
    ++statusGeneration.current;
    statusRead.current = null;
  }
  const statusRead = useRef(null), statusGeneration = useRef(0);
  function refresh() {
    if (statusRead.current) return statusRead.current;
    const generation = statusGeneration.current;
    const pending = request("status").then(next => {
      if (!alive.current || statusGeneration.current !== generation) return;
      const key = JSON.stringify([next.connected, next.accountEpoch]);
      if (account.current !== null && key !== account.current) clearAccount();
      account.current = key;
      setData(next);
    }).finally(() => {
      if (statusRead.current === pending) statusRead.current = null;
    });
    statusRead.current = pending;
    return pending;
  }
  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; invalidateStatus(); };
  }, []);
  useEffect(() => {
    if (!active) { setPayload(""); return; }
    refresh().catch(e => { if (alive.current) setError(String(e)); });
    return pollWhileVisible(() => {
      if (!lock.current || lock.current === "control") refresh().catch(() => {});
    }, 5000);
  }, [active]);
  async function run(fn, keepNotice = false, control = false) {
    if (lock.current) return;
    lock.current = control ? "control" : true;
    invalidateStatus();
    setBusy(true); setControlling(control); setError(""); if (!keepNotice) setNotice("");
    try { await fn(); } catch (e) { if (alive.current) setError(String(e)); }
    // A progress read started before completion must not replace the final receipt.
    lock.current = true;
    setControlling(false);
    invalidateStatus();
    try { await Promise.all([refresh(), stopRequest.current]); }
    catch (e) { if (alive.current) setError(previous => previous || String(e)); }
    finally {
      lock.current = false;
      stopRequest.current = null;
      if (alive.current) { setBusy(false); setStopping(false); }
    }
  }
  const runControl = fn => run(fn, false, true);
  function stopControl() {
    if (lock.current !== "control" || stopRequest.current) return;
    setStopping(true);
    stopRequest.current = invoke("smart_home_cancel").then(() => {
      if (lock.current === "control") setNotice("已请求停止后续执行，已发送的命令无法撤回。");
    }).catch(e => {
      stopRequest.current = null;
      setStopping(false);
      setError(String(e));
    });
  }
  const homes = [...new Map(data.devices.map(d => [String(d.homeId), d.home || "我的家"])).entries()];
  const rooms = [...new Set(data.devices.filter(d => !home || String(d.homeId) === home).map(d => d.room))];
  function add(step) { if (steps.length >= 12) { setError("每个任务最多 12 步"); return; } setSteps(s => [...s, step]); setNotice("已加入任务草稿，尚未执行。可继续添加其他设备的步骤。"); }
  async function readProperties(did) {
    setPropertiesStale(true);
    const rows = await request("read", { did });
    if (!Array.isArray(rows)) throw Error("设备状态回执不完整，请重新读取。");
    const fresh = rows.filter(row => row?.code === 0 && row.value !== undefined);
    setProps(previous => {
      const received = new Set(fresh.map(row => `${row.siid}.${row.piid}`));
      const missing = previous.filter(row => !received.has(`${row.siid}.${row.piid}`));
      return [...fresh, ...missing.map(row => ({ ...row, stale: true }))];
    });
    setPropertiesStale(false);
    // Per-property failures are shown next to each property. An offline device
    // is explained once by the offline note, not by a red error banner.
    setReadFailures(Object.fromEntries(rows.filter(row => row && row.code !== 0).map(row => [`${row.siid}.${row.piid}`, row.code])));
  }
  async function openDevice(d) { if (lock.current) return; setSelectedId(d.did); setSpec(null); setValues({}); setProps([]); setReadFailures({}); await run(async () => { const s = await request("describe", { did: d.did }); setSpec(s); await readProperties(d.did); }); }
  const label = step => stepLabel(step, data.devices, data.scenes);
  function execute(step) {
    runControl(async () => {
      if (selected) setPropertiesStale(true);
      const result = await request("control", { title: stepLabel(step, data.devices, data.scenes), steps: [step] });
      if (result.status === "awaiting_confirmation") {
        setSelectedId(null);
        setNotice("此操作需要确认，请核对待确认任务。");
        return;
      }
      const outcome = result.results?.[0]?.result?.status || result.status;
      setNotice(`操作回执：${HOME_STATUSES[outcome] || "请查看执行记录"}。`);
      if (selected) await readProperties(selected.did);
    });
  }

  const deviceDialog = useDialogFocus(() => setSelectedId(null), busy, active && Boolean(selected));
  if (!active) return null;
  const stopButton = controlling && <button className="btn" disabled={stopping} onClick={stopControl}>{stopping ? "正在停止…" : "停止后续执行"}</button>;
  const propertyById = new Map(props.map(p => [`${p.siid}.${p.piid}`, p]));
  const matchingDevices = visibleDevices(data.devices, home, room, query);
  return <div className="smart-home"><PageShell title="智能家居" subtitle="智能家居能力来自 Xiaomi MiLoCo，可用语音查看状态、控制设备或执行任务。">
    {!selected && error && <div className="home-message is-error" role="alert">
      {/^(TypeError|Error):/.test(error)
        ? <details><summary>家居服务请求失败 · 查看详情</summary>{error}</details>
        : error}
    </div>}
    {!selected && notice && <div className="home-message" role="status">{notice}</div>}
    {!data.connected ? <Card><div className="home-welcome"><span className="home-mark"><Home size={30} /></span><h2>连接米家设备</h2><p>连接账号后，即可通过实时对话或任务页面使用账号已授权的设备与场景。</p>
      <button className="btn btn-primary" disabled={busy} onClick={() => run(async () => { const r = await request("login"); setLogin(r.url); await invoke("open_external_url", { url: r.url }); })}>连接米家账号</button>
      {login && <div className="home-auth"><p>在浏览器完成米家授权，然后将授权结果粘贴到下方。</p><button className="btn" onClick={() => invoke("open_external_url", { url: login }).catch(e => setError(String(e)))}>重新打开授权页</button><label htmlFor="home-authorization-result">授权结果或回调链接</label><input {...secretInputProps} id="home-authorization-result" aria-label="授权结果" value={payload} onChange={e => setPayload(e.target.value)} placeholder="粘贴授权结果或回调链接（仅用于本次连接）" /><button className="btn btn-primary" disabled={busy || !payload.trim()} onClick={() => run(async () => { await request("authorize", { payload }); setPayload(""); setLogin(""); await refresh(); await request("sync"); })}>完成连接</button></div>}
    </div></Card> : <>
      <section className="home-connection region-card" aria-label="家庭连接状态">
        <div className="home-connection-row">
          <div className="home-connection-status">
            <strong>家庭已连接</strong>
            <span>{data.devices.length} 个设备 · 最近同步 {data.syncedAt ? new Date(data.syncedAt * 1000).toLocaleString() : "尚未同步"}</span>
          </div>
          <div className="home-actions">
            <button className="btn" disabled={busy} onClick={() => run(async () => {
              const result = await request("sync");
              setNotice(result.warnings?.join("；") || "设备和场景已刷新");
            })}><RefreshCw size={15} />刷新设备</button>
            <button className="btn" disabled={busy} onClick={() => {
              if (window.confirm("断开账号将清除本机家居任务和记录，并停止后续控制。确定断开？")) {
                run(async () => {
                  await request("disconnect");
                  clearAccount();
                });
              }
            }}>断开账号</button>
          </div>
        </div>
        <details className="home-voice-guide">
          <summary>如何用实时对话控制设备</summary>
          <p>在设备上进入「实时对话」，试着说「播放一首爵士乐」「换一首歌」或「把客厅灯调暗，再拉上窗帘」。</p>
          <p>5 步以内的明确指令直接执行。超过 5 步或保存常用任务时，哈基米会先说明任务，你可以直接说「确认」或「取消」。</p>
        </details>
      </section>
      <div className="home-tabs" role="tablist" aria-label="智能家居内容">{[["devices", "设备"], ["tasks", "场景与任务"], ["records", "执行记录"]].map(([id, name]) => <button role="tab" aria-selected={tab === id} tabIndex={tab === id ? 0 : -1} onKeyDown={event => navigateTabs(event,["devices","tasks","records"],id,setTab)} key={id} className={tab === id ? "is-active" : ""} onClick={() => setTab(id)}>{name}</button>)}</div>
      {!!data.pending.length && <Card title={`待你确认 · ${data.pending.length}`} subtitle="请核对设备及操作。场景可能影响多个设备，涉及门锁、安防或电器启动时请特别留意。任务 5 分钟后过期。">
        {data.pending.map(p => {
          const saved = data.tasks.some(task => task.id === p.id);
          return <div className="home-plan" key={p.id}>
            <strong>{p.title}</strong><ol>{p.steps.map((s, i) => <li key={i}>{label(s)}</li>)}</ol>
            <div className="home-actions">
              {!p.saveOnly && <button className="btn btn-primary" disabled={busy} onClick={() => runControl(async () => {
                const r = await request("approve", { id: p.id });
                setNotice(r.status === "completed" ? "任务步骤已处理，请在执行记录查看核验结果。" : "任务已停止，请查看执行记录。");
                setTab("records");
              })}>确认执行</button>}
              <button className={p.saveOnly ? "btn btn-primary" : "btn"} disabled={busy || saved} onClick={() => run(async () => {
                await request("save_task", { id: p.id }); setNotice("已保存为常用任务，尚未执行");
              })}>{saved ? "已保存为常用任务" : "保存为常用任务"}</button>
              <button className="btn" disabled={busy} onClick={() => run(() => request("reject", { id: p.id }))}>取消</button>
            </div>
          </div>;
        })}
      </Card>}
      {busy && !selected && <div className="home-message" role="status">正在处理，请稍候。{stopButton}</div>}
      {tab === "devices" && <>
        <div className="home-filters"><select aria-label="选择家庭" value={home} onChange={e => { setHome(e.target.value); setRoom(""); }}><option value="">全部家庭</option>{homes.map(([id, name]) => <option key={id} value={id}>{name}</option>)}</select><select aria-label="选择房间" value={room} onChange={e => setRoom(e.target.value)}><option value="">全部房间</option>{rooms.map(r => <option key={r}>{r}</option>)}</select><input aria-label="搜索设备" placeholder="搜索设备、房间或型号" value={query} onChange={e => setQuery(e.target.value)} /></div>
        <div className="home-grid">{matchingDevices.map(d => <section className="home-device" key={d.did}><div className="home-device-head"><span className="home-mark"><Lightbulb size={20} /></span><span className={d.online ? "home-online" : "home-offline"}>{d.online ? "在线" : "离线"}</span></div><h3>{d.name}</h3><p>{d.home} · {d.room}</p><button className="btn" disabled={busy} onClick={() => openDevice(d)}>查看状态与控制</button></section>)}</div>
        {!matchingDevices.length && <div className="home-empty">没有匹配的设备。请刷新列表，或调整家庭和搜索条件。</div>}
      </>}
      {tab === "tasks" && <>
        <Card title="告诉哈基米，你想做什么" subtitle="例如：把客厅灯调暗，再关上窗帘。也可以先回到设备宠物主页，再用实时对话快捷键提出需求。语音输入仍用于给外部 Agent 输入文字。">
          <div className="home-chat">{messages.map((m, i) => <p key={i} className={m.role === "user" ? "is-user" : ""}><strong>{m.role === "user" ? "你" : "哈基米"}</strong>{m.content}</p>)}</div>
          <form className="home-chat-input" onSubmit={e => { e.preventDefault(); const content = text.trim(); if (!content) return; runControl(async () => { const reply = await invoke("smart_home_chat", { text: content, history: messages.slice(-10) }); setMessages(m => [...m, { role: "user", content }, { role: "assistant", content: reply }].slice(-12)); setText(current => current.trim() === content ? "" : current); }); }}><input aria-label="家居需求" value={text} onChange={e => setText(e.target.value)} maxLength={2000} placeholder="例如：帮我准备观影环境" /><button className="btn btn-primary" disabled={busy || !data.connected || !text.trim()}><MessageCircle size={15} />交给哈基米</button></form><button className="btn" disabled={busy} onClick={() => setMessages([])}>清空对话</button>
        </Card>
        <Card title="已有场景" subtitle="来自米家。场景内部动作由米家执行，哈基米无法逐个验证设备的最终状态。"><div className="home-grid">{data.scenes.map(s => <div className="home-plan" key={s.id}><strong>{s.name}</strong><p>{s.home}</p><button className="btn" disabled={busy} onClick={() => add({ kind: "scene", sceneId: s.id })}><Plus size={14} />加入任务</button></div>)}</div>{!data.scenes.length && <p>暂无可用场景。可先在米家创建，或使用设备控制组合任务。</p>}</Card>
        <Card title="常用任务">{data.tasks.map(t => <div className="home-plan" key={t.id}><strong>{t.title}</strong><ol>{t.steps.map((s, i) => <li key={i}>{label(s)}</li>)}</ol><div className="home-actions"><button className="btn" disabled={busy} onClick={() => { setSteps(t.steps); setTitle(t.title); }}>编辑副本</button><button className="btn btn-primary" disabled={busy || !data.connected} onClick={() => run(() => request("plan", t))}>核对并运行</button><button className="btn" disabled={busy} onClick={() => run(() => request("delete_task", { id: t.id }))}>删除任务</button></div></div>)}{!data.tasks.length && <p>组合设备操作后，可以保存到这里，下次直接使用。</p>}</Card>
      </>}
      {!!steps.length && <Card title="任务草稿" subtitle="按顺序执行，失败后停止后续步骤；不会自动撤回已完成的操作。"><input aria-label="任务名称" value={title} maxLength={80} onChange={e => setTitle(e.target.value)} /><ol className="home-draft">{steps.map((s, i) => <li key={i}><span>{label(s)}</span><button className="icon-btn" aria-label={`上移第 ${i + 1} 步`} disabled={!i || busy} onClick={() => setSteps(old => { const next = [...old]; [next[i - 1], next[i]] = [next[i], next[i - 1]]; return next; })}><ArrowUp size={14} /></button><button className="icon-btn" aria-label={`删除第 ${i + 1} 步`} disabled={busy} onClick={() => setSteps(old => old.filter((_, j) => j !== i))}><Trash2 size={14} /></button></li>)}</ol><div className="home-actions"><button className="btn" disabled={busy || steps.length >= 12} onClick={() => add({ kind: "wait", seconds: 2 })}>添加等待 2 秒</button><button className="btn btn-primary" disabled={busy || !data.connected} onClick={() => run(async () => { await request("plan", { title, steps }); setSteps([]); })}>检查任务</button><button className="btn" disabled={busy} onClick={() => setSteps([])}>清空草稿</button></div></Card>}
      {tab === "records" && <Card title="执行记录" subtitle="最多保留最近 50 次任务，仅保存在本机。已受理不代表设备已经完成动作。">{data.records.map(r => <div className="home-plan" key={r.id}><strong>{r.title}</strong><p>{new Date(r.at * 1000).toLocaleString()} · {HOME_STATUSES[r.status] || r.status}</p><ol>{executionRows(r).map((row, i) => <li key={i}>{label(row.step)}<p className={row.error ? "home-error-text" : ""}>{row.error || HOME_STATUSES[row.result?.status] || "状态未确认"}</p>
          {(row.step.kind === "set" || row.step.kind === "check") &&
           (row.error || ["accepted", "unconfirmed"].includes(row.result?.status)) &&
           data.devices.some(d => d.did === row.step.did) &&
           <button className="btn" disabled={busy} onClick={() => openDevice(data.devices.find(d => d.did === row.step.did))}>查看设备当前状态</button>}</li>)}</ol></div>)}{!data.records.length && <div className="home-empty"><ShieldCheck size={28} /><p>还没有执行记录。任务确认后，结果会显示在这里。</p></div>}</Card>}
    </>}
    {selected && <div className="home-overlay" onClick={() => !busy && setSelectedId(null)}><section ref={deviceDialog} tabIndex={-1} className="home-detail" role="dialog" aria-modal="true" aria-label={`${selected.name}的设备控制`} onClick={e => e.stopPropagation()}><header><div><h2>{selected.name}</h2><p><span className={selected.online ? "home-online" : "home-offline"}>{selected.online ? "在线" : "离线"}</span> · {selected.room} · {selected.model}</p></div><button className="icon-btn" aria-label="关闭设备详情" disabled={busy} onClick={() => { if (!busy) { setSelectedId(null); setError(""); setNotice(""); } }}><X size={20} /></button></header>
      <p>控制项来自设备实际能力。轻量操作可直接执行，也可加入任务统一编排。</p>
      {stopButton}
      {!selected.online && <div className="home-message" role="status">米家显示这台设备离线：下面只能显示米家缓存的信息，「执行本次」暂不可用。设备恢复联网后，关闭详情并点「刷新设备」更新在线状态。</div>}
      {error && <div className="home-message is-error" role="alert">
      {/^(TypeError|Error):/.test(error)
        ? <details><summary>家居服务请求失败 · 查看详情</summary>{error}</details>
        : error}
    </div>}{notice && <div className="home-message" role="status">{notice}</div>}{spec ? <>
        <button className="btn" disabled={busy} onClick={() => run(() => readProperties(selected.did), true)}>重新读取状态</button>
        {selected.online && Object.keys(readFailures).length > 0 && <p className="home-message" role="status">部分设备状态读取失败，可重新读取。</p>}
        {spec.properties.map(p => { const key = `${p.siid}.${p.piid}`; const current = propertyById.get(key); return <div className="home-control" key={key}><label>{p.service} · {p.name}</label><small>{current?.code === 0 ? `${propertiesStale || current.stale ? "上次读取" : "当前"}：${displayValue(p, current.value)}` : !p.access?.includes("read") ? (p.access?.includes("write") ? "仅可设置，不可读取" : "仅由设备主动上报，无法读取") : readFailureLabel(readFailures[key], selected.online)}</small>{p.access?.includes("write") && <div className="home-actions"><ValueInput property={p} value={values[key] ?? ""} onChange={value => setValues(v => ({ ...v, [key]: value }))} /><button className="btn btn-primary" disabled={busy || !selected.online || values[key] === undefined || values[key] === ""} onClick={() => { try { execute({ kind: "set", did: selected.did, siid: p.siid, piid: p.piid, value: parsePropertyValue(p, values[key]) }); } catch (e) { setError(e.message); } }}>执行本次</button><button className="btn" disabled={busy || values[key] === undefined || values[key] === ""} onClick={() => { try { add({ kind: "set", did: selected.did, siid: p.siid, piid: p.piid, value: parsePropertyValue(p, values[key]), label: p.name }); } catch (e) { setError(e.message); } }}>加入任务</button></div>}</div>; })}
        {spec.actions.map(a => { const key = `a${a.siid}.${a.aiid}`; const inputs = (a.in || []).map(id => spec.properties.find(p => p.siid === a.siid && p.piid === id)); return <div className="home-control" key={key}><label>{a.service} · {a.name}</label>{inputs.map((p, i) => p ? <ValueInput key={i} property={p} value={values[`${key}.${i}`] ?? ""} onChange={value => setValues(v => ({ ...v, [`${key}.${i}`]: value }))} /> : <p key={i}>此动作参数暂无法解析</p>)}<button className="btn btn-primary" disabled={busy || !selected.online || inputs.some((p, i) => !p || values[`${key}.${i}`] === undefined || values[`${key}.${i}`] === "")} onClick={() => { try { execute({ kind: "action", did: selected.did, siid: a.siid, aiid: a.aiid, args: inputs.map((p, i) => parsePropertyValue(p, values[`${key}.${i}`])) }); } catch (e) { setError(e.message); } }}>执行本次</button><button className="btn" disabled={busy || inputs.some((p, i) => !p || values[`${key}.${i}`] === undefined || values[`${key}.${i}`] === "")} onClick={() => { try { add({ kind: "action", did: selected.did, siid: a.siid, aiid: a.aiid, args: inputs.map((p, i) => parsePropertyValue(p, values[`${key}.${i}`])), label: a.name }); } catch (e) { setError(e.message); } }}>加入任务</button></div>; })}<button className="btn btn-primary" onClick={() => { setSelectedId(null); setTab("tasks"); }}>查看任务草稿</button></> : <p>{busy ? "正在获取设备能力……" : "暂时无法获取设备能力，请关闭后重试。"}</p>}
    </section></div>}
  </PageShell></div>;
}
