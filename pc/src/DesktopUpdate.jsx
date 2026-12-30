import React, { useSyncExternalStore } from "react";
import Card from "./shell/Card.jsx";
import Button from "./shell/Button.jsx";
import { desktopUpdate } from "./lib/desktop-update.js";
import { version } from "../package.json";

function useUpdate() {
  return useSyncExternalStore(desktopUpdate.subscribe,desktopUpdate.getSnapshot,desktopUpdate.getSnapshot);
}
export function UpdateHint() {
  return useUpdate().phase==="available" ? <span className="desktop-update-hint">有新版</span> : null;
}
export default function DesktopUpdate() {
  const { phase, release, percent, message, downloading, cancelling } = useUpdate();
  const busy = phase==="installing" || phase==="restarting";
  const description = {
    idle:"从哈基米社区获取客户端更新。安装前会请你确认。",
    checking:"正在检查客户端版本…",
    latest:"已是最新版本。",
    available:release && ("新版本 v"+release.version+" · "+(release.size/1000000).toFixed(1)+" MB"),
    installing: cancelling ? "正在取消下载…" : percent===100 ? "正在校验并准备安装…" : percent ? "正在下载更新 "+percent+"%" : "正在准备更新…",
    restarting:"正在启动新版本或安装程序…",
    error:message
  }[phase];
  return <Card id="desktop-update" title="客户端更新" subtitle={"当前版本 v"+version}
    actions={phase==="available" ?
      <Button variant="primary" size="small" onClick={()=>void desktopUpdate.install()}>下载并安装</Button> :
      phase==="installing" && downloading ?
      <Button size="small" disabled={cancelling} onClick={()=>void desktopUpdate.cancel()}>取消下载</Button> :
      <Button size="small" disabled={busy||phase==="checking"} onClick={()=>void desktopUpdate.check()}>检查更新</Button>}>
    <div className="desktop-update" aria-live="polite">
      <div>{description}</div>
      {busy && <progress aria-label="客户端更新进度" max={100} value={percent||undefined} />}
      {phase==="available" && release.notes && <p>{release.notes}</p>}
    </div>
  </Card>;
}
