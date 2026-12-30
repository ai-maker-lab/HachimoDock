/** [Input] Formal local library, real device inventory and existing configuration actions.
 * [Output] Community discovery, local/favorite/creator tabs, moderated publication and verified download.
 * [Sync] Update component-center/.folder.md and server API tests for behavior changes. */
import React, { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useExitProtection } from "../lib/exit-protection.js";
import {
  ArrowUpRight,
  Check,
  CircleAlert,
  Info,
  ShieldCheck,
  Sparkles,
  Upload,
  X,
} from "lucide-react";
import Button from "../shell/Button.jsx";
import {refreshGate} from "./community-refresh.js";
import {
  COMMUNITY_TABS,
  COMMUNITY_CATEGORIES,
  publicationFormFields,
  NAME_KEY,
  CONTACT_URL,
  canUnlistPublication,
  isAuthorUnlistedPublication,
  isAdminUnlistedPublication,
  publicationStatus,
  publicationStatusTone,
  publicationDisplayVersion,
  publicationSubtitle,
  publicationReviewFeedback,
  unlistConfirmDescription,
  publicationCandidates,
  publicationReceiptError,
  readableBytes,
} from "./community-model.js";
import "./community.css";
import WorkflowConfirm from './WorkflowConfirm.jsx';
import CommunityWeb from "./CommunityWeb.jsx";
import CommunityUpgrades from "./CommunityUpgrades.jsx";

const request = (action, fields = {}) =>
  invoke("community_request", { input: { action, ...fields } });
const errorText = (error) =>
  typeof error === "string" ? error : error?.message || "操作未完成，请重试";
const noticeIcons = { error: CircleAlert, info: Info, success: Check };
function displayName() {
  try {
    return localStorage.getItem(NAME_KEY) || "";
  } catch {
    return "";
  }
}
function useResource(load, dependencies, identityDependencies = dependencies) {
  const [state, setState] = useState({ loading: true, data: null, error: "" });
  const [revision, setRevision] = useState(0);
  const identity=JSON.stringify(identityDependencies);
  const previousIdentity=useRef(identity);
  useEffect(() => {
    let current = true;
    const sameRequest=previousIdentity.current===identity;
    previousIdentity.current=identity;
    setState(old=>({data:sameRequest?old.data:null,loading:true,error:""}));
    Promise.resolve()
      .then(load)
      .then(
        (data) => current && setState({ loading: false, data, error: "" }),
        (error) =>
          current &&
          setState(old=>({...old,loading:false,error:errorText(error)})),
      );
    return () => {
      current = false;
    };
    // Each caller lists the complete identity of its request. Late responses are ignored.
  }, [...dependencies, revision]);
  return { ...state, reload: () => setRevision((r) => r + 1) };
}
function Notice({ resource, children }) {
  if (resource.loading && resource.data == null)
    return (
      <div className="community-empty" role="status">
        正在加载社区…
      </div>
    );
  if (resource.error && resource.data == null)
    return (
      <div className="community-empty" role="alert">
        <strong>暂时无法连接社区</strong>
        <p>{resource.error}</p>
        <Button size="small" onClick={resource.reload}>
          重试
        </Button>
        <small>你仍然可以在“我的组件”使用本地内容。</small>
      </div>
    );
  return <>{resource.loading&&<p role="status">正在后台更新，以下暂为上次结果…</p>}{resource.error&&<p role="alert" className="community-error">更新失败，保留上次结果。{resource.error} <Button size="small" onClick={resource.reload}>重试</Button></p>}{children}</>;
}
function Dialog({ title, onClose, busy = false, children, wide = false }) {
  const ref = useRef(null),
    closeRef = useRef(onClose),
    busyRef = useRef(busy);
  closeRef.current = onClose;
  busyRef.current = busy;
  useEffect(() => {
    const previous = document.activeElement;
    ref.current?.focus();
    const key = (event) => {
      if (!ref.current?.getClientRects().length) return;
      if (event.key === "Escape" && !busyRef.current && !event.target.closest?.('[data-community-nickname-editor]')) {
        event.stopImmediatePropagation();
        closeRef.current();
      }
      if (event.key !== "Tab") return;
      const items = [
        ...(ref.current?.querySelectorAll(
          "button:not(:disabled),input:not(:disabled),select:not(:disabled),textarea:not(:disabled),a[href]",
        ) || []),
      ].filter((el) => el.getClientRects().length);
      const first = items[0],
        last = items.at(-1);
      if (!items.length) {
        event.preventDefault();
        return;
      }
      if (
        event.shiftKey &&
        (document.activeElement === first ||
          document.activeElement === ref.current)
      ) {
        event.preventDefault();
        last.focus();
      }
      if (
        !event.shiftKey &&
        (document.activeElement === last ||
          document.activeElement === ref.current)
      ) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", key, true);
    return () => {
      document.removeEventListener("keydown", key, true);
      if (previous?.isConnected) previous.focus();
    };
  }, []);
  return (
    <div
      className="modal-backdrop community-backdrop"
      onClick={() => !busy && onClose()}
    >
      <section
        ref={ref}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={`community-dialog ${wide ? "is-wide" : ""}`}
        onClick={(e) => e.stopPropagation()}
      >
        <header>
          <h2>{title}</h2>
          <Button
            variant="icon"
            aria-label="关闭"
            disabled={busy}
            onClick={onClose}
          >
            <X size={18} />
          </Button>
        </header>
        {children}
      </section>
    </div>
  );
}

function Publish({ localItems, owned, provenance, onClose, onPublished, selectedPath }) {
  const dirty=useRef(false);
  const submitting=useRef(false);
  const [discard,setDiscard]=useState(null);
  const close=()=>{if(dirty.current)setDiscard({close:true});else onClose();};
  const [path, setPath] = useState(selectedPath || ""),
    [prepared, setPrepared] = useState(null);
  const [form, setForm] = useState({
    author: displayName(),
    description: "",
    summary: "",
    category: "tool",
    license: "",
    releaseNotes: "",
    sourceUrl: "",
  });
  const [selectedCovers, setSelectedCovers] = useState(null);
  const [readingCovers, setReadingCovers] = useState(false);
  const [busy, setBusy] = useState(false),
    [checking, setChecking] = useState(false),
    [prepareError, setPrepareError] = useState(""),
    [prepareAttempt, setPrepareAttempt] = useState(0),
    [error, setError] = useState("");
  const pending = useRef(null),
    coverSeq = useRef(0),
    prepareSeq = useRef(0);
  const previousSource = useRef(null);
  const freshSource = localItems.find(item => item.libraryPath === path);
  const previous = previousSource.current;
  // Keep the edited revision in view when another Agent publishes a newer one.
  const stale = dirty.current && previous?.libraryPath === path &&
    (!freshSource || freshSource.versionHash !== previous.versionHash);
  const selected = stale ? previous : freshSource;
  useEffect(() => { if (selected) previousSource.current = selected; }, [selected]);
  const replacement = stale && localItems.find(item => item.id === selected.id);
  const preserveForm = useRef(false);
  const sourceKey = selected && JSON.stringify([path, selected.id, selected.version, selected.versionHash]);
  const currentPackage = sourceKey && prepared?.sourceKey === sourceKey ? prepared : null;
  const covers = currentPackage ? [currentPackage.coverDataUrl, ...(selectedCovers || [])].filter(Boolean) : [];
  let publishBlocker = prepareError;
  if (!selected) publishBlocker = "请先选择要发布的本地组件。";
  else if (checking) publishBlocker = "正在等待社区预检…";
  else if (!publishBlocker && !currentPackage) publishBlocker = "请先完成社区预检。";
  else if (!publishBlocker && readingCovers) publishBlocker = "正在读取截图…";
  if (stale) publishBlocker = "本机作品已更新或移除，已保留填写内容。请核对新版后重新检查。";
  useExitProtection(busy ? "社区发布尚未完成，请勿重复提交" : dirty.current ? "组件发布内容尚未提交" : "");
  useEffect(() => {
    const seq = ++prepareSeq.current;
    setPrepared(null);
    setPrepareError("");
    setError("");
    const keepDraft = preserveForm.current;
    if (!keepDraft) {
      setSelectedCovers(null);
      setReadingCovers(false);
      pending.current=null;dirty.current=false;
    }
    if (!selected) {
      setChecking(false);
      return;
    }
    setChecking(true);
    request("prepare", { path })
      .then(
        (value) => {
          if (seq !== prepareSeq.current) return;
          const problem = publicationReceiptError(value, selected.id, selected.version);
          if (problem) {
            setPrepareError(problem);
            return;
          }
          setPrepared({ ...value, sourceKey });
          if (keepDraft) {
            preserveForm.current = false;
            return;
          }
          const old = owned[value.id];
          setForm((f) => ({
            ...f,
            author: old?.author || displayName(),
            sourceUrl: old?.sourceUrl || '',
            ...publicationFormFields(value, old),
            license: old?.license || "",
          }));
        },
        (error) => seq === prepareSeq.current && setPrepareError(errorText(error)),
      )
      .finally(() => seq === prepareSeq.current && setChecking(false));
    return () => {
      prepareSeq.current++;
    };
  }, [sourceKey, prepareAttempt]);
  async function readCovers(files) {
    const seq=prepareSeq.current;
    const selection=++coverSeq.current;
    const current=()=>seq===prepareSeq.current && selection===coverSeq.current;
    setError("");
    setReadingCovers(false);
    if (!files.length) {
      setSelectedCovers(null);
      return;
    }
    if (
      files.length > 2 ||
      files.some(
        (file) =>
          file.size > 2 * 1024 * 1024 ||
          !["image/png", "image/jpeg", "image/webp"].includes(file.type),
      )
    ) {
      setError("最多可附两张 PNG、JPEG 或 WebP 截图，每张不超过 2 MB。");
      return;
    }
    setReadingCovers(true);
    try {
      const next=await Promise.all(
          files.map(
            (file) =>
              new Promise((resolve, reject) => {
                const reader = new FileReader();
                reader.onload = () => resolve(String(reader.result));
                reader.onerror = reject;
                reader.readAsDataURL(file);
              }),
          ),
        );
      if(current())setSelectedCovers(next);
    } catch {
      if(current())setError("截图读取失败，已保留原图。");
    } finally {
      if(current())setReadingCovers(false);
    }
  }
  async function submit(event) {
    event.preventDefault();
    if (busy || submitting.current || publishBlocker) return;
    submitting.current=true;
    setBusy(true);
    setError("");
    try {
      // Identical retries retain the same request ID, including after a restart.
      // Persist only a digest and ID, never package contents or credentials.
      const bytes = new TextEncoder().encode(
        JSON.stringify([currentPackage.contentHash, form, covers]),
      );
      const fingerprint = [
        ...new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
      ]
        .map((x) => x.toString(16).padStart(2, "0"))
        .join("");
      const key = `pet-manager:community-publication:${currentPackage.id}`;
      let old;
      try {
        old = JSON.parse(localStorage.getItem(key) || "null");
      } catch {
        /* corrupt hint is not a credential */
      }
      if (pending.current?.fingerprint !== fingerprint)
        pending.current =
          old?.fingerprint === fingerprint
            ? old
            : { fingerprint, requestId: crypto.randomUUID() };
      try { localStorage.setItem(key, JSON.stringify(pending.current)); }
      catch { throw Error("本机无法保存提交凭据，尚未发布。请检查可用空间后重试，填写内容已保留。"); }
      const result = await request("publish", {
        path,
        metadata: { ...form, summary: form.summary?.trim() || Array.from(form.description.trim()).slice(0, 160).join("") },
        covers: (selectedCovers || []).map((url) => url.split(",")[1]),
        expectedContentHash: currentPackage.contentHash,
        requestId: pending.current.requestId,
      });
      // The server receipt is final even if local preferences are now full.
      try {
        localStorage.setItem(NAME_KEY, form.author.trim());
        localStorage.removeItem(key);
      } catch { /* Preserve the idempotency key for a late receipt. */ }
      onPublished(result);
    } catch (error) {
      setError(errorText(error));
    } finally {
      submitting.current=false;
      setBusy(false);
    }
  }
  const field = (key, title, limit, multiline = false, required = true) => (
    <label>
      {title}
      {multiline ? (
        <textarea
          rows={3}
          maxLength={limit}
          value={form[key]}
          required={required}
          onChange={(e) => setForm({ ...form, [key]: e.target.value })}
        />
      ) : (
        <input
          maxLength={limit}
          value={form[key]}
          required={required}
          onChange={(e) => setForm({ ...form, [key]: e.target.value })}
        />
      )}
    </label>
  );
  return (
    <Dialog title="发布我的玩法" onClose={close} busy={busy||Boolean(discard)} wide>
      <form className="community-publish" onSubmit={submit} onChange={()=>{dirty.current=true;}}>
        <fieldset disabled={busy}>
        <div className="community-publish-intro">
          <Upload size={22} />
          <div>
            <h3>提交社区审核</h3>
            <p>
              选择本地作品后，社区服务器会检查组件包和发布资格。新作品和更新均需审核，审核通过后才会公开。
            </p>
          </div>
        </div>
        <label>
          选择组件
          <select
            aria-label="选择组件"
            value={path}
            onChange={(e) => {if(dirty.current)setDiscard({path:e.target.value});else setPath(e.target.value);}}
            disabled={busy}
            required
          >
            <option value="">{localItems.length ? "选择要发布的本地组件" : "暂无可发布的本地组件"}</option>
            {stale && !freshSource && <option value={path}>{selected.name} · 原版本已更换</option>}
            {localItems.map((item) => (
                <option key={item.libraryPath} value={item.libraryPath}>
                  {item.name} · {item.version || "待检查版本"}
                </option>
              ))}
          </select>
        </label>
        {replacement && <Button type="button" variant="secondary" disabled={readingCovers || busy}
          onClick={()=>{
            preserveForm.current=true;
            previousSource.current=replacement;
            setPath(replacement.libraryPath);
            setPrepareAttempt(n=>n+1);
          }}>保留填写内容并重新检查 {replacement.version}</Button>}
        {!provenance.data && (provenance.error
          ? <div role="alert">{provenance.error} <Button type="button" onClick={provenance.reload}>重新读取作品来源</Button></div>
          : <p role="status">正在读取本地作品来源…</p>)}
        {prepareError && <div className="community-error" role="alert">
          <p>{prepareError}</p>
          <Button type="button" variant="secondary" onClick={() => setPrepareAttempt((n) => n + 1)}>重新检查</Button>
        </div>}
        {currentPackage && (
          <div className="community-package-check">
            <ShieldCheck size={20} />
            <div>
              <strong>
                {currentPackage.name} · {currentPackage.version}
              </strong>
              <p>
                {currentPackage.id} · {readableBytes(currentPackage.packageBytes)} ·{" "}
                {currentPackage.files.length} 个文件
              </p>
              <small role="status">{currentPackage.warning || "社区预检通过，可以提交审核。"}</small>
              {currentPackage.warnings?.map(warning => <p key={warning}>{warning}</p>)}
              <details>
                <summary>查看将公开的文件</summary>
                <ul>
                  {currentPackage.files.map((name) => (
                    <li key={name}>{name}</li>
                  ))}
                </ul>
              </details>
            </div>
          </div>
        )}
        {currentPackage && <>
        <div className="community-form-grid">
          {field("author", "公开作者名", 40)}
          <label>
            分类
            <select
              value={form.category}
              onChange={(e) => setForm({ ...form, category: e.target.value })}
            >
              {COMMUNITY_CATEGORIES.filter(([key]) => key).map(
                ([key, title]) => (
                  <option key={key} value={key}>
                    {title}
                  </option>
                ),
              )}
            </select>
          </label>
        </div>
        {field("summary", "一句话介绍", 160, false, false)}
        {field("description", "组件介绍与玩法", 3162, true)}
        {field("releaseNotes", "本次更新说明（选填）", 2000, true, false)}
        {field("sourceUrl", "来源链接（选填，派生作品请注明公开来源）", 500, false, false)}
        <label>
          补充截图（选填，最多两张）
          <input
            key={path}
            type="file"
            accept="image/png,image/jpeg,image/webp"
            multiple
            disabled={busy}
            onChange={(e) => readCovers([...e.target.files])}
          />
        </label>
        {currentPackage?.coverDataUrl && (
          <small>首图来自包内封面。要更换首图，请更新组件包。</small>
        )}
        <div className="community-publish-shots">
          {covers.map((src, index) => (
            <img key={index} src={src} alt={`发布截图 ${index + 1}`} />
          ))}
        </div>
        </>}
        {error && (
          <p className="community-error" role="alert">
            {error}
          </p>
        )}
        {publishBlocker && !prepareError && provenance.data && <p role="status">{!path && !localItems.length ? "还没有可发布的本地作品。请先在组件中心创建或导入自己的组件。" : publishBlocker}</p>}
        <footer>
          <small>
            上架后可在「我的创作」随时自行下架；更新或下架不会影响其他用户已下载的本地副本。
          </small>
          <Button
            type="submit"
            variant="primary"
            disabled={Boolean(publishBlocker)}
            loading={busy}
            loadingLabel="校验并提交…"
          >
            提交审核 <ArrowUpRight size={16} />
          </Button>
        </footer>
        </fieldset>
      </form>
      {discard&&<WorkflowConfirm title="放弃未提交修改？" description="这会清除本次填写的内容和截图。已发布的作品不受影响。" confirmLabel={discard.close?'放弃并关闭':'放弃并切换'} onCancel={()=>setDiscard(null)} onConfirm={()=>{const action=discard;setDiscard(null);dirty.current=false;preserveForm.current=false;if(action.close)onClose();else setPath(action.path);}}/>}
    </Dialog>
  );
}

import { navigateTabs } from "../lib/tab-navigation.js";
import { isWithdrawnComponent } from "./library-order.js";
export default function CommunityCenter({
  active = true,
  tab: controlledTab,
  capabilityTarget,
  onTabChange,
  libraryReady,
  libraryError,
  onShowUpgrades,
  localItems,
  inventory,
  onOpenLocal,
  onCreate,
  onImported,
  deviceInstallTargetKey,
  refreshKey,
  children,
}) {
  const [localTab,setLocalTab]=useState('local');
  const tab=controlledTab??localTab,selectTab=onTabChange||setLocalTab;
  const [revision, setRevision] = useState(0),
    [publish, setPublish] = useState(null),
    [notice, setNotice] = useState(null),
    [unlistTarget, setUnlistTarget] = useState(null),
    [unlistingId, setUnlistingId] = useState(""),
    [unlistError, setUnlistError] = useState("");
  const [leaveTab,setLeaveTab] = useState(null);
  const [downloading,setDownloading] = useState(false);
  const draft = useRef(null);
  const current = useRef(null),download = useRef(false);
  current.current={tab,onImported,active,publish};
  const onDraftChange = useCallback((owner, view, dirty) => {
    if (dirty && current.current.tab === view) draft.current = { owner, view };
    if (!dirty && draft.current?.owner === owner) draft.current = null;
  }, []);
  useExitProtection(downloading ? "正在下载社区组件" : "");
  function openTab(next) {
    draft.current = null;
    setLeaveTab(null);
    selectTab(next);
  }
  function setTab(next) {
    if (next === tab) return;
    if (draft.current?.view === tab) {setLeaveTab(next);return;}
    openTab(next);
  }
  // A confirmed transfer belongs to the workspace. Replacing the frame must
  // neither lose its receipt nor auto-navigate over another editing session.
  async function onDownload(fields, targetKey, isCurrentFrame, intent = "download") {
    if (download.current) throw Error("上一次下载尚未完成");
    download.current=true;
    setNotice(null);
    setDownloading(true);
    try {
      const result=await request("download",fields);
      const latest=current.current;
      await latest.onImported(result.entry,targetKey,{
        intent,
        preserveView:!isCurrentFrame() || latest.tab!==tab || draft.current?.view===latest.tab ||
          !latest.active || Boolean(latest.publish),
      });
      changed();
    } catch (error) {
      setNotice({ tone: "error", message: "下载未完成，" + errorText(error) });
      throw error;
    } finally {
      download.current=false;
      setDownloading(false);
    }
  }
  const unlistingRef = useRef(false);
  useExitProtection(unlistingId ? "正在下架社区作品，请勿离开" : "");
  const provenance = useResource(() => request("local"), [revision], []);
  const [createdOffset, setCreatedOffset] = useState(0);
  const created = useResource(
    () => (tab === "created" ? request("mine", { offset: createdOffset }) : null),
    [tab, revision, createdOffset],
    [tab, createdOffset],
  );
  const changed = useCallback(() => setRevision((v) => v + 1), []);
  async function confirmUnlist() {
    const target = unlistTarget;
    if (!target || unlistingRef.current || !canUnlistPublication(target)) return;
    unlistingRef.current = true;
    setUnlistingId(target.id);
    setUnlistError("");
    try {
      const result = await request("unlist", { id: target.id });
      setUnlistTarget(null);
      setNotice({
        tone: "success",
        message: result?.cancelledPending
          ? `「${target.name}」已从社区下架，待审核更新已一并取消。如需重新上架，可提交更高版本重新审核。`
          : `「${target.name}」已从社区下架。如需重新上架，可提交更高版本重新审核。`,
      });
      changed();
    } catch (error) {
      const text = errorText(error);
      setUnlistError(text);
      if (text.includes("已下架")) changed();
    } finally {
      unlistingRef.current = false;
      setUnlistingId("");
    }
  }
  const refreshClock = useRef(null);
  if(!refreshClock.current)refreshClock.current=refreshGate();
  useEffect(()=>{
    if(!active || !["discover","favorites","created"].includes(tab))return;
    const refresh=()=>{if(document.visibilityState!=="hidden"&&refreshClock.current())changed();};
    refresh();
    const timer=setInterval(refresh,60_000);
    window.addEventListener("focus",refresh);
    document.addEventListener("visibilitychange",refresh);
    return()=>{clearInterval(timer);window.removeEventListener("focus",refresh);document.removeEventListener("visibilitychange",refresh);};
  },[active,tab,changed]);
  useEffect(() => {
    if (refreshKey) changed();
  }, [refreshKey, changed]);
  const owned = Object.assign(Object.create(null), provenance.data?.owned);
  for (const work of created.data?.items || []) owned[work.id] = work;
  const publicationItems = publicationCandidates(localItems, provenance.data, owned);
  const unpublished = publicationItems.filter(item => !Object.hasOwn(owned, item.id));
  const NoticeIcon = notice && noticeIcons[notice.tone];
  return (
    <div className="community-center">
      <div className="community-toolbar">
        <div className="community-tabs" role="tablist" aria-label="组件中心栏目">
          {COMMUNITY_TABS.map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={tab === id}
              tabIndex={tab === id ? 0 : -1}
              onKeyDown={event => navigateTabs(event, COMMUNITY_TABS.map(([key]) => key), id, setTab)}
              onClick={() => setTab(id)}
            >
              {label}
            </button>
          ))}
        </div>
        <Button variant="secondary" size="small" onClick={() => setPublish({})}>
          <Upload size={14} />
          发布作品
        </Button>
      </div>
      {downloading && <p role="status">正在下载并校验组件，可切换栏目…</p>}
      {leaveTab && <WorkflowConfirm title="放弃未保存的社区内容？"
        description="未发送的评论和未保存的昵称将会丢失。已提交的操作会继续处理。" confirmLabel="放弃并切换"
        onCancel={()=>setLeaveTab(null)} onConfirm={()=>openTab(leaveTab)}/>}
      {notice && (
        <div className={`community-notice community-notice--${notice.tone}`}
          role={notice.tone === "error" ? "alert" : "status"}>
          <NoticeIcon size={17} aria-hidden="true" />
          {notice.message}
          <Button
            variant="icon"
            size="small"
            onClick={() => setNotice(null)}
            aria-label="关闭提示"
          >
            <X size={14} />
          </Button>
        </div>
      )}
      {["discover","favorites"].includes(tab) && <div className="region-card"><CommunityWeb capabilityTarget={capabilityTarget} key={tab} view={tab} localItems={localItems} inventory={inventory} deviceInstallTargetKey={deviceInstallTargetKey} onDownload={onDownload} onDraftChange={onDraftChange} refreshKey={refreshKey} onOpenLocal={onOpenLocal}/></div>}
      {tab === "local" && (
        <CommunityUpgrades active={active} ready={libraryReady} libraryError={libraryError} request={request} refreshKey={refreshKey}
          provenance={provenance} localItems={localItems} targetKey={deviceInstallTargetKey}
          downloading={downloading} onDownload={onDownload} onShowUpgrades={onShowUpgrades}>
          {children}
        </CommunityUpgrades>
      )}
      {tab === "created" && (
        <section role="tabpanel" aria-label="我的创作">
          <div className="community-section-title">
            <p>在本地打磨，在社区分享。更新需使用更高版本号。</p>
            <Button variant="primary" onClick={onCreate}>
              <Sparkles size={15} />
              创建新玩法
            </Button>
          </div>
          <Notice resource={created}>
            <div className="community-creations region-card">
              {created.data?.items?.filter(work => !isWithdrawnComponent(work)).map((work) => {
                const local = publicationItems.find(
                  (item) => item.id === work.id && item.libraryPath,
                );
                const canUnlist = canUnlistPublication(work);
                const authorUnlisted = isAuthorUnlistedPublication(work);
                const adminUnlisted = isAdminUnlistedPublication(work);
                const feedback = publicationReviewFeedback(work);
                return (
                  <article key={work.id}>
                    <div>
                      <h3>
                        {work.name}
                        <span
                          className={`community-status community-status--${publicationStatusTone(work)}`}
                        >
                          {publicationStatus(work)}
                        </span>
                      </h3>
                      <p>
                        {publicationDisplayVersion(work)} · {publicationSubtitle(work)}
                      </p>
                      {feedback && (
                        <p className="community-fine">
                          审核反馈：{feedback}
                        </p>
                      )}
                    </div>
                    <div className="community-creation-actions">
                      {canUnlist && (
                        <Button
                          variant="danger"
                          disabled={Boolean(unlistingId)}
                          loading={unlistingId === work.id}
                          loadingLabel="下架中…"
                          onClick={() => {
                            setUnlistError("");
                            setUnlistTarget(work);
                          }}
                        >
                          下架
                        </Button>
                      )}
                      <Button
                        disabled={!local || work.status === "pending" || adminUnlisted || Boolean(unlistingId)}
                        onClick={() => setPublish({ path: local?.libraryPath })}
                      >
                        {work.status === "pending"
                          ? "等待审核"
                          : adminUnlisted
                            ? "已下架"
                            : authorUnlisted
                              ? "提交新版本"
                              : "提交更新"}
                      </Button>
                    </div>
                  </article>
                );
              })}
              {createdOffset === 0 && unpublished.map((item) => (
                <article key={item.libraryPath}>
                  <div>
                    <h3>
                      {item.name}
                      <span className="community-status">本地创作</span>
                    </h3>
                    <p>{item.version || "版本待检查"} · 尚未提交社区</p>
                  </div>
                  <Button
                    onClick={() => setPublish({ path: item.libraryPath })}
                  >
                    检查并发布
                  </Button>
                </article>
              ))}
            </div>
            {(createdOffset > 0 || created.data?.nextOffset != null) && <nav aria-label="作品翻页">
              <Button size="small" disabled={created.loading || createdOffset === 0}
                onClick={() => setCreatedOffset(Math.max(0, createdOffset - 30))}>上一页</Button>
              <Button size="small" disabled={created.loading || created.data?.nextOffset == null}
                onClick={() => setCreatedOffset(created.data.nextOffset)}>下一页</Button>
            </nav>}
            {createdOffset === 0 && !created.data?.items?.length && !unpublished.length && (
              <div className="community-empty">
                <Sparkles size={28} />
                <strong>从一个小想法开始</strong>
                <p>点击创建，让 Agent 使用 PetUI 生成组件；先验证，再分享。</p>
              </div>
            )}
          </Notice>
          <p className="community-fine">
            作品所有权由本机安全凭据识别，改显示名不会转移所有权。不提供权限导入导出；自行下架的作品可提交更高版本重新审核上架，换机或凭据丢失请联系开发者。
          </p>
          <Button
            variant="ghost"
            onClick={() =>
              invoke("open_external_url", { url: CONTACT_URL }).catch((e) =>
                setNotice({ tone: "error", message: errorText(e) }),
              )
            }
          >
            联系开发者 <ArrowUpRight size={14} />
          </Button>
          <Button variant="ghost" onClick={changed}>
            刷新审核状态
          </Button>
        </section>
      )}
      {unlistTarget && (
        <WorkflowConfirm
          title={`下架「${unlistTarget.name}」？`}
          description={unlistConfirmDescription(unlistTarget)}
          confirmLabel="确认下架"
          cancelLabel="取消"
          busy={Boolean(unlistingId)}
          busyLabel="正在下架…"
          error={unlistError}
          onCancel={() => {
            if (!unlistingRef.current) {
              setUnlistTarget(null);
              setUnlistError("");
            }
          }}
          onConfirm={confirmUnlist}
        />
      )}
      {publish && (
        <Publish
          localItems={publicationItems}
          provenance={provenance}
          owned={owned}
          selectedPath={publish.path}
          onClose={() => setPublish(null)}
          onPublished={(work) => {
            setPublish(null);
            setCreatedOffset(0);
            setTab("created");
            setNotice({ tone: "success", message: `「${work.name}」已提交审核，通过后会公开上架。` });
            changed();
          }}
        />
      )}
    </div>
  );
}
