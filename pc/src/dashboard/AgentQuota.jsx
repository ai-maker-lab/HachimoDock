/**
 * [Input] Followed, detected Agent IDs and one Rust snapshot for the visible dashboard.
 * [Output] Read-only subscription dials. Quota interactions never change the follow target.
 * [Sync] pc/src/dashboard/.folder.md
 */
import React, {
  lazy, memo, Suspense, useCallback, useEffect, useId, useLayoutEffect, useRef, useState,
} from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { X } from "lucide-react";
import { useDialogFocus } from "../component-center/use-dialog-focus.js";
import {
  dialTicks, percent, placeQuotaPanel, quotaView, resetLabel, watchQuotas,
} from "./agent-quota.js";
import QuotaSourceAction from "./QuotaSourceAction.jsx";
import "./agent-quota.css";

const CodexAccounts = lazy(() => import("../component-center/CodexAccounts.jsx"));
const request = (agents, entered) => invoke("agent_quota_snapshot", entered ? { agents, entered: true } : { agents });
const submitRefresh = agentId => invoke("agent_quota_refresh", { agentId });
const waiting = { status: "pending" };

export function useAgentQuotas(agentIds, active) {
  // Scans can return new Agent objects without changing the set of providers.
  const ids = agentIds.join(",");
  const [data, setData] = useState(null);
  const [open, setOpen] = useState(null);
  const watcher = useRef(null);
  // Replacing a followed Agent on the same page is not a new home visit.
  const home = useRef({ entered: true });
  const refresh = useCallback(() => watcher.current?.refresh(), []);
  const refreshAgent = useCallback(agentId => watcher.current?.refreshAgent(agentId, submitRefresh), []);
  useEffect(() => {
    setOpen(null);
    setData(null);
    if (!active) home.current.entered = true;
    if (!active || !ids) return;
    const session = watchQuotas(ids.split(","), request, (rows, now) => {
      if (document.visibilityState === "hidden") setOpen(null);
      setData({ ids, now, rows: new Map(rows.map(row => [row.agentId, row])) });
    }, window, { listen, home: home.current });
    const suspend = () => {
      if (document.visibilityState === "hidden") request([]).catch(() => {});
    };
    document.addEventListener("visibilitychange", suspend);
    watcher.current = session;
    return () => {
      session.stop();
      document.removeEventListener("visibilitychange", suspend);
      // Release only background reads. An interactive sign-in can finish
      // while the user is looking at the provider's own window.
      request([]).catch(() => {});
      watcher.current = null;
    };
  }, [active, ids]);

  return { active, data: data?.ids === ids ? data : null, open, setOpen, refresh, refreshAgent };
}

function bars(count, from, to) {
  return Array.from({ length: count }, (_, index) => {
    const angle = (index / count - .25) * 2 * Math.PI;
    const point = radius => [Math.cos(angle), Math.sin(angle)]
      .map(v => (50 + v * radius).toFixed(2)).join(" ");
    return `M${point(from)}L${point(to)}`;
  });
}
const ticks = bars(32, 36.6, 46.5);
const emptyTicks = bars(24, 36.6, 43.5).join("");

const DialFace = memo(function DialFace({ value, underOne }) {
  const size = value > 99 ? 28.5 * .83 : 28.5;
  const used = value == null ? 0 : underOne ? 1 : dialTicks(value);
  return <svg viewBox="0 0 100 100" aria-hidden="true" strokeLinecap="round">
    {value == null ? <path d={emptyTicks} stroke="var(--quota-empty)" strokeWidth="3.7" /> : <>
      {ticks.map((d, i) => <path key={i} d={d} strokeWidth="4.6"
        stroke={i < used ? "var(--quota-accent)" : "var(--quota-track)"} />)}
      <text x="50" y="59.7" fill="var(--quota-ink)" textAnchor="middle" fontSize={size}
        fontWeight="700" letterSpacing="-.8">{underOne ? "<1" : percent(value, true).slice(0, -1)}<tspan
          dx=".7" fontSize={size * .72} fontWeight="600">%</tspan></text>
    </>}
  </svg>;
});

function Details({ agent, record, view, now, refreshAgent }) {
  const [failed, setFailed] = useState(false);
  const wallet = view.balance || agent.id === "deepseek-harness";
  const title = wallet ? (record.selectedSource === "api" ? "API 余额" : "账户余额") : "套餐用量";
  const busy = record.status === "pending" || record.refreshing || record.connecting || record.manualRefreshing;
  async function reload() {
    setFailed(false);
    try { await refreshAgent(agent.id); } catch { setFailed(true); }
  }
  return <>
    <div className="agent-quota__head">
      <strong>{agent.label}</strong>
      <small>{view.stale ? "历史数据" : title}</small>
      {record.status !== "unsupported" && record.selectedSource !== "off" && (
        <button className="agent-quota__refresh" type="button" disabled={busy} onClick={reload}>
          {busy ? "刷新中" : "刷新"}
        </button>
      )}
    </div>
    {failed && <p className="agent-quota__extra" role="status">暂时无法刷新额度，请稍后重试</p>}
    {record.plan && <div className="agent-quota__plan">{record.plan}</div>}
    {!view.windows.length && <div className="agent-quota__note"><b>{view.reason}</b></div>}
    {view.windows.map((w, index) => (
      <div className="agent-quota__slot" key={index}>
        <div><b>{w.label}</b><strong>{view.stale ? "上次已用" : "已用"} {w.usedText}</strong></div>
        <div className="agent-quota__meter" aria-hidden="true">
          <i style={{ width: w.underOne ? "1px" : `${w.usedPercent}%` }} />
        </div>
        <div className="agent-quota__meta">
          <span>{w.units || `剩余 ${w.remainingText}`}</span>
          <span>{resetLabel(w.resetsAt, now)}</span>
        </div>
      </div>
    ))}
    {agent.id === "deepseek-harness" && view.balance && view.reason && (
      <p className="agent-quota__extra">此账号按金额计费，没有可换算的套餐总额。</p>
    )}
    {view.detail && <p className="agent-quota__extra">{view.detail}</p>}
    {(record.source || view.stamp) && <div className="agent-quota__source">
      {record.source && <span>{record.source}</span>}
      {view.stamp && <span>{view.stamp}</span>}
    </div>}
  </>;
}

function AccountManager({ onClose }) {
  const modal = useDialogFocus(onClose);
  return createPortal(<div className="modal-backdrop" onClick={onClose}>
    <section ref={modal} role="dialog" aria-modal="true" aria-label="Codex 额度账号"
      className="modal-card agent-quota__accounts" onClick={event => event.stopPropagation()}>
      <header className="modal-header">
        <h3 className="modal-title">Codex 额度账号</h3>
        <button className="icon-btn" type="button" aria-label="关闭" onClick={onClose}><X size={16} /></button>
      </header>
      <div className="modal-body">
        <p className="muted small">额度看板使用独立授权，修改这里的账号不会切换当前聊天登录。勾选多个账号时，首页按看板顺序显示首个已授权账号。</p>
        <Suspense fallback={<p className="muted small">读取账号列表…</p>}>
          <CodexAccounts active={document.visibilityState !== "hidden"} />
        </Suspense>
      </div>
    </section>
  </div>, document.body);
}

const focusable = 'button:not(:disabled), a[href], input:not(:disabled), select:not(:disabled), [tabindex="0"]';

export default function AgentQuota({ agent, quota }) {
  const { active, data, open, setOpen, refresh } = quota;
  const [managing, setManaging] = useState(false);
  const anchor = useRef(null);
  const panel = useRef(null);
  const hoverTimer = useRef(null);
  const id = useId();
  const visible = active && open?.id === agent.id;
  const record = data?.rows.get(agent.id) || waiting;
  const now = data?.now ?? Date.now();
  const view = quotaView(record, now);
  const label = view.value == null ? view.reason
    : view.windows.map(w => `${w.label}已用 ${w.usedText}`).join("，");
  const close = useCallback(() => {
    setOpen(prev => prev?.id === agent.id ? null : prev);
  }, [setOpen, agent.id]);
  function show() {
    clearTimeout(hoverTimer.current);
    setOpen(prev => prev?.pinned || prev?.id === agent.id ? prev : { id: agent.id });
  }
  function leave() {
    clearTimeout(hoverTimer.current);
    hoverTimer.current = setTimeout(() => {
      if (!panel.current?.contains(document.activeElement) && !anchor.current?.matches(":focus-visible")) {
        setOpen(prev => prev?.id === agent.id && !prev.pinned ? null : prev);
      }
    }, 200);
  }
  useEffect(() => () => clearTimeout(hoverTimer.current), []);
  useEffect(() => { if (!active) setManaging(false); }, [active]);

  // Portals avoid stacking contexts and clipping, including the Devin row's
  // size container. Preserve keyboard order between the dial and its panel.
  useLayoutEffect(() => {
    if (!visible) return;
    const button = anchor.current, popup = panel.current;
    function place() {
      const rect = button.getBoundingClientRect();
      if (rect.bottom <= 0 || rect.top >= innerHeight) return close();
      const { left, top } = placeQuotaPanel(rect, popup.getBoundingClientRect(), innerWidth, innerHeight);
      popup.style.left = `${left}px`;
      popup.style.top = `${top}px`;
    }
    function outside(event) {
      if (button.contains(event.target) || popup.contains(event.target)
        || event.target.closest?.('[aria-modal="true"]')) return;
      close();
    }
    function escape(event) {
      if (event.key !== "Escape" || event.defaultPrevented
        || document.querySelector('[aria-modal="true"]')) return;
      if (popup.contains(document.activeElement)) button.focus({ preventScroll: true });
      close();
    }
    place();
    const observer = new ResizeObserver(place);
    observer.observe(popup);
    window.addEventListener("resize", place);
    document.addEventListener("scroll", place, true);
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside);
    document.addEventListener("keydown", escape);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
      document.removeEventListener("scroll", place, true);
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside);
      document.removeEventListener("keydown", escape);
    };
  }, [visible, close]);

  function enterPanel(event) {
    if (!visible || event.key !== "Tab" || event.shiftKey) return;
    const first = panel.current?.querySelector(focusable);
    if (!first) return;
    event.preventDefault();
    first.focus();
  }
  function leavePanel(event) {
    if (event.key !== "Tab") return;
    const items = panel.current.querySelectorAll(focusable);
    if (event.shiftKey && event.target === items[0]) {
      event.preventDefault();
      anchor.current.focus({ preventScroll: true });
    } else if (!event.shiftKey && event.target === items[items.length - 1]) {
      anchor.current.focus({ preventScroll: true });
      close();
    }
  }
  function manage() {
    anchor.current.focus({ preventScroll: true });
    close();
    setManaging(true);
  }
  return <>
    <button ref={anchor} className="agent-quota__dial" data-card-surface="" data-agent-id={agent.id} type="button"
      aria-label={`${agent.label}，${label}`} aria-haspopup="dialog" aria-expanded={visible}
      aria-controls={visible ? id : undefined}
      onMouseEnter={show} onMouseLeave={leave} onFocus={show} onKeyDown={enterPanel}
      onClick={() => setOpen(prev => prev?.id === agent.id && prev.pinned ? null : { id: agent.id, pinned: true })}>
      <DialFace value={view.value} underOne={view.windows[0]?.underOne} />
      {view.indicator && <span className="agent-quota__indicator" aria-hidden="true">{view.indicator}</span>}
    </button>
    {visible && createPortal(<div id={id} ref={panel} className="agent-quota__panel"
      data-status={record.status} role="dialog" aria-label={`${agent.label} 用量详情`}
      onMouseEnter={show} onMouseLeave={leave} onKeyDown={leavePanel}
      onFocus={() => setOpen({ id: agent.id, pinned: true })}>
      <Details agent={agent} record={record} view={view} now={now} refreshAgent={quota.refreshAgent} />
      {agent.id === "codex" && /Mac/i.test(navigator.platform) && (
        <button type="button" className="agent-quota__action" onClick={manage}>管理 Codex 额度账号</button>
      )}
      <QuotaSourceAction agentId={agent.id} quota={record} onClose={close} onRefresh={refresh} />
    </div>, document.body)}
    {active && managing && <AccountManager onClose={() => { setManaging(false); refresh(); }} />}
  </>;
}
