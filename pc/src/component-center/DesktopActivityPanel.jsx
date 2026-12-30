import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChartColumn } from "lucide-react";
import Button from "../shell/Button";
import { activityIdleDays, activityModes, activitySummary, observeActivity } from "./desktop-activity.js";
import "./desktop-activity.css";

export default function DesktopActivityPanel({ active = true, componentId }) {
  const owner = useRef(null);
  const [view, setView] = useState({});
  useEffect(() => {
    if (!active || !componentId) return;
    setView({});
    const session = observeActivity(invoke, componentId, setView);
    owner.current = session;
    return () => {
      session.close();
      owner.current = null;
    };
  }, [active, componentId]);
  if (!active || !componentId) return null;
  return <ActivityBrief {...view}
    onToggle={() => owner.current?.toggle(view.data)}
    onConfigure={(mode, days) => owner.current?.configure(view.data, mode, days)} />;
}

const phaseLabels = {
  waiting: "等待设备打开", running: "统计中", sleeping: "已休眠", off: "已关闭", unsupported: "暂不可用",
};

function modeHint({ mode, phase, idleDays }, available) {
  if (!available) return mode === "off" ? "此组件的统计已关闭。" : "当前无法统计此组件所需的指标，可保留设置或关闭统计。";
  if (mode === "off") return "已为此组件关闭统计。在设备上打开也不会自动启动。点「开始统计」可按智能模式立即恢复。";
  if (mode === "foreground") return "仅在设备前台显示此组件时统计。离开组件或断开连接后暂停。";
  if (mode === "always") return "客户端运行时持续统计，无需连接设备。可随时停止。";
  if (phase === "sleeping") return `已连续 ${idleDays} 天未使用。在设备上打开此组件或点「开始统计」即可恢复。`;
  return `在设备上打开此组件后自动开始。离开组件或断开连接后继续统计，连续 ${idleDays} 天未使用则休眠。`;
}

export function ActivityBrief({ data, error, pending, onToggle, onConfigure, isMac = /Mac/i.test(globalThis.navigator?.platform) }) {
  const summary = data && activitySummary(data);
  const serviceDisabled = data?.serviceEnabled === false;
  const running = data?.running && !serviceDisabled;
  const unavailable = !summary?.available;
  const canStart = !unavailable && (data?.mode === "smart" || data?.mode === "off");
  return (
    <section className="desktop-activity" aria-label="本机活动统计">
      <div className="desktop-activity__header">
        <h4><ChartColumn size={16} aria-hidden="true" />本机活动统计</h4>
        {data && <span className={running ? "is-running" : ""} role="status">
          {pending === "configure" ? "正在保存…" : serviceDisabled ? "电脑服务已停用" : phaseLabels[data.phase]}
          {!pending && running && data.snapshot?.status && ` · ${data.snapshot.status}`}
        </span>}
        {(running || canStart) && <Button size="small" variant={running ? "secondary" : "primary"}
          loading={pending === "stop" || pending === "start"} loadingLabel={pending === "stop" ? "停止中…" : "开启中…"}
          disabled={!!pending || (!running && unavailable)} onClick={onToggle}>
          {running ? "停止统计" : "开始统计"}
        </Button>}
        {data && !serviceDisabled && !running && unavailable && data.mode !== "off" &&
          <Button size="small" disabled={!!pending} onClick={() => onConfigure("off", data.idleDays)}>关闭统计</Button>}
      </div>
      {error && <p role="alert">{error}</p>}
      {!data && !error && <p role="status">正在读取统计状态…</p>}
      {serviceDisabled && <p>请先在下方点「重新开启服务」，再设置此组件的统计方式。</p>}
      {summary && !serviceDisabled && <>
        <div className="desktop-activity__settings">
          <label>运行方式
            <select value={data.mode} disabled={!!pending || (unavailable && !running && data.mode === "off")}
              onChange={event => onConfigure(event.target.value, data.idleDays)}>
              {Object.entries(activityModes).map(([mode, name]) =>
                <option key={mode} value={mode} disabled={unavailable && !running && mode !== "off"}>{name}</option>)}
            </select>
          </label>
          {data.mode === "smart" && <label>未使用多久后休眠
            <select value={data.idleDays} disabled={!!pending || (unavailable && !running)}
              onChange={event => onConfigure("smart", Number(event.target.value))}>
              {activityIdleDays.map(days => <option key={days} value={days}>{days} 天</option>)}
            </select>
          </label>}
        </div>
        <p>{modeHint(data, summary.available)}</p>
        {running && <dl aria-label="本机今日汇总">
          {summary.metrics.map(([name, value]) => (
            <div key={name}><dt>{name}</dt><dd>{value}</dd></div>
          ))}
        </dl>}
        {summary.unsupported && <p>当前系统或权限限制了{summary.unsupported}统计。{running && "相关数据以「—」显示。"}</p>}
        {isMac && summary.shortcutsRequested && data.shortcutsSupported === false && <details>
          <summary>如何在 macOS 上开启快捷键统计？</summary>
          <p>未允许输入监控时，复制、粘贴等快捷键次数显示「—」。{summary.keysAvailable && "仍可统计按键总次数。"}</p>
          <p>如需统计快捷键，可在「系统设置」→「隐私与安全」→「输入监控」中允许 Hachimodock。若仍未生效，请退出并重新打开客户端。</p>
        </details>}
      </>}
      <details>
        <summary>统计范围与设备连接</summary>
        <p>只保留本机当天的汇总。{summary?.shortcutsRequested && "快捷键只计 Ctrl 或 ⌘ 搭配 C、V、A、X、Z 的次数。"}不读取输入文字或剪贴板内容。</p>
        <p>设置仅对当前组件生效。通过 USB 或已配对的 Wi-Fi 连接设备后即可查看数据。下载和预览不会启动统计。</p>
      </details>
    </section>
  );
}
