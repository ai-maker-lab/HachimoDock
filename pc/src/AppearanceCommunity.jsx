import React, { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { appearanceRequest, coverBytes, readPreviewFile, getAppearanceDownloads, subscribeAppearanceDownloads, installAppearance, mediaUrl, publishAppearance } from "./lib/community-appearance.js";
import { appearanceBrowsePageNumbers, loadAppearanceList } from "./lib/appearance-list.js";
import { communityPreviewManager } from "./lib/community-preview-cache.js";
import { readSubmissionPreview } from "./lib/submission-preview.js";
import { shareVoice, importVoice } from "./lib/community-appearance-voice.js";
import { appearanceStateLabel } from "./lib/appearance-state-label.js";
import { Bookmark, Check, Film, ImagePlus, Loader, Plus, Play, X } from "lucide-react";
import { useDialogFocus } from "./component-center/use-dialog-focus.js";
import { setExitReason, useExitProtection } from "./lib/exit-protection.js";

const statusLabels = {pending:"待审核", published:"已上架", rejected:"已驳回", unlisted:"已下架", superseded:"历史版本"};
const message = error => error?.message || String(error);

function playMutedVideo(video) {
  if (!video) return;
  video.defaultMuted = true;
  video.muted = true;
  const promise = video.play();
  if (promise && typeof promise.catch === "function") promise.catch(() => {});
}

function releaseVideoElement(video) {
  if (!video) return;
  video.pause();
  video.removeAttribute("src");
  try {
    video.load();
  } catch {}
}

function useCommunityPreviewEntry(enabled, hash) {
  return useSyncExternalStore(
    communityPreviewManager.subscribe,
    () => (enabled && hash ? communityPreviewManager.getResolved(hash) : null),
  );
}

function PublishClipVideo({ src }) {
  const videoRef = useRef(null);
  const start = useCallback(() => playMutedVideo(videoRef.current), []);
  useEffect(() => { start(); }, [start, src]);
  return (
    <video
      ref={videoRef}
      autoPlay
      loop
      muted
      playsInline
      disablePictureInPicture
      preload="auto"
      src={src}
      onLoadedMetadata={start}
      onLoadedData={start}
      onCanPlay={start}
    />
  );
}

export function PublishAppearance({ row, settings, onClose, onSubmitted }) {
  const [author,setAuthor] = useState(() => {
    try { return localStorage.getItem("appearance-community-author") || ""; } catch { return ""; }
  });
  const initialAuthor = useRef(author).current;
  const [cover,setCover] = useState(null);
  const [busy,setBusy] = useState("");
  useExitProtection(!busy && (cover || author.trim() !== initialAuthor.trim()) ? "形象发布信息尚未提交" : "");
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
    // Keep the transfer protected even if navigating away unmounts the form.
    const task = Symbol();
    setExitReason(task, "形象正在发布");
    setBusy("正在准备素材"); setError("");
    try {
      const submission = await publishAppearance(row,author.trim(),preparedCover.bytes,settings,setBusy);
      try { localStorage.setItem("appearance-community-author",author.trim()); }
      catch { /* Remembering the author is optional. The submission already succeeded. */ }
      onSubmitted(submission);
    } catch (e) { setError(message(e)); } finally { setExitReason(task, ""); setBusy(""); }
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
              ? <PublishClipVideo key={clip.family} src={clip.videoSrc}/>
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

function useOwnerPreviewBlob(enabled, hash, mimeType, family, localItems, attempt) {
  const [media, setMedia] = useState(null);
  const [remoteFailure, setRemoteFailure] = useState(null);

  useEffect(() => {
    setMedia(null);
    setRemoteFailure(null);
  }, [hash, attempt]);

  useEffect(() => {
    if (!enabled || !hash) return undefined;
    let active = true;
    let url = "";
    appearanceRequest("appearanceOwnerPreview", { id: hash })
      .then(encoded => {
        if (!active) return null;
        if (!encoded || typeof encoded !== "string") throw new Error("预览数据为空");
        const bytes = Uint8Array.from(atob(encoded), byte => byte.charCodeAt(0));
        if (!bytes.length) throw new Error("预览数据为空");
        return bytes;
      })
      .then(bytes => {
        if (!active || !bytes) return;
        url = URL.createObjectURL(new Blob([bytes], { type: mimeType }));
        setMedia({ url });
      })
      .catch(error => { if (active) setRemoteFailure({ error: message(error) }); });
    return () => { active = false; if (url) URL.revokeObjectURL(url); };
  }, [enabled, hash, mimeType, attempt]);

  useEffect(() => {
    if (!enabled || !hash || !remoteFailure) return undefined;
    let active = true;
    let url = "";
    readSubmissionPreview(hash, family, localItems, readPreviewFile, () => active)
      .then(bytes => {
        if (!active) return;
        if (!bytes) { setMedia(remoteFailure); return; }
        url = URL.createObjectURL(new Blob([bytes], { type: mimeType }));
        setMedia({ url });
      })
      .catch(() => { if (active) setMedia(remoteFailure); });
    return () => { active = false; if (url) URL.revokeObjectURL(url); };
  }, [enabled, hash, remoteFailure, family, localItems, mimeType]);

  return media;
}

// Mounted by cover hash. Only a failed lazy image triggers a native read, which
// verifies the SHA-256 before returning base64. A data URL needs no blob registry.
function PublicCover({ hash, src, name }) {
  const [image, setImage] = useState({ stage: "remote", src });
  useEffect(() => {
    if (image.stage !== "loading") return;
    let active = true;
    appearanceRequest("appearanceMedia", { id: hash })
      .then(encoded => {
        if (!active) return;
        setImage(typeof encoded === "string" && encoded.startsWith("/9j/")
          ? { stage: "local", src: "data:image/jpeg;base64," + encoded }
          : { stage: "failed" });
      })
      .catch(() => { if (active) setImage({ stage: "failed" }); });
    return () => { active = false; };
  }, [hash, image.stage]);

  if (!image.src) {
    return <span className="pet-media-status">{image.stage === "loading" ? "正在读取封面…" : "封面暂不可用"}</span>;
  }
  return <img className="pet-media-cover" src={image.src} alt={name + "封面"} loading="lazy"
    onError={() => setImage({ stage: image.stage === "remote" ? "loading" : "failed" })}/>;
}

function CommunityMedia({ coverHash, videoHash, localVideoSrc, playing, ownerPreview, name, family, localItems }) {
  const frameRef = useRef(null);
  const videoRef = useRef(null);
  const [errorStage, setErrorStage] = useState(0);
  const [attempt, setAttempt] = useState(0);
  const [nearViewport, setNearViewport] = useState(() => typeof IntersectionObserver !== "function");
  const [videoReady, setVideoReady] = useState(false);
  const [blobFallbackSrc, setBlobFallbackSrc] = useState("");
  const [remoteFallbackActive, setRemoteFallbackActive] = useState(false);
  const [showLoadingHint, setShowLoadingHint] = useState(false);

  useEffect(() => {
    const frame = frameRef.current;
    if (!frame || typeof IntersectionObserver !== "function") {
      setNearViewport(true);
      return undefined;
    }
    const observer = new IntersectionObserver(([entry]) => {
      if (entry?.isIntersecting) {
        setNearViewport(true);
        observer.disconnect();
      }
    }, { rootMargin: "160px 0px" });
    observer.observe(frame);
    return () => observer.disconnect();
  }, []);

  const ownerCover = useOwnerPreviewBlob(ownerPreview && nearViewport, coverHash, "image/jpeg", null, localItems, attempt);
  const ownerVideo = useOwnerPreviewBlob(ownerPreview && Boolean(videoHash) && playing, videoHash, "video/mp4", family, localItems, attempt);
  const cachedPreview = useCommunityPreviewEntry(!ownerPreview, videoHash);

  useEffect(() => {
    setErrorStage(0);
    setBlobFallbackSrc("");
    setRemoteFallbackActive(false);
  }, [videoHash, localVideoSrc]);

  // Public click preview uses a single disk-cached local transport (never downloading in the
  // background on page load and never racing a parallel remote <video> stream).
  useEffect(() => {
    if (ownerPreview || !videoHash || !playing) return undefined;
    if (localVideoSrc && errorStage === 0) return undefined;
    let alive = true;
    communityPreviewManager.requestHover(videoHash).then(entry => {
      if (!alive || entry?.cancelled) return;
      if (!entry) {
        setRemoteFallbackActive(true);
        return;
      }
      if (!entry.assetUrl && entry.relativePath) {
        communityPreviewManager.loadBlobFallback(videoHash, entry.relativePath).then(url => {
          if (alive && url) setBlobFallbackSrc(url);
        });
      }
    });
    return () => {
      alive = false;
      communityPreviewManager.clearHover(videoHash);
    };
  }, [ownerPreview, videoHash, playing, localVideoSrc, errorStage]);

  // Delay the subtle loading badge so instant disk/local cache hits never flash it.
  useEffect(() => {
    if (!playing || videoReady || ownerPreview || !videoHash) {
      setShowLoadingHint(false);
      return undefined;
    }
    const timer = setTimeout(() => setShowLoadingHint(true), 150);
    return () => clearTimeout(timer);
  }, [playing, videoReady, ownerPreview, videoHash]);

  const coverSrc = ownerPreview ? ownerCover?.url : mediaUrl(coverHash);
  const cachedSrc = !ownerPreview
    ? (blobFallbackSrc
      || (localVideoSrc && errorStage === 0 ? localVideoSrc : "")
      || cachedPreview?.assetUrl
      || (cachedPreview ? communityPreviewManager.getBlobFallback(videoHash) : "")
      || (remoteFallbackActive ? mediaUrl(videoHash) : ""))
    : (ownerVideo?.url || "");
  const mountVideo = Boolean(cachedSrc) && playing;

  const syncPlayback = useCallback(() => {
    const video = videoRef.current;
    if (!video || !playing) return;
    playMutedVideo(video);
  }, [playing]);

  // The source is owned by this effect, not by JSX: React commits a new src attribute before running
  // the previous cleanup, which would then strip the fresh source off the same node.
  useEffect(() => {
    if (!mountVideo) return undefined;
    const node = videoRef.current;
    setVideoReady(false);
    node.src = cachedSrc;
    playMutedVideo(node);
    return () => {
      releaseVideoElement(node);
    };
  }, [mountVideo, cachedSrc]);

  // Keep a lightweight retry guard only while the mounted local video has not yet started moving.
  useEffect(() => {
    if (!mountVideo || videoReady) return undefined;
    const retry = setInterval(() => {
      const node = videoRef.current;
      if (node && node.paused && !node.error) playMutedVideo(node);
    }, 350);
    return () => clearInterval(retry);
  }, [mountVideo, videoReady]);

  const handleVideoError = useCallback(() => {
    setVideoReady(false);
    if (ownerPreview || !videoHash) return;
    if (localVideoSrc && errorStage === 0) {
      setErrorStage(1);
      return;
    }
    if (errorStage < 2 && cachedPreview?.relativePath && !blobFallbackSrc) {
      setErrorStage(2);
      communityPreviewManager.loadBlobFallback(videoHash, cachedPreview.relativePath).then(url => {
        if (url) setBlobFallbackSrc(url);
        else void communityPreviewManager.requestHover(videoHash, { forceRefresh: true });
      });
      return;
    }
    if (errorStage < 3) {
      setErrorStage(3);
      setBlobFallbackSrc("");
      void communityPreviewManager.requestHover(videoHash, { forceRefresh: true });
    }
  }, [ownerPreview, videoHash, localVideoSrc, errorStage, cachedPreview, blobFallbackSrc]);

  if (ownerPreview && ownerCover?.error && !coverSrc) {
    return (
      <div ref={frameRef} className="pet-media-layer">
        <button
          type="button"
          className="pet-media-status"
          title={ownerCover.error}
          onClick={() => setAttempt(n => n + 1)}
        >
          预览读取失败，重试
        </button>
      </div>
    );
  }

  return (
    <div ref={frameRef} className="pet-media-layer">
      {coverSrc && !ownerPreview && <PublicCover key={coverHash} hash={coverHash} src={coverSrc} name={name}/>}
      {coverSrc && ownerPreview && <img className="pet-media-cover" src={coverSrc} alt={name + "封面"} loading="lazy"/>}
      {!coverSrc && !mountVideo && <span className="pet-media-status" role="status">正在读取预览…</span>}
      {mountVideo && (
        <video
          ref={videoRef}
          className={"pet-media-video" + (playing && (videoReady || !coverSrc) ? " is-visible" : "")}
          controls
          autoPlay
          muted
          loop
          playsInline
          disablePictureInPicture
          preload="auto"
          onLoadedMetadata={syncPlayback}
          onLoadedData={() => {
            if (videoRef.current && videoRef.current.readyState >= 2) setVideoReady(true);
            syncPlayback();
          }}
          onCanPlay={syncPlayback}
          onPlaying={() => setVideoReady(true)}
          onTimeUpdate={() => { if (!videoReady && videoRef.current && !videoRef.current.paused) setVideoReady(true); }}
          onError={handleVideoError}
        />
      )}
      {showLoadingHint && !videoReady && (
        <span className="pet-media-loading" aria-hidden="true">
          <Loader size={14} className="spin" />
        </span>
      )}
    </div>
  );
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
  const [listError,setListError] = useState("");
  const [actionError,setActionError] = useState("");
  const error = actionError || listError;
  const [notice,setNotice] = useState("");
  const [busy,setBusy] = useState("");
  const [preview,setPreview] = useState(null);
  const sectionRef = useRef(null);
  useEffect(() => {
    setList(null); setListError(""); setActionError(""); setPreview(null);
    return loadAppearanceList(tab, page, {
      request: appearanceRequest,
      onResult(result) { setListError(""); setList(result); },
      onError(failure, retrying) {
        setListError(message(failure) + (retrying ? " 稍后将自动重试。" : ""));
      },
    });
  }, [tab, page, revision]);
  useEffect(() => {
    const items = list?.items;
    if (!items?.length) return undefined;
    const publicVideoHashes = [];
    for (const item of items) {
      if (item.status !== "published") continue;
      const clips = (item.families || []).filter(f => mediaUrl(f.video));
      const defaultClip = clips.find(f => f.family === "welcome") || clips[0];
      if (defaultClip?.video) publicVideoHashes.push(defaultClip.video);
    }
    for (const item of items) {
      if (item.status !== "published") continue;
      for (const clip of item.families || []) {
        if (mediaUrl(clip.video)) publicVideoHashes.push(clip.video);
      }
    }
    if (publicVideoHashes.length) {
      // Read-only disk cache check (zero network traffic, no background prefetch).
      void communityPreviewManager.hydrate(publicVideoHashes);
    }
    return () => {
      communityPreviewManager.cancelAll();
    };
  }, [list]);
  async function addToGallery(item) {
    if (busy) return;
    const task = Symbol();
    setExitReason(task, "社区形象正在添加到本机");
    setBusy(item.id); setNotice(""); setActionError("");
    try {
      const record = await installAppearance(item, settings);
      setAdded(current => [...current, record.id]);
      await refreshLocal();
      setNotice("已添加到「我的形象」");
    } catch (e) { setNotice(""); setActionError(message(e)); } finally { setExitReason(task, ""); setBusy(""); }
  }
  async function favorite(item) {
    setBusy(item.id); setActionError("");
    try { await appearanceRequest("appearanceFavorite",{id:item.id,active:!item.favorite}); setRevision(r=>r+1); }
    catch(e){setActionError(message(e));} finally{setBusy("");}
  }
  function navigateBrowse(nextPage) {
    if (nextPage === page || busy) return;
    setList(null);
    setPreview(null);
    setPage(nextPage);
    sectionRef.current?.scrollIntoView({ block: "start" });
  }
  const hasNextPage = list?.nextOffset != null;
  return <section ref={sectionRef} className="appearance-community" aria-label="形象社区">
    {downloads.map(task => <DownloadProgress key={task.id} task={task}/>)}
    {notice && <p role="status">{notice}</p>}
    {error && <p role="alert">{error} <button onClick={()=>setRevision(r=>r+1)}>刷新</button></p>}
    {!list && !error && <p>正在读取社区形象…</p>}
    {list && !list.items.length && <p>{{browse:"暂无已上架形象",favorites:"还没有收藏的形象",mine:"暂无形象发布记录"}[tab]}</p>}
    <div className="pet-community-grid">{list?.items.map(item => {
      const libraryId = item.id + "-v" + item.version;
      const localMatch = localItems.find(local => local.id === libraryId);
      const localClips = (localMatch?.families || []).filter(f => f?.ok && f?.videoSrc);
      const inLibrary = added.includes(libraryId) || Boolean(localMatch);
      const downloading = downloads.some(task => task.id === libraryId);
      const published = item.status === "published";
      const ownerPreview = !published && tab === "mine" && item.ownerPreview === true;
      const clips = (item.families || []).filter(f => mediaUrl(f.video));
      const defaultClip = clips.find(f => f.family === "welcome") || clips[0] || null;
      const playing = preview?.id === libraryId;
      const activeClip = playing ? (clips.find(f => f.video === preview.hash) || defaultClip) : null;
      const localActiveClip = activeClip ? localClips.find(f => f.family === activeClip.family) : null;
      const intro = item.description?.trim() || item.persona?.intro?.trim();
      const description = [intro, item.reason?.trim()].filter(Boolean).join("\n");
      const stopPreview = () => {
        setPreview(current => (current?.id === libraryId ? null : current));
        communityPreviewManager.cancelAll();
      };
      return <article className="pet-community-card" key={libraryId}>
        {(published || ownerPreview) && (mediaUrl(item.cover) || clips.length > 0) && <div className="pet-media-frame">
          <CommunityMedia
            coverHash={item.cover}
            videoHash={activeClip?.video || ""}
            localVideoSrc={published ? (localActiveClip?.videoSrc || "") : ""}
            playing={playing && Boolean(activeClip)}
            ownerPreview={ownerPreview}
            name={item.name}
            family={activeClip?.family || null}
            localItems={localItems}
          />
          {!playing && defaultClip && (
            <button
              type="button"
              className="pet-media-preview"
              onClick={() => setPreview({ id: libraryId, hash: defaultClip.video })}
            >
              <Play size={12} fill="currentColor"/>预览动作
            </button>
          )}
        </div>}
        <div className="pet-community-body">
          {playing && clips.length > 0 && <div className="pet-preview-controls">
            <select
              aria-label="选择动作"
              value={activeClip?.video || preview.hash}
              onChange={e => setPreview({ id: libraryId, hash: e.target.value })}
            >
              {clips.map(f => <option key={f.family} value={f.video}>{appearanceStateLabel(f.family)}</option>)}
            </select>
            <button type="button" className="btn-ghost btn-sm" onClick={stopPreview}>结束预览</button>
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
    {list && tab === "browse" && <nav className="pet-community-pagination" aria-label="社区广场分页">
      <button type="button" className="btn-secondary btn-sm" disabled={!page || !!busy} onClick={() => navigateBrowse(page - 1)}>上一页</button>
      {appearanceBrowsePageNumbers(page, hasNextPage).map(number => number === "ellipsis"
        ? <span aria-hidden="true" key={number}>…</span>
        : <button type="button" className="btn-secondary btn-sm pet-community-page" key={number}
          aria-current={number === page ? "page" : undefined} aria-label={`第 ${number + 1} 页`}
          disabled={!!busy} onClick={() => navigateBrowse(number)}>{number + 1}</button>)}
      <button type="button" className="btn-secondary btn-sm" disabled={!hasNextPage || !!busy} onClick={() => navigateBrowse(page + 1)}>下一页</button>
    </nav>}
    {list && tab !== "browse" && (page>0 || hasNextPage) && <nav aria-label="社区分页"><button disabled={!page||!!busy} onClick={()=>setPage(p=>p-1)}>上一页</button> 第 {page+1} 页 <button disabled={!hasNextPage||!!busy} onClick={()=>setPage(p=>p+1)}>下一页</button></nav>}
  </section>;
}
