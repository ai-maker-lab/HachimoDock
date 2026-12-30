/**
 * [Input] Resolve DeepSeek setup for followed agents. Consume DeviceSetup.jsx and DeviceDashboard.jsx.
 * [Output] Persistent desktop icon rail and responsive navigation for keyboard configuration, USB setup, authenticated Wi-Fi maintenance, Agent sessions and scoped foreground component input. Accessibility consent is requested by native Agent operations.
 *          Desktop startup restores pending avatar receipts after configuration is loaded. Only visible page enums enter navigation diagnostics.
 * [Pos] component node in pc/src
 * Confirmed USB unbinds recheck the connection before removal. OTA owners and home drafts survive temporary view changes.
 * [Sync] If this file changes, update this header and `pc/src/.folder.md`.
 */

import React, { useState, useEffect, useLayoutEffect, useCallback, useRef, lazy, Suspense } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import {
  ImagePlus,
  Loader2,
  MonitorSmartphone,
  Plus,
  Blocks,
  KeyRound,
  Keyboard,
  PanelLeftClose,
  PanelLeftOpen,
  Settings,
  Home,
} from "lucide-react";
import DeviceSetup from "./DeviceSetup";
import DeviceDashboard from "./DeviceDashboard";
import { SidebarThemePicker } from "./DesktopThemePicker.jsx";
import { sidebarCollapsed, saveSidebarCollapsed, sidebarShortcut, WIDE_SIDEBAR } from "./lib/sidebar-collapse.js";
import "./sidebar-rail.css";
import KeyboardConfiguration from "./dashboard/KeyboardConfiguration.jsx";
import { bindingRemovalScope } from "./shell/DeviceContext.pure.js";
import { dshFollowTarget } from "./lib/dsh-connection.js";
import { useDshFollowConnection } from "./dashboard/useDshFollowConnection.js";
const AppearanceGallery = lazy(() => import("./AppearanceGallery"));
const CustomAvatarWizard = lazy(() => import("./CustomAvatarWizard"));
const AppearanceDetail = lazy(() => import("./AppearanceDetail"));
const ComponentCenter = lazy(() => import("./ComponentCenter"));
import ComponentCenterBoundary from "./component-center/ComponentCenterBoundary.jsx";
const ApiSettings = lazy(() => import("./ApiSettings"));
const DeviceSettings = lazy(() => import("./DeviceSettings.jsx"));
const SmartHome = lazy(() => import("./SmartHome.jsx"));
import { DeviceContextProvider, useDeviceContext } from "./shell/DeviceContext.jsx";
import ToastStack, { ToastProvider, useToast } from "./shell/ToastStack.jsx";
import FirmwareUpdateNavItem from "./shell/FirmwareUpdateNavItem.jsx";
import {
  acknowledgeGenerationTask,
  initializeGenerationRecovery,
  subscribeGenerationTask,
} from "./lib/generation-task.js";
import { recordActivity } from "./lib/client-activity.js";
import { scheduleDesktopCheck } from "./lib/desktop-update.js";
import { UpdateHint } from "./DesktopUpdate.jsx";
import { version as clientVersion } from "../package.json";
import { initializeProviderConfigs } from "./lib/avatar-pipeline/provider-config.js";
import { observeActions } from "./lib/appearance-jobs.js";
import { emitApiConfigurationUpdated } from "./lib/api-configuration.js";
import { loadDesktopStartup, readDesktopConfigs } from "./lib/desktop-startup.js";
import { installBrowserExitProtection, setExitReason } from "./lib/exit-protection.js";
import { useFirmwareUpdating } from "./lib/firmware-progress.js";
import { supportsForegroundComponentKeys } from "./component-center/foreground-component-keys.js";
const ForegroundKeyboardLink = lazy(() => import("./component-center/ForegroundKeyboardLink.jsx"));

const DEV_DIRECT_DASHBOARD_BINDING = {
  boardDeviceId: "board-dev-direct-001",
  desktopDeviceId: "desktop-dev-direct-001",
  wifiSsid: "开发直达",
};

function devDirectDashboardBinding() {
  return import.meta.env.DEV && !hasTauriRuntime() ? DEV_DIRECT_DASHBOARD_BINDING : null;
}

function hasTauriRuntime() {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

function usePageActivity(page) {
  const previous = useRef(null);
  useEffect(() => {
    if (page && page !== previous.current) {
      recordActivity({ module: "ui", event: page, outcome: "info" });
    }
    previous.current = page;
  }, [page]);
}

export default function App() {
  useEffect(installBrowserExitProtection, []);
  useEffect(scheduleDesktopCheck, []);
  const [view, setView] = useState("loading");
  usePageActivity(view === "loading" ? view : null);
  const [binding, setBinding] = useState(null);
  const [detailAppearanceId, setDetailAppearanceId] = useState("");
  const [apiReturnView, setApiReturnView] = useState("");
  const [startupError, setStartupError] = useState("");
  const [configReadError, setConfigReadError] = useState("");
  const [configRetrying, setConfigRetrying] = useState(false);
  const retryConfigs = async () => {
    if (configRetrying) return;
    setConfigRetrying(true);
    try {
      await readDesktopConfigs(initializeProviderConfigs);
      setConfigReadError("");
      void initializeGenerationRecovery();
      emitApiConfigurationUpdated({});
    } catch (error) {
      setConfigReadError(error?.message || String(error));
    } finally {
      setConfigRetrying(false);
    }
  };
  const [startupAttempt, setStartupAttempt] = useState(0);

  const isPreviewBinding = useCallback((item) => {
    const boardId = String(item?.boardDeviceId || "").trim().toLowerCase();
    return boardId.includes("preview")
      || boardId === "board-ethernet-preview-001"
      || boardId === "board-preview-001";
  }, []);

  const enterBestAvailableDeviceSurface = useCallback((bindings) => {
    const stableBindings = Array.isArray(bindings)
      ? bindings.filter((item) => String(item?.boardDeviceId || "").trim() && !isPreviewBinding(item))
      : [];
    const devBinding = devDirectDashboardBinding();
    if (stableBindings.length > 0) {
      setBinding(stableBindings[stableBindings.length - 1]);
      setView("dashboard");
    } else if (devBinding) {
      setBinding(devBinding);
      setView("dashboard");
    } else {
      setBinding(null);
      setView("setup");
    }
  }, [isPreviewBinding]);

  useEffect(() => {
    let current = true;
    setStartupError("");
    loadDesktopStartup(initializeProviderConfigs, () => invoke("load_device_bindings"))
      .then(({bindings, configError}) => {
        if (!current) return;
        setConfigReadError(configError);
        enterBestAvailableDeviceSurface(bindings);
        // The gallery is lazy. Recover after native configuration is ready,
        // including when the desktop opens directly on the dashboard.
        if (!configError) void initializeGenerationRecovery();
      })
      .catch(error => {
        if (!current) return;
        if (!hasTauriRuntime()) enterBestAvailableDeviceSurface([]);
        else setStartupError(error?.message || String(error));
      });
    return () => { current = false; };
  }, [enterBestAvailableDeviceSurface, startupAttempt]);

  const handleSetupComplete = useCallback(async () => {
    const bindings = await invoke("load_device_bindings");
    if (!Array.isArray(bindings) || !bindings.some(item =>
      String(item?.boardDeviceId || "").trim() && !isPreviewBinding(item))) {
      throw new Error("设备绑定尚未读回，请重新扫描。");
    }
    enterBestAvailableDeviceSurface(bindings);
  }, [enterBestAvailableDeviceSurface, isPreviewBinding]);

  const handleUnbind = useCallback(async (direct) => {
    const boardId = String(binding?.boardDeviceId || "").trim();
    const scope = bindingRemovalScope(binding, direct);
    if (!scope) throw new Error("当前连接与绑定不一致，请重新确认设备。");
    const prompt = `确定解绑${direct.connected ? "当前设备" : "离线设备"} ${boardId} 吗？解绑后将返回设备连接页，本地形象与组件库不会删除。`;
    const confirmed = hasTauriRuntime()
      ? await ask(prompt, { title: "确认解绑设备", kind: "warning" })
      : (typeof window === "undefined" || window.confirm(prompt));
    if (!confirmed) return;
    if (boardId && hasTauriRuntime()) {
      const latest = await invoke("usb_get_status");
      if (typeof latest?.connected !== "boolean" || scope !== bindingRemovalScope(binding, latest)) {
        throw new Error("确认期间设备连接已改变，未解绑。请核对设备后重试。");
      }
      await invoke("remove_device_binding", {
        boardDeviceId: boardId,
        expectedConnectionId: direct.connected ? direct.connectionId : "",
        expectedBootId: direct.connected ? direct.bootId : "",
      });
    }
    setBinding(null);
    setView("setup");
  }, [binding?.boardDeviceId]);

  const handleOpenGallery = useCallback(() => {
    setDetailAppearanceId("");
    setView("gallery");
  }, []);

  const handleOpenComponents = useCallback(() => {
    setDetailAppearanceId("");
    setView("components");
  }, []);

  const handleEnterWizard = useCallback(() => setView("wizard"), []);

  const handleWizardExit = useCallback(() => setView("gallery"), []);

  const handleOpenDetail = useCallback((appearanceId) => {
    setDetailAppearanceId(appearanceId);
    setView("detail");
  }, []);

  const handleDetailBack = useCallback(() => {
    setDetailAppearanceId("");
    setView("gallery");
  }, []);

  const handleOpenApiSettings = useCallback(() => {
    if (view === "api") return;
    setApiReturnView(view);
    setView("api");
  }, [view]);

  const handleApiSettingsBack = useCallback(() => {
    setView(apiReturnView && apiReturnView !== "api"
      ? apiReturnView
      : binding
        ? "dashboard"
        : "gallery");
    setApiReturnView("");
  }, [apiReturnView, binding]);

  const galleryViews = new Set(["gallery", "wizard", "detail"]);
  const activeTab = view === "api"
    ? "api"
    : view === "keyboard" ? "keyboard" : view === "settings" ? "settings" : view === "home" ? "home" : view === "components"
      ? "components"
      : galleryViews.has(view)
        ? "gallery"
        : "device";

  if (view === "loading") {
    return (
      <div className="app-shell">
        <div className="auth-shell">
          <div className="auth-card">
            <div className="auth-loading">
              {startupError ? <div role="alert"><p>读取本机配置失败，原数据未清空。</p><p>{startupError}</p>
                <button className="btn-primary" onClick={() => setStartupAttempt(n => n + 1)}>重试</button></div>
                : <><Loader2 size={18} className="spin" /><span>正在打开管理端…</span></>}
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <ToastProvider>
      <DeviceContextProvider
        binding={binding}
        onBindingChange={setBinding}
      >
        <AppInner
          retryConfigs={retryConfigs} configRetrying={configRetrying}
          configReadError={configReadError}
          view={view}
          binding={binding}
          apiReturnView={apiReturnView}
          activeTab={activeTab}
          setView={setView}
          detailAppearanceId={detailAppearanceId}
          handleSetupComplete={handleSetupComplete}
          handleUnbind={handleUnbind}
          handleOpenGallery={handleOpenGallery}
          handleOpenComponents={handleOpenComponents}
          handleOpenApiSettings={handleOpenApiSettings}
          handleApiSettingsBack={handleApiSettingsBack}
          handleEnterWizard={handleEnterWizard}
          handleWizardExit={handleWizardExit}
          handleOpenDetail={handleOpenDetail}
          handleDetailBack={handleDetailBack}
        />
        <ToastStack />
      </DeviceContextProvider>
    </ToastProvider>
  );
}

function AppInner({
  retryConfigs, configRetrying,
  configReadError,
  view,
  binding,
  apiReturnView,
  activeTab,
  setView,
  detailAppearanceId,
  handleSetupComplete,
  handleUnbind,
  handleOpenGallery,
  handleOpenComponents,
  handleOpenApiSettings,
  handleApiSettingsBack,
  handleEnterWizard,
  handleWizardExit,
  handleOpenDetail,
  handleDetailBack,
}) {
  const { push, dismiss } = useToast();
  const [wizardDraft, setWizardDraft] = useState(false);
  const [navOpen, setNavOpen] = useState(false);
  const [rail, setRail] = useState(sidebarCollapsed);
  const toggleRail = useCallback(() => {
    setRail(!rail);
    saveSidebarCollapsed(!rail);
  }, [rail]);
  useEffect(() => {
    const wide = window.matchMedia(WIDE_SIDEBAR);
    const onKey = event => {
      if (!wide.matches || !sidebarShortcut(event) || document.querySelector('[aria-modal="true"], dialog[open]')) return;
      event.preventDefault();
      toggleRail();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleRail]);
  const navToggle = useRef(null);
  const contentRef = useRef(null);
  useLayoutEffect(() => {
    setNavOpen(false);
    if (document.activeElement?.closest(".app-sidebar")) contentRef.current?.focus({ preventScroll: true });
    if (contentRef.current) contentRef.current.scrollTop = 0;
    if (document.scrollingElement) document.scrollingElement.scrollTop = 0;
  }, [view]);
  const { refresh, usb, wifi, selectedAgentId, enabledAgents, agentOptions, pendingFollow, activeBoardDeviceId, currentComponent, appearanceSync } = useDeviceContext();
  const firmwareUpdating = useFirmwareUpdating();
  // One persistent owner for both USB dashboard and LAN-only follow paths.
  useDshFollowConnection(hasTauriRuntime() && !pendingFollow
    ? dshFollowTarget(selectedAgentId, enabledAgents, agentOptions) : "");
  // Keep the owner of pending work mounted across Wi-Fi reboot gaps. The live
  // context still controls every operation, never this retained board ID.
  const [retainedBoard, setRetainedBoard] = useState(null);
  const dashboardBinding = binding || (wifi ? { boardDeviceId: wifi.boardDeviceId } : retainedBoard);
  // A local button draft can keep its editor alive, but must not hide manual
  // setup or present an offline device as connected after explicit unbinding.
  const dashboardAvailable = Boolean(binding || wifi || retainedBoard?.updating);
  const isDashboard = dashboardAvailable && (view === "dashboard" || (view === "setup" && !binding));
  const isSetup = (view === "setup" && (Boolean(binding) || !dashboardAvailable)) || (view === "dashboard" && !dashboardAvailable);
  usePageActivity(isDashboard ? "dashboard" : isSetup ? "setup" : view);
  const lastEpochRef = useRef(0);
  const generationToastRef = useRef(null);
  const [componentsVisited, setComponentsVisited] = useState(view === "components");
  useEffect(() => { if (view === "components") setComponentsVisited(true); }, [view]);
  const [homeVisited, setHomeVisited] = useState(view === "home");
  useEffect(() => { if (view === "home") setHomeVisited(true); }, [view]);
  const [settingsVisited, setSettingsVisited] = useState(view === "settings");
  useEffect(() => { if (view === "settings") setSettingsVisited(true); }, [view]);
  const [apiVisited, setApiVisited] = useState(view === "api");
  const [wirelessMaintenanceRequest, setWirelessMaintenanceRequest] = useState(0);
  const [pairingScrollRequest, setPairingScrollRequest] = useState(0);
  const openWirelessMaintenance = useCallback(() => {
    setWirelessMaintenanceRequest(request => request + 1);
    setView("settings");
  }, [setView]);
  const openWifiPairing = useCallback(() => {
    setPairingScrollRequest(request => request + 1);
    setView("settings");
  }, [setView]);
  useEffect(() => { if (view === "api") setApiVisited(true); }, [view]);

  useEffect(() => observeActions((job, result) => {
    if (!result) return;
    if (result.record) void refresh().catch(() => {});
    if (view === "detail" && detailAppearanceId === job.appearanceId && !result.error) return;
    push({ tone: result.error ? "error" : "success",
      title: result.error ? "单个动作生成未完成" : "形象动作已更新",
      message: result.error || result.record.name,
      action: { label: "查看", onClick: () => handleOpenDetail(job.appearanceId) } });
  }), [refresh, push, view, detailAppearanceId, handleOpenDetail]);

  const handleSetupCompleteWithRefresh = useCallback(async () => {
    await refresh();
    await handleSetupComplete();
  }, [handleSetupComplete, refresh]);

  useEffect(() => {
    return subscribeGenerationTask((s) => {
      setExitReason("avatar-generation",s.status === "running" ? "形象生成尚未完成" : "");
      // Closing the gallery result or starting another run also removes its
      // persistent toast. Clear the ref first: dismiss can notify this listener.
      if (s.status !== "completed" && s.status !== "failed") {
        const id = generationToastRef.current;
        generationToastRef.current = null;
        if (id !== null) dismiss(id);
        return;
      }
      if (s.completionEpoch <= lastEpochRef.current) return;
      lastEpochRef.current = s.completionEpoch;
      if (s.status === "completed") {
        refresh().catch((err) => {
          console.warn("[App] refresh after avatar generation failed", err);
        });
      }
      generationToastRef.current = push({
        tone: s.status === "completed" ? "success" : "error",
        title:
          s.status === "completed"
            ? `「${s.appearanceName}」${s.progress?.referenceImageError || s.resumable ? "部分生成完成" : "生成完成"}`
            : `「${s.appearanceName}」${s.appearanceId ? "部分已保存，后续未完成" : "生成失败"}`,
        message: s.status === "failed" ? s.error : s.progress?.referenceImageError ? s.progress.message : "",
        ttl: 0,
        onDismiss: () => acknowledgeGenerationTask(s.completionEpoch),
        action: s.appearanceId
          ? {
              label: "查看",
              onClick: () => {
                acknowledgeGenerationTask(s.completionEpoch);
                handleOpenDetail(s.appearanceId);
              },
            }
          : null,
      });
    });
  }, [push, dismiss, handleOpenDetail, refresh]);

  return (
    <div className="app-shell">
      <div className="app-layout" data-icon-rail={rail}>
        <aside className="app-sidebar" data-expanded={navOpen} onKeyDown={event => {
          if (event.key === "Escape" && navOpen) {
            setNavOpen(false);
            navToggle.current?.focus();
          }
        }}>
          <div className="sidebar-head">
            <div className="sidebar-brand">
              <span className="sidebar-brand__copy">
                <strong className="sidebar-brand-name">HachimoDock</strong>
                <span>桌宠管理端 · v{clientVersion}</span>
              </span>
            </div>
          </div>
          <button type="button" className="btn-secondary compact-nav-toggle" ref={navToggle}
            aria-controls="main-navigation" aria-expanded={navOpen} onClick={event => {
              event.currentTarget.focus({ preventScroll: true });
              setNavOpen(value => !value);
            }}>
            {{ device: "桌宠伙伴", gallery: "形象画廊", components: "组件中心", home: "智能家居",
              keyboard: "键盘配置", api: "模型配置", settings: "其它设置" }[activeTab]}
            <span>{navOpen ? "收起导航" : "展开导航"}</span>
          </button>
          <nav className="sidebar-nav" id="main-navigation" aria-label="主导航" onClick={event => {
            if (navOpen && event.target.closest("button[aria-current]")) {
              setNavOpen(false);
              navToggle.current?.focus();
            }
          }}>
            <button
              type="button"
              className={`sidebar-nav__item ${activeTab === "device" ? "is-active" : ""}`} aria-current={activeTab === "device" ? "page" : undefined}
              onClick={() => setView(dashboardAvailable ? "dashboard" : "setup")}
              title="桌宠伙伴"
            >
              <MonitorSmartphone size={16} />
              <span className="sidebar-nav-label">桌宠伙伴</span>
            </button>
            <button
              type="button"
              className={`sidebar-nav__item ${activeTab === "gallery" ? "is-active" : ""}`} aria-current={activeTab === "gallery" ? "page" : undefined}
              onClick={handleOpenGallery}
              title="形象画廊"
            >
              <ImagePlus size={16} />
              <span className="sidebar-nav-label">形象画廊</span>
            </button>
            <button
              type="button"
              className={`sidebar-nav__item ${activeTab === "components" ? "is-active" : ""}`} aria-current={activeTab === "components" ? "page" : undefined}
              onClick={handleOpenComponents}
              title="组件中心"
            >
              <Blocks size={16} />
              <span className="sidebar-nav-label">组件中心</span>
            </button>
            <button type="button" className={`sidebar-nav__item ${activeTab === "home" ? "is-active" : ""}`} aria-current={activeTab === "home" ? "page" : undefined} onClick={() => setView("home")} title="智能家居">
              <Home size={16} /><span className="sidebar-nav-label">智能家居</span>
            </button>
            <button type="button" className={`sidebar-nav__item ${activeTab === "keyboard" ? "is-active" : ""}`} aria-current={activeTab === "keyboard" ? "page" : undefined} onClick={() => setView("keyboard")} title="键盘配置">
              <Keyboard size={16} /><span className="sidebar-nav-label">键盘配置</span>
            </button>
            <button
              type="button"
              className={`sidebar-nav__item ${activeTab === "api" ? "is-active" : ""}`} aria-current={activeTab === "api" ? "page" : undefined}
              onClick={handleOpenApiSettings}
              title="模型配置"
            >
              <KeyRound size={16} />
              <span className="sidebar-nav-label">模型配置</span>
            </button>
            <button type="button" className={`sidebar-nav__item ${activeTab === "settings" ? "is-active" : ""}`} aria-current={activeTab === "settings" ? "page" : undefined} onClick={() => setView("settings")} title="其它设置">
              <Settings size={16} /><span className="sidebar-nav-label">其它设置</span><UpdateHint />
            </button>
            <FirmwareUpdateNavItem usb={usb} wifi={wifi} />
          </nav>
          {!activeBoardDeviceId && (
            <button type="button" className="sidebar-bind" title="绑定设备" onClick={() => setView("setup")}>
              <Plus size={14} /><span>绑定设备</span>
            </button>
          )}
          <SidebarThemePicker>
            <button type="button" className="sidebar-rail-toggle"
              aria-label={rail ? "展开侧边栏" : "收起侧边栏"}
              title={rail ? "展开侧边栏" : "收起侧边栏"}
              aria-controls="main-navigation" aria-expanded={!rail}
              aria-keyshortcuts={"Meta+\\ Control+\\"} onClick={toggleRail}>
              {rail ? <PanelLeftOpen size={18} aria-hidden="true" /> : <PanelLeftClose size={18} aria-hidden="true" />}
            </button>
          </SidebarThemePicker>
        </aside>
        <section className="app-main">
          <main className="app-content" ref={contentRef} tabIndex={-1} data-foreground-key-page={view}>
            {!isSetup && hasTauriRuntime() && supportsForegroundComponentKeys(view) && (
              <Suspense fallback={null}>
                <ForegroundKeyboardLink view={view} usb={usb} wifi={wifi} surfaceRef={contentRef}
                  componentId={currentComponent?.id} blocked={firmwareUpdating || appearanceSync?.pending} />
              </Suspense>
            )}
            {configReadError && <div className="message-banner message-banner--warning" role="alert">
              <strong>已有 API 配置暂时无法读取，原文件已保留。</strong>
              <p>设备管理和本地组件仍可使用；依赖这些凭据的服务暂不可用。不会自动清空或覆盖原配置。</p>
              <p>{configReadError}</p>
              <button type="button" className="btn-secondary btn-sm" disabled={configRetrying} onClick={retryConfigs}>
                {configRetrying ? "读取中…" : "重新读取配置"}
              </button>
            </div>}
            <Suspense fallback={<p role="status">正在载入页面…</p>}>
            {isSetup && <>
              <DeviceSetup onComplete={handleSetupCompleteWithRefresh} onOpenPairing={openWifiPairing} />
            </>}
            {!dashboardBinding && view === "keyboard" && <KeyboardConfiguration usb={usb} />}
            {dashboardBinding && (
              <DeviceDashboard
                onOpenDeviceSettings={() => setView("settings")}
                active={isDashboard}
                keyboardActive={view === "keyboard"}
                binding={dashboardBinding}
                onSwitchToSetup={() => setView("setup")}
                onRetainBoard={setRetainedBoard}
                onUnbind={!wifi && bindingRemovalScope(binding, usb) ? () => handleUnbind(usb) : undefined}
                onOpenGallery={handleOpenGallery}
                onOpenDetail={handleOpenDetail}
                onOpenApiSettings={handleOpenApiSettings}
              />
            )}
            {(view === "gallery" || (view === "api" && apiReturnView === "gallery")) && (
              <div hidden={view !== "gallery"}>
              <AppearanceGallery
                binding={binding}
                hasWizardDraft={wizardDraft}
                onEnterWizard={handleEnterWizard}
                onOpenDetail={handleOpenDetail}
                onOpenApiSettings={handleOpenApiSettings}
              />
              </div>
            )}
            {(wizardDraft || view === "wizard" || (view === "api" && apiReturnView === "wizard")) && (
              <div hidden={view !== "wizard"}>
                <CustomAvatarWizard
                  active={view === "wizard"}
                  hasDraft={wizardDraft}
                  onDraftChange={setWizardDraft}
                  onBack={handleWizardExit}
                  onExit={() => { setWizardDraft(false); handleWizardExit(); }}
                  onOpenApiSettings={handleOpenApiSettings}
                />
              </div>
            )}
            {(view === "detail" || (view === "api" && apiReturnView === "detail"))
              && detailAppearanceId && (
                <div hidden={view !== "detail"}>
                  <AppearanceDetail
                    appearanceId={detailAppearanceId}
                    boardDeviceId={usb.connected && (!binding?.boardDeviceId || binding.boardDeviceId === usb.boardDeviceId)
                      ? usb.boardDeviceId : ""}
                    wifiConnected={Boolean(wifi)}
                    onBack={handleDetailBack}
                    onOpenApiSettings={handleOpenApiSettings}
                  />
                </div>
            )}
            {(componentsVisited || view === "components") && (
              <div hidden={view !== "components"}>
                <ComponentCenterBoundary><ComponentCenter active={view === "components"} onOpenWirelessMaintenance={openWirelessMaintenance} /></ComponentCenterBoundary>
              </div>
            )}
            {(apiVisited || view === "api") && (
              <div hidden={view !== "api"}>
                <ApiSettings active={view === "api"} onBack={handleApiSettingsBack} configReadError={configReadError} />
              </div>
            )}
            {(homeVisited || view === "home") && <SmartHome active={view === "home"} />}
            {(settingsVisited || view === "settings") && <div hidden={view !== "settings"}><DeviceSettings usb={usb} wifi={wifi} active={view === "settings"}
              wirelessMaintenanceRequest={wirelessMaintenanceRequest} pairingScrollRequest={pairingScrollRequest} /></div>}
            </Suspense>
          </main>
        </section>
      </div>
    </div>
  );
}
