import React, { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Card from "./shell/Card.jsx";
import Switch from "./shell/Switch.jsx";
import Button from "./shell/Button.jsx";

export default function DesktopLogin({ active = true }) {
  const [status, setStatus] = useState(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const writing = useRef(false);
  const revision = useRef(0);

  const request = useCallback(async enabled => {
    if (writing.current) return;
    const change = typeof enabled === "boolean";
    const ticket = ++revision.current;
    writing.current = change;
    setPending(true);
    setError("");
    try {
      const next = change
        ? await invoke("set_desktop_login", { enabled })
        : await invoke("desktop_login_status");
      if (revision.current !== ticket) return;
      if (typeof next?.available !== "boolean" || typeof next.enabled !== "boolean") {
        throw new Error("暂时无法读取登录设置。");
      }
      setStatus(next);
    } catch (problem) {
      if (revision.current !== ticket) return;
      setError(typeof problem === "string" ? problem : "暂时无法确认登录设置，请重新读取。");
    } finally {
      if (change) writing.current = false;
      if (revision.current === ticket) setPending(false);
    }
  }, []);

  useEffect(() => {
    if (!active) return;
    const refresh = () => void request();
    refresh();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [active, request]);

  return <Card id="desktop-login" title="登录时后台运行"
    subtitle="下次登录电脑时启动 Hachimodock，不打开主窗口。可从菜单栏或系统托盘打开或退出。"
    actions={<Switch ariaLabel="登录时后台运行" aria-describedby="desktop-login-status"
      checked={status?.enabled === true} disabled={!active || !status?.available || pending || Boolean(error)}
      onCheckedChange={enabled => void request(enabled)} />}>
    <p id="desktop-login-status" className="device-settings__keyboard-status" role="status">
      {pending && writing.current ? "正在更新登录设置…" : error || status?.message || "正在读取登录设置…"}
    </p>
    {error && <Button size="small" disabled={pending} onClick={() => void request()}>重新读取</Button>}
  </Card>;
}
