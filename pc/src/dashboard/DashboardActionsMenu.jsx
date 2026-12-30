/**
 * [Input] onSendTest / onCopyDesktopId / onUnbind callbacks plus optional应急 callbacks
 *         onDeviceReturnHome / onForceSyncAppearance (opt-in：caller 传才渲染，
 *         保证既有调用方/测试不破)，以及可选 onUpdateFirmware /
 *         onDiagnostics opt-ins for P4 A/B updates and diagnostics.
 * [Output] Menu mounted into PageShell actions: 发送测试消息 / 复制桌面设备 ID /
 *          [设备返回主屏]? / [重新同步形象]? /
 *          [opt-in] 固件升级 / 设备诊断 / 解绑设备 (danger).
 *          应急两项在物理按键失灵切不回主屏、客户端 UI 与设备形象脱节时使用。
 * [Pos] component node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import React, { useEffect, useId, useRef, useState } from "react";
import { FileDown, Activity, MoreHorizontal, Send, Copy, Unlink, ArrowUpLeft, RefreshCw, FileUp, Moon, ShieldCheck } from "lucide-react";

const enabledItems = '[role="menuitem"]:enabled, [role="menuitemcheckbox"]:enabled';

export default function DashboardActionsMenu({
  onSendTest,
  onCopyDesktopId,
  onUnbind,
  onDeviceReturnHome,
  onForceSyncAppearance,
  onReconcileAppearance,
  canReconcileAppearance = false,
  keepAwake,
  onToggleKeepAwake,
  onUpdateFirmware,
  onExportLogs,
  exportingLogs = false,
  onDiagnostics,
}) {
  const [open, setOpen] = useState(false);
  const wrapRef = useRef(null);
  const triggerRef = useRef(null);
  const focusLast = useRef(false);
  const menuId = useId();

  useEffect(() => {
    if (!open) return undefined;
    const items = wrapRef.current.querySelectorAll(enabledItems);
    items[focusLast.current ? items.length - 1 : 0]?.focus();
    focusLast.current = false;
    const handler = (event) => {
      if (wrapRef.current && !wrapRef.current.contains(event.target)) setOpen(false);
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, [open]);

  const dispatch = (cb) => () => {
    setOpen(false);
    triggerRef.current?.focus();
    cb?.();
  };

  return (
    <div className="dashboard-actions-menu" ref={wrapRef}
      onMouseDown={event => {
        // WebKit focuses the enclosing tabIndex=-1 <main> on a button press.
        // Keep focus inside until click, or onBlur removes the item before mouseup.
        const button = event.target.closest("button:enabled");
        if (event.button !== 0 || !button) return;
        event.preventDefault();
        button.focus({ preventScroll: true });
      }}
      onBlur={event => {
        if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
      }}
      onKeyDown={event => {
        if (!open) {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            focusLast.current = event.key === "ArrowUp";
            setOpen(true);
          }
          return;
        }
        if (event.key === "Escape") {
          event.preventDefault();
          setOpen(false);
          triggerRef.current?.focus();
          return;
        }
        if (event.key === "Tab") {
          setOpen(false);
          triggerRef.current?.focus();
          return;
        }
        const items = Array.from(wrapRef.current.querySelectorAll(enabledItems));
        const index = items.indexOf(document.activeElement);
        const next = { ArrowDown: index + 1, ArrowUp: index <= 0 ? items.length - 1 : index - 1, Home: 0, End: items.length - 1 }[event.key];
        if (items.length && next !== undefined) {
          event.preventDefault();
          items[next % items.length].focus();
        }
      }}>
      <button
        type="button"
        ref={triggerRef}
        className="btn-secondary btn-sm dashboard-actions-menu__trigger"
        onClick={() => setOpen((prev) => !prev)}
        aria-haspopup="menu"
        aria-controls={open ? menuId : undefined}
        aria-expanded={open}
        title="更多操作"
      >
        <MoreHorizontal size={16} /> 设备操作
      </button>
      {open && (
        <div id={menuId} className="dashboard-actions-menu__list" role="menu" aria-label="设备操作">
          {onSendTest && <button
            type="button"
            className="dashboard-actions-menu__item"
            role="menuitem"
            onClick={dispatch(onSendTest)}
          >
            <Send size={14} />
            发送测试消息
          </button>}
          {onCopyDesktopId && <button
            type="button"
            className="dashboard-actions-menu__item"
            role="menuitem"
            onClick={dispatch(onCopyDesktopId)}
          >
            <Copy size={14} />
            复制桌面设备 ID
          </button>}
          {typeof keepAwake === "boolean" && (
            <button
              type="button"
              className="dashboard-actions-menu__item dashboard-actions-menu__toggle"
              role="menuitemcheckbox"
              aria-checked={keepAwake}
              onClick={() => onToggleKeepAwake?.()}
              title="开启后合盖或空闲时保持唤醒；关闭后允许系统睡眠（默认）"
            >
              <span className="dashboard-actions-menu__toggle-label">
                <Moon size={14} />
                阻止合盖睡眠
              </span>
              <span className={`dashboard-actions-menu__switch${keepAwake ? " is-on" : ""}`} />
            </button>
          )}
          {onDeviceReturnHome && (
            <button
              type="button"
              className="dashboard-actions-menu__item"
              role="menuitem"
              onClick={dispatch(onDeviceReturnHome)}
              title="请求当前设备返回宠物主屏"
            >
              <ArrowUpLeft size={14} />
              设备返回主屏
            </button>
          )}
          {onReconcileAppearance && (
            <button type="button" className="dashboard-actions-menu__item" role="menuitem"
              disabled={!canReconcileAppearance} onClick={dispatch(onReconcileAppearance)}>
              <ShieldCheck size={14} />
              核对形象状态
            </button>
          )}
          {onForceSyncAppearance && (
            <button
              type="button"
              className="dashboard-actions-menu__item"
              role="menuitem"
              onClick={dispatch(onForceSyncAppearance)}
              title="核对设备上的目标形象，已有相同素材包时直接切换，缺少时同步素材"
            >
              <RefreshCw size={14} />
              重新同步形象
            </button>
          )}
          {onUpdateFirmware && (
            <button
              type="button"
              className="dashboard-actions-menu__item"
              role="menuitem"
              onClick={dispatch(onUpdateFirmware)}
            >
              <FileUp size={14} />
              从文件升级 ESP32-P4 固件
            </button>
          )}
          {onDiagnostics && (
            <button
              type="button"
              className="dashboard-actions-menu__item"
              role="menuitem"
              onClick={dispatch(onDiagnostics)}
            >
              <Activity size={14} />
              ESP32-P4 设备诊断
            </button>
          )}
          {onExportLogs && (
            <button type="button" className="dashboard-actions-menu__item" role="menuitem"
              disabled={exportingLogs} onClick={dispatch(onExportLogs)}
              title="保存脱敏后的客户端日志和运行信息，仅保存在本机">
              <FileDown size={14} />
              {exportingLogs ? "正在导出…" : "导出诊断日志"}
            </button>
          )}
          {onUnbind && <button
            type="button"
            className="dashboard-actions-menu__item dashboard-actions-menu__item--danger"
            role="menuitem"
            onClick={dispatch(onUnbind)}
          >
            <Unlink size={14} />
            解绑设备
          </button>}
        </div>
      )}
    </div>
  );
}
