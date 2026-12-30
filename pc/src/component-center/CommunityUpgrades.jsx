/** Community versions are compared on this computer. Only public pages are fetched. */
import React, { useEffect, useId, useMemo, useRef, useState } from "react";
import { ArrowRight, ChevronRight, RefreshCw } from "lucide-react";
import Button from "../shell/Button.jsx";
import { useDialogFocus } from "./use-dialog-focus.js";
import { communityUpgradeFor, fetchUpgradeCatalog, isSameUpgrade } from "./community-upgrades.js";

const FRESH_MS = 5 * 60_000;
let cachedCatalog = null;

// Reads can be retried. Writes stay under the native download/receipt lifecycle.
async function readWithDeadline(request, action, fields) {
  let timer;
  try {
    return await Promise.race([
      request(action, fields),
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error("社区检查超时")), 15_000);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

function useUpgradeCatalog(active, refreshKey, request) {
  const [catalog, setCatalog] = useState(() => cachedCatalog?.items);
  const [error, setError] = useState(false);
  const [retry, setRetry] = useState(0);
  const checked = useRef({ refreshKey, retry });
  useEffect(() => {
    if (!active) return;
    let current = true;
    let loading = false;
    const previous = checked.current;
    let forceNext = previous.refreshKey !== refreshKey || previous.retry !== retry;
    async function check(force = false) {
      if (!current || loading || document.hidden) return;
      const age = Date.now() - cachedCatalog?.at;
      if (!force && !forceNext && age >= 0 && age < FRESH_MS) {
        setCatalog(cachedCatalog.items);
        return;
      }
      checked.current = { refreshKey, retry };
      forceNext = false;
      loading = true;
      setError(false);
      try {
        const items = await fetchUpgradeCatalog(
          (action, fields) => readWithDeadline(request, action, fields), () => current,
        );
        if (current) {
          cachedCatalog = { items, at: Date.now() };
          setCatalog(items);
        }
      } catch {
        if (current) setError(true);
      } finally {
        loading = false;
      }
    }
    const refresh = () => check();
    const reconnect = () => check(true);
    check();
    const timer = setInterval(refresh, FRESH_MS);
    window.addEventListener("online", reconnect);
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      current = false;
      clearInterval(timer);
      window.removeEventListener("online", reconnect);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [active, refreshKey, request, retry]);
  return { catalog, error, reload: () => setRetry(n => n + 1) };
}

function UpgradeDialog({ selection, item, upgrade, provenance, request, targetKey, onCancel, onRefresh, onConfirm }) {
  const ref = useDialogFocus(onCancel);
  const title = useId();
  const { local, work } = selection;
  const [detail, setDetail] = useState(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    setFailed(false);
    readWithDeadline(request, "detail", { id: work.id }).then(
      data => {
        if (!current) return;
        if (data) setDetail(data);
        else setFailed(true);
      },
      () => { if (current) setFailed(true); },
    );
    return () => { current = false; };
  }, [work.id, request, attempt]);
  const changed = !item || item.version !== local.version || item.versionHash !== local.versionHash
    || !upgrade || !isSameUpgrade(work, upgrade)
    || (detail && (!isSameUpgrade(work, detail) || !communityUpgradeFor(item, detail, provenance)));
  const canSync = targetKey && selection.targetKey === targetKey;
  return (
    <div className="modal-backdrop component-workflow-confirm">
      <section className="modal-card component-upgrade-dialog" tabIndex={-1} role="dialog"
        ref={ref} aria-modal="true" aria-labelledby={title}>
        <div className="modal-header"><h3 className="modal-title" id={title}>升级「{local.name}」</h3></div>
        <div className="modal-body">
          <div className="component-upgrade-versions">
            <div><span>本机版本</span><strong>{local.version}</strong></div>
            <ArrowRight size={18} aria-hidden="true" />
            <div><span>社区新版</span><strong>{work.version}</strong></div>
          </div>
          {changed ? <p role="alert">本机或社区版本已变化，请刷新后重新确认。</p>
            : failed ? <p role="alert">暂时无法核对社区版本，请重试。</p>
            : !detail ? <p role="status">正在核对社区版本…</p>
            : <>
              <h4>更新说明</h4>
              <p className="component-upgrade-notes">{String(detail.releaseNotes || "").trim() || "作者未填写本次更新说明。"}</p>
              <p className="component-upgrade-hint">升级后保留旧版文件。{canSync
                ? "可同时同步到当前设备。" : selection.targetKey ? "设备连接已变化，可稍后手动同步。" : "连接设备后可手动同步。"}</p>
            </>}
        </div>
        <div className="modal-footer">
          <Button onClick={onCancel}>取消</Button>
          {changed ? <Button variant="primary" onClick={onRefresh}>刷新版本</Button>
            : failed ? <Button variant="primary" onClick={() => setAttempt(n => n + 1)}>重试</Button>
            : detail && <>
              <Button variant={canSync ? "secondary" : "primary"} onClick={() => onConfirm(null)}>仅升级本机</Button>
              {canSync && <Button variant="primary" onClick={() => onConfirm(targetKey)}>升级并同步到设备</Button>}
            </>}
        </div>
      </section>
    </div>
  );
}

export default function CommunityUpgrades({
  active, refreshKey, request, provenance, localItems, ready, libraryError, targetKey, onDownload,
  downloading, onShowUpgrades, children,
}) {
  const { catalog, error, reload } = useUpgradeCatalog(active, refreshKey, request);
  const [selection, setSelection] = useState(null);
  useEffect(() => { if (!active) setSelection(null); }, [active]);
  const upgrades = useMemo(() => {
    const result = new Map();
    if (ready && catalog && provenance.data) {
      for (const item of localItems) {
        const work = communityUpgradeFor(item, catalog.get(item.id), provenance.data);
        if (work) result.set(item.id, work);
      }
    }
    return result;
  }, [catalog, localItems, provenance.data, ready]);
  function openUpgrade(item) {
    const work = upgrades.get(item.id);
    if (work && !downloading) setSelection({ local: item, work, targetKey });
  }
  async function confirm(key) {
    if (downloading || !selection || (key && key !== targetKey)) return;
    const { id, contentHash } = selection.work;
    setSelection(null);
    try {
      // Stay in the library with its search and filters. The parent owns the
      // transfer, error message and installation even after the tab changes.
      await onDownload({ id, expectedContentHash: contentHash }, key, () => false, "upgrade");
    } catch {
      // The shared download path exposes the failure. Recheck a stale ticket.
      cachedCatalog = null;
      reload();
    }
  }
  const retry = () => { if (provenance.error) provenance.reload(); reload(); };
  const failed = Boolean(error || provenance.error);
  const hasResult = Boolean(ready && catalog && provenance.data);
  return (
    <section role="tabpanel" aria-label="我的组件">
      <div className="community-section-title">
        <p className="community-upgrade-summary" role="status">
          {hasResult && (upgrades.size ? (
            <button type="button" title="只看可升级组件" onClick={onShowUpgrades}>
              有 {upgrades.size} 个组件可升级 <ChevronRight size={14} aria-hidden="true" />
            </button>
          ) : "有 0 个组件可升级")}
          {!hasResult && !failed && (libraryError ? "组件库读取失败，无法核对版本" : "正在检查组件更新…")}
          {failed && <>{hasResult ? "上次检查结果，刷新失败" : "暂时无法检查组件更新"}
            <button type="button" onClick={retry}><RefreshCw size={12} aria-hidden="true" />重试</button></>}
        </p>
        <span>{localItems.length} 个可用组件</span>
      </div>
      {children({ upgrades, openUpgrade, downloading, hasResult, failed })}
      {active && selection && <UpgradeDialog selection={selection} request={request}
        item={localItems.find(item => item.id === selection.local.id)}
        upgrade={upgrades.get(selection.local.id)} provenance={provenance.data}
        targetKey={targetKey} onCancel={() => setSelection(null)}
        onRefresh={() => { setSelection(null); retry(); }} onConfirm={confirm} />}
    </section>
  );
}
