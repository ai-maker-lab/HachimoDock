import React, { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { appearanceRequest, coverBytes, readPreviewFile, getAppearanceDownloads, subscribeAppearanceDownloads, installAppearance, mediaUrl, publishAppearance } from "./lib/community-appearance.js";
import { readSubmissionPreview } from "./lib/submission-preview.js";
import { shareVoice, importVoice } from "./lib/community-appearance-voice.js";
import { appearanceStateLabel } from "./lib/appearance-state-label.js";
import { Bookmark, Check, Film, ImagePlus, Plus, Play, X } from "lucide-react";
import { useDialogFocus } from "./component-center/use-dialog-focus.js";

const statusLabels = {pending:"待审核", published:"已上架", rejected:"已驳回", unlisted:"已下架", superseded:"历史版本"};
const message = error => error?.message || String(error);

export function PublishAppearance({ row, settings, onClose, onSubmitted }) {
  const [author,setAuthor] = useState(() => localStorage.getItem("appearance-community-author") || "");
  const [cover,setCover] = useState(null);
  const [busy,setBusy] = useState("");
  const [error,setError] = useState("");
  const ref = useDialogFocus(onClose, Boolean(busy));
  const [preparedCover,setPreparedCover] = useState(null);
  const usable = row.families.filter(f => f.ok && f.videoPath);
  const [action,setAction] = useState(usable[0]?.family);
  const clip = usable.find(f=>f.family===action);
  useEffect(() => {
    let live=true, url="";
    setPreparedCover(null);
    setError("");
    if (!usable.length) { setError("请先添加一个可播放的动作"); return; }
    coverBytes(row,usable[0],cover).then(bytes=>{
      if (!live) return;
      url=URL.createObjectURL(new Blob([bytes],{type:"image/jpeg"}));
      setPreparedCover({bytes,url});
    }).catch(e=>{if(live)setError(message(e));});
    return ()=>{live=false;if(url)URL.revokeObjectURL(url);};
  },[row,cover]);
  const voice = shareVoice(row.personaVoice.voice,settings);
  async function submit(event) {
    event.preventDefault();
    if (busy || !preparedCover) return;
    if (!author.trim()) { setError("请填写公开作者名"); return; }
    setBusy("正在准备素材"); setError("");
    try {
      const submission = await publishAppearance(row,author.trim(),preparedCover.bytes,settings,setBusy);
      localStorage.setItem("appearance-community-author",author.trim());
      onSubmitted(submission);
    } catch (e) { setError(message(e)); } finally { setBusy(""); }
  }
  const [showClip, setShowClip] = useState(false);
  const voiceName = voice.mode === "local" ? "跟随下载者本机声音" : voice.voice;
  return <div className="modal-backdrop">
    <form ref={ref} tabIndex={-1} className="modal-card appearance-publish" role="dialog"
      aria-modal="true" aria-label="发布形象" onSubmit={submit}>
      <header className="pet-publish-head">
        <div><h2>发布「{row.name}」</h2><p>审核通过后，形象将在社区广场公开。</p></div>
        <button type="button" className="icon-btn" aria-label="关闭发布窗口" disabled={!!busy} onClick={onClose}><X size={18}/></button>
      </header>
      <div className="pet-publish-scroll">
        <section className="pet-publish-media" aria-label="发布素材">
          <div className="pet-media-frame">
            {showClip && clip?.videoSrc
              ? <video key={clip.family} controls autoPlay muted playsInline src={clip.videoSrc}/>
              : preparedCover && <img src={preparedCover.url} alt="将发布的形象封面"/>}
          </div>
          {clip?.videoSrc && <div className="pet-preview-controls">
            <select aria-label="选择发布动作预览" value={action}
              onChange={event => { setAction(event.target.value); setShowClip(true); }}>
              {usable.map(f => <option key={f.family} value={f.family}>{appearanceStateLabel(f.family)}</option>)}
            </select>
            <button type="button" className="btn-secondary btn-sm" onClick={() => setShowClip(!showClip)}>
              {showClip ? "查看封面" : <><Play size={13}/>预览动作</>}
            </button>
          </div>}
          <p className="pet-media-caption"><Film size={14}/>{usable.length} 个动作<span>·</span>{voiceName}</p>
        </section>
        <div className="pet-publish-fields">
          <label className="pet-field">公开作者名<input required maxLength={40} value={author} disabled={!!busy}
            onChange={e => setAuthor(e.target.value)} placeholder="输入在社区展示的名字"/></label>
          <div className="pet-field"><span>封面</span>
            <label className="pet-file-button"><ImagePlus size={16}/>{cover ? "重新选择图片" : "选择封面图片"}
              <input aria-label="选择封面图片" type="file" accept="image/png,image/jpeg,image/webp" disabled={!!busy}
                onChange={event => {
                  const file = event.target.files[0];
                  if (file) { setCover(file); setShowClip(false); }
                  event.target.value = "";
                }}/>
            </label>
            <small>{cover ? cover.name : "默认截取第一个动作的视频首帧"}</small>
            {cover && <button type="button" className="btn-ghost btn-sm" disabled={!!busy} onClick={() => { setCover(null); setShowClip(false); }}>恢复默认封面</button>}
          </div>
          <details className="pet-persona"><summary>查看将公开的人设</summary><Persona value={row.personaVoice.persona}/></details>
        </div>
        {error && <p className="message-banner message-banner--error" role="alert">{error}</p>}
      </div>
      <footer className="pet-publish-footer">
        <button type="button" className="btn-secondary" disabled={!!busy} onClick={onClose}>取消</button>
        <button className="btn-primary" disabled={!!busy || !preparedCover}>{busy || "提交审核"}</button>
      </footer>
    </form>
  </div>;
}

function Persona({value}) {
  return <dl>{Object.entries({display_name:"称呼",intro:"角色介绍",style:"说话风格",address:"如何称呼用户",language:"语言",forbidden:"对话边界",greeting:"开场白"})
    .map(([key,label])=>value?.[key] && <React.Fragment key={key}><dt>{label}</dt><dd>{value[key]}</dd></React.Fragment>)}</dl>;
}

function CommunityMedia({ hash, playing, ownerPreview, name, family, localItems }) {
  const [privateMedia, setPrivateMedia] = useState(null);
  const [attempt, setAttempt] = useState(0);
  const [remoteFailure, setRemoteFailure] = useState(null);
  const placeholder = useRef(null);
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    if (!ownerPreview || !placeholder.current) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting) { setVisible(true); observer.disconnect(); }
    }, { rootMargin: "160px" });
    observer.observe(placeholder.current);
    return () => observer.disconnect();
  }, [ownerPreview]);
  useEffect(() => {
    if (!ownerPreview || !visible) return;
    let active = true, url;
    appearanceRequest("appearanceOwnerPreview", { id: hash })
      .then(encoded => active && Uint8Array.from(atob(encoded), byte => byte.charCodeAt(0)))
      .then(bytes => {
        if (!active) return;
        url = URL.createObjectURL(new Blob([bytes], { type: playing ? "video/mp4" : "image/jpeg" }));
        setPrivateMedia({ url });
      }).catch(error => { if (active) setRemoteFailure({ error: message(error) }); });
    return () => { active = false; if (url) URL.revokeObjectURL(url); };
  }, [hash, playing, ownerPreview, visible, attempt]);
  useEffect(() => {
    if (!ownerPreview || !visible || !remoteFailure) return;
    let active = true, url;
    readSubmissionPreview(hash, family, localItems, readPreviewFile, () => active).then(bytes => {
      if (!active) return;
      if (!bytes) { setPrivateMedia(remoteFailure); return; }
      url = URL.createObjectURL(new Blob([bytes], {type: playing ? "video/mp4" : "image/jpeg"}));
      setPrivateMedia({url});
    }).catch(() => { if (active) setPrivateMedia(remoteFailure); });
    return () => { active = false; if (url) URL.revokeObjectURL(url); };
  }, [ownerPreview, visible, remoteFailure, hash, family, localItems, playing]);
  if (ownerPreview && privateMedia?.error) return <button type="button" className="pet-media-status"
    title={privateMedia.error} onClick={() => { setRemoteFailure(null); setPrivateMedia(null); setAttempt(n => n + 1); }}>预览读取失败，重试</button>;
  const src = ownerPreview ? privateMedia?.url : mediaUrl(hash);
  if (!src) return <span ref={placeholder} className="pet-media-status" role="status">正在读取预览…</span>;
  return playing ? <video controls autoPlay muted playsInline src={src}/> : <img src={src} alt={name + "封面"} loading="lazy"/>;
}

function DownloadProgress({ task }) {
  const { name, stage, label, count, done, received, fraction } = task;
  const bytes = received < 1024 ? `${received} B` : received < 1024 * 1024
    ? `${(received / 1024).toFixed(1)} KiB` : `${(received / (1024 * 1024)).toFixed(1)} MiB`;
  return <div className="pet-download-progress">
    <strong role="status">{name} · {stage}{label && ` · ${label}`}</strong>
    {count > 0 && <span>已校验 {done} / {count} 份素材 · 已下载 {bytes}</span>}
    <progress aria-label={name + "的素材下载进度"} max={count || 1}
      value={stage === "正在下载" ? done + (fraction || 0) : undefined}/>
  </div>;
}

export default function AppearanceCommunity({tab, settings, refreshLocal, localItems = []}) {
  const downloads = useSyncExternalStore(subscribeAppearanceDownloads, getAppearanceDownloads);
  const [added, setAdded] = useState([]);
  const [page,setPage] = useState(0);
  const [revision,setRevision] = useState(0);
  const [list,setList] = useState(null);
  const [error,setError] = useState("");
  const [notice,setNotice] = useState("");
  const [busy,setBusy] = useState("");
  const [preview,setPreview] = useState(null);
  useEffect(()=>{
    let active = true;
    setList(null); setError(""); setPreview(null);
    const action = {browse:"appearanceBrowse",favorites:"appearanceFavorites",mine:"appearanceMine"}[tab];
    appearanceRequest(action,{offset:page*24}).then(result=>{if(active)setList(result);})
      .catch(e=>{if(active)setError(message(e));});
    return ()=>{active=false;};
  },[tab,page,revision]);
  async function addToGallery(item) {
    if (busy) return;
    setBusy(item.id); setNotice(""); setError("");
    try {
      const record = await installAppearance(item, settings);
      setAdded(current => [...current, record.id]);
      await refreshLocal();
      setNotice("已添加到「我的形象」");
    } catch (e) { setNotice(""); setError(message(e)); } finally { setBusy(""); }
  }
  async function favorite(item) {
    setBusy(item.id); setError("");
    try { await appearanceRequest("appearanceFavorite",{id:item.id,active:!item.favorite}); setRevision(r=>r+1); }
    catch(e){setError(message(e));} finally{setBusy("");}
  }
  return <section className="appearance-community" aria-label="形象社区">
    {downloads.map(task => <DownloadProgress key={task.id} task={task}/>)}
    {notice && <p role="status">{notice}</p>}
    {error && <p role="alert">{error} <button onClick={()=>setRevision(r=>r+1)}>刷新</button></p>}
    {!list && !error && <p>正在读取社区形象…</p>}
    {list && !list.items.length && <p>{{browse:"暂无已上架形象",favorites:"还没有收藏的形象",mine:"暂无形象发布记录"}[tab]}</p>}
    <div className="pet-community-grid">{list?.items.map(item => {
      const libraryId = item.id + "-v" + item.version;
      const inLibrary = added.includes(libraryId) || localItems.some(local => local.id === libraryId);
      const downloading = downloads.some(task => task.id === libraryId);
      const published = item.status === "published";
      const ownerPreview = !published && tab === "mine" && item.ownerPreview === true;
      const clips = (item.families || []).filter(f => mediaUrl(f.video));
      const playing = preview?.id === libraryId;
      const hash = playing ? preview.hash : item.cover;
      const intro = item.description?.trim() || item.persona?.intro?.trim();
      const description = [intro, item.reason?.trim()].filter(Boolean).join("\n");
      return <article className="pet-community-card" key={libraryId}>
        {(published || ownerPreview) && (mediaUrl(item.cover) || clips.length > 0) && <div className="pet-media-frame">
          {mediaUrl(hash) && <CommunityMedia key={hash} hash={hash} playing={playing} ownerPreview={ownerPreview} name={item.name}
            family={playing ? clips.find(clip => clip.video === hash)?.family : null} localItems={localItems}/>}
          {!playing && clips.length > 0 &&
            <button type="button" className="pet-media-preview" onClick={() => setPreview({id:libraryId, hash:clips[0].video})}>
              <Play size={12} fill="currentColor"/>预览动作
            </button>}
        </div>}
        <div className="pet-community-body">
          {playing && <div className="pet-preview-controls">
            <select aria-label="选择动作" value={preview.hash} onChange={e => setPreview({id:libraryId, hash:e.target.value})}>
              {clips.map(f => <option key={f.family} value={f.video}>{appearanceStateLabel(f.family)}</option>)}
            </select>
            <button type="button" className="btn-ghost btn-sm" onClick={() => setPreview(null)}>结束预览</button>
          </div>}
          <header>
            <h3 title={item.name}>{item.name}</h3>
            <p className="pet-byline">
              <span title={item.author}>{item.author}</span>
              <span>· 第 {item.version} 版{tab === "mine" && " · " + statusLabels[item.status]}</span>
            </p>
          </header>
          <p className="pet-description" title={description || undefined}>{description || "暂无简介"}</p>
          <details className="pet-persona"><summary>人设与声音</summary><Persona value={item.persona}/><p>{importVoice(item.voice,settings).follow_local ? "跟随本机声音" : item.voice.voice}</p></details>
          {published && <footer className="pet-community-actions">
            {tab !== "mine" && <button type="button" disabled={!!busy || inLibrary || downloading} className={inLibrary ? "btn-secondary btn-sm" : "btn-primary btn-sm"}
              onClick={() => addToGallery(item)}>
              {downloading ? "正在添加…" : inLibrary ? <><Check size={14}/>已添加</> : <><Plus size={14}/>添加到我的形象</>}
            </button>}
            <button type="button" disabled={!!busy} className="btn-secondary btn-sm pet-save" aria-pressed={!!item.favorite}
              title={item.favorite ? "取消收藏" : "收藏"} aria-label={item.favorite ? "取消收藏" : "收藏"} onClick={() => favorite(item)}>
              <Bookmark size={15} fill={item.favorite ? "currentColor" : "none"}/>
            </button>
          </footer>}
        </div>
      </article>;
    })}</div>
    {list && (page>0 || list.nextOffset!=null) && <nav aria-label="社区分页"><button disabled={!page||!!busy} onClick={()=>setPage(p=>p-1)}>上一页</button> 第 {page+1} 页 <button disabled={list.nextOffset==null||!!busy} onClick={()=>setPage(p=>p+1)}>下一页</button></nav>}
  </section>;
}
