/**
 * [Input] component metadata, exact-source current state, resolved gameplay bindings,
 *         board-authoritative global-exit control, component-scope/conflict state, live-device state, and actions.
 * [Output] Structured preview/sync confirmation with a device-preview overview and
 *          mapping-aware game instructions,
 *          dedicated button-mapping workspace, duplicate-input guard, consolidated
 *          sync-impact panel without ambiguous current-component replacement copy,
 *          dynamic global-return guidance, repeatable sync/update, and one consolidated delete entry.
 *          Stock-source components also host the full-width watchlist/typeahead editor.
 * [Pos] component node in pc/src/component-center
 * [Sync] If this file changes, update `pc/src/component-center/.folder.md`.
 */

import WorkflowConfirm from "./WorkflowConfirm.jsx";
import OfflineEditionButton from "./OfflineEditionButton.jsx";
import React, { useEffect, useRef } from "react";
import { AlertTriangle, Download, RotateCcw, Save, Settings2, Trash2, X } from "lucide-react";
import Button from "../shell/Button";
import { buildComponentPlayGuide } from "./binding-labels";
import { componentKindLabel, resolveComponentKind } from "./CandidateCard";
import { missingDashboardGlyphs } from "./device-text.js";
import DeviceScreenPreview from "./DeviceScreenPreview";

import StockWatchlist from "./StockWatchlist.jsx";
import CodexAccounts from "./CodexAccounts.jsx";
import PythonPlugin from "./PythonPlugin.jsx";
import DesktopActivityPanel from "./DesktopActivityPanel.jsx";
import { hasDesktopActivity } from "./desktop-activity.js";
import { hasCodexAccounts, supportsCodexAccountManager } from "./codex-accounts-model.js";
import LocalDataPanel from "./LocalDataPanel.jsx";
import MusicPlayer from "./MusicPlayer.jsx";
import ComponentMediaPanel from "./ComponentMediaPanel.jsx";
import ComponentAppPanel from "./ComponentAppPanel.jsx";
import { LOCAL_SOURCES, AUTH_SOURCES } from "./local-widget-model.js";
import AuthProviderPanel from "./AuthProviderPanel.jsx";
import WasmConfigPanel from "./WasmConfigPanel.jsx";
import DesktopInputPanel from "./DesktopInputPanel.jsx";
import { validInputFlags } from "./desktop-input.js";
import {ProgramBackgroundStart} from './ProgramBackground.jsx';

import {componentFeatures, hasPythonPlugin} from "./component-features.js";

const WasmComponentPreview = React.lazy(() => import("./WasmComponentPreview.jsx"));

export default function ComponentPreviewModal({
  active: pageActive = true,
  keyTarget = false,
  inputScope,
  capabilityTarget,
  component,
  usb,
  kind,
  isLocal,
  isInstalled = false,
  currentComponent,
  isCurrent,
  singleSlotReplacement = false,
  deviceConnected,
  installing,
  bindings = [],
  bindingConflict = "",
  reservedEvents = [],
  globalExitControl = "SW1",
  getControlOptions,
  onBindingChange,
  onResetBindings,
  componentButtonsWillApply = false,
  installBlockedReason = "",
  onInstall: install,
  onRepairThumbnail,
  onDelete: remove,
  onClose: close,
  onSourceChange,
  onEditionImported,
}) {
  const [visible, setVisible] = React.useState(() => !document.hidden);
  const [stock, setStock] = React.useState(null);
  const [local, setLocal] = React.useState(null);
  const [dirty, setDirty] = React.useState(false);
  const [leave, setLeave] = React.useState(null);
  useEffect(() => {
    const changed = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange", changed);
    return () => document.removeEventListener("visibilitychange", changed);
  }, []);
  const active = pageActive && visible;
  const guard = action => dirty ? setLeave(() => action) : action?.();
  const onClose = () => guard(close);
  const onInstall = install && (() => guard(install));
  const onDelete = remove && (() => guard(remove));
  const stockPanel = component.dataSource === "stocks.watchlist" || component.id === "stock-watchlist";
  const localSnapshot = LOCAL_SOURCES.has(component.dataSource) && component.dataSource !== "todos.upcoming"
    ? (local?.source === component.dataSource ? local.value : null) : undefined;
  const missingGlyphs = React.useMemo(() => missingDashboardGlyphs([component.dashboard, component.mediaSurface, component.defaultBindings, component.pcApplication?.content]), [component.dashboard, component.mediaSurface, component.defaultBindings, component.pcApplication]);
  const isDeviceOnly = component.isDeviceOnly === true;
  const isUpdatingCurrent = !isDeviceOnly && (
    typeof isCurrent === "boolean"
      ? isCurrent
      : Boolean(currentComponent?.id && currentComponent.id === component.id)
  );
  const switchControls = ["SW1", "SW2", "SW3"];
  const resolvedKind = resolveComponentKind(kind, component.gameType);
  const componentKind = componentKindLabel(resolvedKind);
  const playGuide = resolvedKind === "game"
    ? buildComponentPlayGuide(bindings.length > 0 ? bindings : component.defaultBindings)
    : "";
  const dialogRef = useRef(null);
  const startsWithKeys = useRef(keyTarget);
  const returnFocusRef = useRef(null);
  const onCloseRef = useRef(onClose);
  const installingRef = useRef(installing);
  onCloseRef.current = onClose;
  installingRef.current = installing;

  useEffect(() => {
    if (!returnFocusRef.current) returnFocusRef.current = document.activeElement;
    const dialogElement = dialogRef.current;
    if (startsWithKeys.current) dialogElement?.focus({ preventScroll: true });
    else dialogElement?.querySelector("button")?.focus();
    const handleKeyDown = (event) => {
      if (event.isComposing || event.keyCode === 229) return;
      if (!dialogRef.current?.getClientRects().length) return;
      if (event.key === "Escape" && !installingRef.current) {
        event.preventDefault();
        onCloseRef.current?.();
        return;
      }
      if (event.key !== "Tab") return;
      const focusable = Array.from(dialogRef.current?.querySelectorAll(
        'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [href], [tabindex]:not([tabindex="-1"])',
      ) || []);
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && (document.activeElement === first || document.activeElement === dialogElement)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("keydown", handleKeyDown);
      window.setTimeout(() => {
        if (dialogElement?.isConnected || document.querySelector('[aria-modal="true"]')) return;
        const previous = returnFocusRef.current;
        if (previous?.isConnected && typeof previous.focus === "function") previous.focus();
      }, 0);
    };
  }, []);

  const features = componentFeatures(component,capabilityTarget);
  const configBoardId = capabilityTarget?.boardDeviceId || "";
  return (
    <>
    <div
      className="modal-backdrop"
      onClick={() => {
        if (!installing) onClose();
      }}
    >
      <div
        ref={dialogRef}
        tabIndex={keyTarget ? -1 : undefined}
        className="modal-card modal-card--preview"
        role="dialog"
        aria-modal="true"
        aria-labelledby="component-preview-modal-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div>
            <h3 className="modal-title" id="component-preview-modal-title">
              {isUpdatingCurrent
                  ? (resolvedKind === "game" ? "调整小游戏按钮" : "调整工具组件")
                : isDeviceOnly
                  ? "设备包详情"
                : isInstalled
                  ? "已同步组件详情"
                  : "装到设备"}
            </h3>
            <div className="modal-subtitle">{component.name}</div>
          </div>
          <Button
            variant="icon"
            size="small"
            onClick={onClose}
            aria-label="关闭组件详情"
            disabled={installing}
          >
            <X size={16} />
          </Button>
        </div>
        <div className="modal-body">
          {component.sourceAlternatives?.length>1&&<label className="component-source-picker">资源来源（切换会放弃未保存的按钮草稿）<select aria-label="选择组件来源" value={component.isLocal?'local':'builtin'} onChange={e=>{const selected=component.sourceAlternatives.find(c=>Boolean(c.isLocal)===(e.target.value==='local'));if(selected)guard(()=>onSourceChange?.({...selected,sourceAlternatives:component.sourceAlternatives}));}} disabled={installing}>{component.sourceAlternatives.map(c=><option key={c.isLocal?'local':'builtin'} value={c.isLocal?'local':'builtin'}>{c.isLocal?'本地创作 / 下载':'客户端内置'} · {c.version||'版本未知'}</option>)}</select></label>}
          <p className="component-preview-mode">{isDeviceOnly?'设备清单信息：本机没有安装源，不能试玩、修改按钮或重新同步；可以查看信息或移除设备副本。':validInputFlags(component.desktopInput)?'下方画面是本机预览。电脑输入直接发给设备上打开的组件，关闭详情不会撤销已发送的内容。':component.appRuntime?.program?'画面为本机预览；后台程序按钮实际控制设备已安装版本。预览与设备存档独立，不会自动安装、录音或播放。':component.pcApplication||component.pcExtension||LOCAL_SOURCES.has(component.dataSource)||component.dataSource==='stocks.watchlist'?'真实服务控制：服务设置和数据操作会立即保存；底部“取消”只放弃未同步的按钮设置，不撤销已执行的服务操作。':'试玩预览：此处操作不会修改设备存档。按钮设置仅在同步成功后保存，取消不会修改设置。'}</p>
          <section aria-label="功能与数据来源"><h4>功能与数据来源</h4>
            {features.rows.length ? <dl>{features.rows.map(row=><React.Fragment key={row.id}><dt>{row.label}</dt><dd>{row.detail}{row.evidence&&<details><summary>查看所需能力</summary><small>{row.evidence}</small></details>}</dd></React.Fragment>)}</dl> : <p>{features.summary}</p>}
          </section>
          <ProgramBackgroundStart key={`${component.id}:${component.versionHash}`} component={component} isInstalled={isInstalled} installing={installing}/>
          {hasCodexAccounts(component) && !supportsCodexAccountManager(component, navigator.platform) && (
            <p className="muted small">此平台暂不支持独立的 Codex 多账号看板。当前账号的额度可在首页跟随 Codex 后查看。</p>
          )}
          {supportsCodexAccountManager(component, navigator.platform) && <CodexAccounts active={active} key={`accounts-${component.id}:${component.versionHash}`} component={component} />}
          {hasPythonPlugin(component) && <PythonPlugin key={`python-${component.id}:${component.versionHash}`} component={component} />}
          {!isDeviceOnly && component.valid !== false && hasDesktopActivity(component) && (
            <DesktopActivityPanel active={active} componentId={component.id} key={`activity-${component.id}:${component.versionHash}`} />
          )}
          {(component.mediaSource === "audio.player" || component.id === "music-player") && <MusicPlayer active={active} />}
          {component.pcExtension && <ComponentMediaPanel active={active} key={`${component.id}:${component.versionHash}`} component={component} />}
          {component.pcApplication && <ComponentAppPanel onDraftChange={setDirty} key={`${component.id}:${component.versionHash}`} component={{...component,defaultBindings:bindings}} active={active} />}
          {component.wasmConfig && <WasmConfigPanel key={`wasm-cfg-${component.id}:${component.versionHash}:${configBoardId}`} component={component} boardDeviceId={configBoardId} />}
          {!isDeviceOnly && component.valid !== false && (
            <DesktopInputPanel component={component} boardDeviceId={configBoardId} active={active && !installing}
              keyTarget={keyTarget} scope={inputScope} />
          )}
          {(LOCAL_SOURCES.has(component.dataSource)||component.pcApplication?.service==="todos") && <LocalDataPanel active={active} onSnapshot={setLocal} key={component.id} source={component.pcApplication?.service==="todos"?"todos.upcoming":component.dataSource} deviceChecklist={component.pcApplication?.service==="todos"} />}
          {AUTH_SOURCES.has(component.dataSource) && <AuthProviderPanel key={`auth-${component.id}`} source={component.dataSource} />}
          {stockPanel && (
            <StockWatchlist key={component.id} usb={usb} active={active} onSnapshot={setStock} />
          )}
          <div className="component-preview-modal__layout">
            <aside className="component-preview-modal__overview" aria-label="组件预览与说明">
              {(component.wasmPreview || (!component.pcApplication && !component.pcExtension
                && component.mediaSource !== "audio.player" && component.id !== "music-player")) && <div className="component-preview-modal__screen">
                {component.wasmPreview ? (
                  <React.Suspense fallback={<div role="status">正在加载 WASM 试玩</div>}>
                    <WasmComponentPreview
                      key={`${component.id}:${component.libraryPath || "builtin"}:${component.wasmPreview.sha256}`}
                      component={component} bindings={bindings} active={active} reservedEvents={reservedEvents}
                    />
                  </React.Suspense>
                ) : (
                  <DeviceScreenPreview component={{...component,defaultBindings:bindings}} className="component-preview-modal__device" active={active} interactive reservedEvents={reservedEvents} sharedStock={stockPanel ? stock : undefined} sharedLocal={localSnapshot} />
                )}
              </div>}
              <div className="component-preview-modal__summary">
                {missingGlyphs && <p role="status">设备字库缺少字符：{missingGlyphs}</p>}
                <div className="component-preview-modal__summary-tags">
                  <span className={`candidate-card__badge candidate-card__badge--${isLocal ? "custom" : "builtin"}`}>
                    {component.isDeviceOnly ? "设备包" : isLocal ? "本机" : "内置"}
                  </span>
                  <span className="component-preview-modal__kind">{componentKind}</span>
                </div>
                {component.goal && <p>{component.goal}</p>}
                {!isDeviceOnly && onEditionImported && (
                  <OfflineEditionButton componentId={component.id} disabled={installing} onImported={onEditionImported} />
                )}
                {playGuide && (
                  <p className="component-preview-modal__play-guide">
                    <strong>怎么玩：</strong>{playGuide}
                  </p>
                )}
              </div>
            </aside>
            <div className="component-preview-modal__workspace">
              {bindings.length > 0 && (
                <section className="component-preview-modal__bindings">
                  <header>
                    <div>
                      <h4><Settings2 size={13} /> 这个组件的按钮</h4>
                      <p>改键后动作逻辑不变，全局退出优先。R373 起，按键语音和实时对话都只在宠物主页启动。</p>
                    </div>
                    <Button
                      variant="ghost"
                      size="small"
                      onClick={onResetBindings}
                      disabled={installing}
                    >
                      <RotateCcw size={14} /> 恢复默认
                    </Button>
                  </header>
                  <div className="component-preview-modal__switch-strip" aria-label="SW1、SW2、SW3 当前映射">
                    {switchControls.map((control) => {
                      const assigned = bindings.filter((binding) => binding.control === control);
                      return (
                        <div
                          className={`component-preview-modal__switch${assigned.length ? " is-assigned" : ""}`}
                          key={control}
                        >
                          <span>{control}</span>
                          <strong>
                            {assigned.length
                              ? assigned.map((binding) => binding.label).join(" / ")
                              : control === globalExitControl ? "全局退出" : "可分配"}
                          </strong>
                        </div>
                      );
                    })}
                  </div>
                  <ul>
                    {bindings.map((b, i) => (
                      <li key={b.action || i}>
                        <div>
                          <strong>{b.label}</strong>
                          <small>{b.controlHelp}</small>
                        </div>
                        <select
                          className="component-preview-modal__binding-select"
                          aria-label={`${b.label} 的按钮`}
                          value={b.controlLabel}
                          onChange={(event) => onBindingChange?.(b, event.target.value)}
                          disabled={installing}
                        >
                          {(getControlOptions?.(b) || []).map((option) => (
                            <option
                              key={option.event}
                              value={option.label}
                              disabled={option.disabled}
                            >
                              {option.label}{option.disabled ? `（${option.disabledReason || "已占用"}）` : ""}
                            </option>
                          ))}
                        </select>
                      </li>
                    ))}
                  </ul>
                  {bindingConflict && (
                    <p className="component-preview-modal__binding-error">
                      按钮冲突：{bindingConflict}
                    </p>
                  )}
                </section>
              )}
            </div>
          </div>
          {(componentButtonsWillApply
            || installBlockedReason
            || !deviceConnected
            || isDeviceOnly
            || singleSlotReplacement) && (
            <div className="component-preview-modal__impact" role="note">
              <div className="component-preview-modal__impact-title">
                <AlertTriangle size={15} aria-hidden="true" />
                <strong>{isDeviceOnly ? "设备包信息" : "同步影响"}</strong>
              </div>
              <div>
                {singleSlotReplacement && currentComponent && (
                  <p>
                    <b>当前设备是单槽模式。</b>
                    确认后会用这个组件替换 <b>{currentComponent.name}</b>；
                    旧组件不会保留在板端，但仍保留在本机组件库。
                  </p>
                )}
                {isInstalled && !isUpdatingCurrent && !isDeviceOnly && !singleSlotReplacement && (
                  <p>这个组件已同步到设备；确认后会重新同步配置和按钮。</p>
                )}
                {componentButtonsWillApply && (
                  <p>
                    <b>组件按钮仅包含游戏或工具动作。</b>
                    退出始终跟随设备全局设置；当前退出键是 {globalExitControl}，不会写入组件包。
                  </p>
                )}
                {installBlockedReason && (
                  <p><b>暂时无法安装。</b>{installBlockedReason}</p>
                )}
                {!deviceConnected && (
                  <p>设备离线，需要 USB 直连或上线后才能同步</p>
                )}
              </div>
            </div>
          )}
        </div>
        <div className="modal-footer component-preview-modal__footer">
          <p className="component-preview-modal__footer-copy">
            {isDeviceOnly
              ? "这是设备回报的组件包；本机没有对应安装源。"
              : isUpdatingCurrent
              ? "保存后会立即同步组件与按钮映射。"
              : singleSlotReplacement
                ? "确认后会替换板端唯一组件，并立即启用。"
              : isInstalled
                ? "确认后会重新同步组件配置和按钮。"
              : "确认后会通过当前设备连接下发组件与按钮映射。"}
          </p>
          <div className="component-preview-modal__footer-actions">
            {typeof onDelete === "function" && (
              <Button
                variant="danger"
                className="component-preview-modal__action component-preview-modal__action--delete"
                onClick={onDelete}
                disabled={installing}
              >
                <Trash2 size={15} />
                删除
              </Button>
            )}
            <Button
              variant="secondary"
              className="component-preview-modal__action"
              onClick={onClose}
              disabled={installing}
            >
              {isDeviceOnly ? "关闭" : "取消"}
            </Button>
            {onRepairThumbnail && <Button variant="secondary" disabled={installing} onClick={onRepairThumbnail}>仅补设备封面</Button>}
            {!isDeviceOnly && typeof onInstall === "function" && (
              <Button
                variant="primary"
                className="component-preview-modal__action"
                onClick={onInstall}
                loading={installing}
                loadingLabel="同步中…"
                disabled={
                  !deviceConnected
                  || Boolean(bindingConflict)
                  || Boolean(installBlockedReason)
                }
              >
                {isUpdatingCurrent || isInstalled ? (
                  <><Save size={15} /> 保存并同步</>
                ) : singleSlotReplacement ? (
                  <><Download size={15} /> 替换并启用</>
                ) : (
                  <><Download size={15} /> 同步到设备</>
                )}
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
    {leave && <WorkflowConfirm title="放弃未保存的修改？" description="笔记或网络白名单有尚未保存的内容。"
      confirmLabel="放弃并继续" onCancel={() => setLeave(null)} onConfirm={() => { setLeave(null); leave(); }} />}
    </>
  );
}
