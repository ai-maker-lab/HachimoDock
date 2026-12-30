/**
 * [Input] Media runtime readiness and appearances persisted by `lib/appearance-store.js`.
 * [Output] Card grid with the built-in Terrier first, near-viewport hover-play previews,
 *          compact source chooser, direct MP4 creation and exit protection for drafts and imports,
 *          cached local/Codex scans,
 *          cached initial render, unobstructed previews, gallery-only creation/import/detail management actions,
 *          and device-aware custom-appearance deletion with device-only or PC-and-device scope,
 *          Codex/community import flows, a first-visit quick-start modal
 *          that stays reopenable from the page help action, and per-card 人设与声音
 *          (persona + Doubao voice) editing that is mandatory right after any creation flow;
 *          saving explains next-reply application without switching the device appearance;
 *          generation cards show trial and concurrent action timing, retained warnings and paid recovery.
 *          Local generation history occupies space only when records are present.
 *          Gallery refresh rechecks the device. Deletion requires fresh matching pack evidence.
 *          Deletion reserves the appearance through the device acknowledgement and local removal.
 * [Pos] component node in pc/src
 * [Sync] If this file changes, update this header and `pc/src/.folder.md`.
 */

import { navigateTabs } from "./lib/tab-navigation.js";
import { appearanceStateLabel } from "./lib/appearance-state-label.js";
import { generationProgress } from "./lib/generation-progress.js";
import { formatDuration } from "./lib/appearance-transfer-progress.js";
import { useDialogFocus } from "./component-center/use-dialog-focus.js";
import { setExitReason, useExitProtection } from "./lib/exit-protection.js";
import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  RefreshCw,
  Loader,
  AlertCircle,
  Download,
  X,
  Globe,
  ExternalLink,
  CheckCircle,
  CheckCircle2,
  Mic,
  Sparkles,
  Trash2,
  Unplug,
  UploadCloud,
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import {
  getCachedAppearances,
  deleteAppearance,
  listAppearances,
  saveUploadedVideoAppearance,
} from "./lib/appearance-store.js";
import { listBuiltinAppearances } from "./lib/builtin-appearances.js";
import "./component-center/community.css";
import "./appearance-community.css";
import AppearanceCommunity, { PublishAppearance } from "./AppearanceCommunity.jsx";
import AppearancePreview from "./AppearancePreview.jsx";
import GenerationDiagnostics from "./GenerationDiagnostics.jsx";
import { assertNoActiveAction, reserveAppearance } from "./lib/appearance-jobs.js";
import { listGenerationHistory } from "./lib/avatar-pipeline/session.js";
import { resolveGalleryPreviewMedia } from "./lib/appearance-preview.js";
import { FAMILIES } from "./lib/avatar-pipeline/families.js";
import {
  buildCodexPetSnapshot,
  findUpdatedCodexPets,
  formatCodexPetModifiedAt,
  parseCommunityPetImportInput,
  sortCodexPetsByModifiedAt,
} from "./lib/codex-community-import.js";
import {
  checkFfmpegAvailable,
  importCodexPet,
  installCodexCommunityPet,
  listCodexPets,
} from "./lib/codex-pets-client.js";
import {
  acknowledgeGenerationTask,
  showSavedGenerationTask,
  abortGenerationTask,
  subscribeGenerationTask,
  initializeGenerationRecovery,
  resumeGenerationTask,
  confirmGenerationStage,
  dismissGenerationSession,
} from "./lib/generation-task.js";
import PersonaVoiceModal from "./PersonaVoiceModal.jsx";
import { listPersonaSetupPending, clearPersonaSetupPending, personaSummaryLabel } from "./lib/persona-voice.js";
import { usePersonaTtsSettings } from "./lib/use-persona-tts-settings.js";
import PageShell from "./shell/PageShell.jsx";
import Card from "./shell/Card.jsx";
import { useDeviceContext } from "./shell/DeviceContext.jsx";
import { useToast } from "./shell/ToastStack.jsx";
import PageOnboardingModal, {
  usePageOnboarding,
} from "./shell/PageOnboardingModal.jsx";
import { ONBOARDING_PAGE_IDS } from "./lib/onboarding-state.js";

const MEDIA_IMPORT_UNAVAILABLE = "视频转换工具或系统 H.264 编码器不可用，暂时无法导入。请检查客户端安装是否完整及系统视频编码支持。";

const COMMUNITY_SOURCES = [
  {
    id: "codex-pets-net",
    url: "https://codex-pets.net",
    name: "Codex Pets",
  },
];

function codexPetPreviewSrc(pet) {
  return pet?.previewDataUrl || pet?.preview_data_url || "";
}

async function readFileAsBytes(file) {
  return new Uint8Array(await file.arrayBuffer());
}

const GALLERY_TABS = [["local", "我的形象"], ["browse", "社区广场"], ["favorites", "我的收藏"], ["mine", "我的创作"]];

const APPEARANCE_CHECK_HINTS = {
  busy: "设备正忙，请稍后刷新以核对当前形象。",
  changed: "设备连接已变化，请刷新以核对当前形象。",
  unsupported: "当前固件不支持读取设备形象。",
  unavailable: "设备连接尚未就绪，请稍后刷新。",
  unmatched: "设备使用的素材包与本地形象未完全匹配。",
  failed: "暂时无法读取设备形象，请刷新重试。",
};

export default function AppearanceGallery({ hasWizardDraft = false, binding, onEnterWizard, onOpenDetail, onOpenApiSettings }) {
  const {
    currentDisplay,
    deviceConnected,
    applyDesktopPet,
    refreshAppearances,
    reconcileAppearanceFromDevice,
    verifyAppearanceForDeletion,
    wifi,
  } = useDeviceContext();
  const { push } = useToast();
  const { status: ttsSettings, loading: ttsLoading } = usePersonaTtsSettings();
  const onboarding = usePageOnboarding(ONBOARDING_PAGE_IDS.APPEARANCE_GALLERY);

  const [items, setItems] = useState(() => getCachedAppearances() || null);
  const [error, setError] = useState("");
  const [galleryTab, setGalleryTab] = useState("local");
  const [communityRefresh, setCommunityRefresh] = useState(0);
  const [publishTarget, setPublishTarget] = useState(null);
  const [refreshing, setRefreshing] = useState(false);
  const checkedOnEntry = useRef(false);
  useEffect(() => {
    if (galleryTab !== "local") {
      checkedOnEntry.current = false;
      return;
    }
    if (checkedOnEntry.current) return;
    checkedOnEntry.current = true;
    if (["busy", "failed", "changed", "unmatched"].includes(currentDisplay.appearanceStatus)) {
      void reconcileAppearanceFromDevice();
    }
  }, [galleryTab, currentDisplay.appearanceStatus, reconcileAppearanceFromDevice]);

  // ── Codex import modal ──
  const [codexModalOpen, setCodexModalOpen] = useState(false);
  const [codexPets, setCodexPets] = useState(null);
  const [codexLoading, setCodexLoading] = useState(false);
  const [codexError, setCodexError] = useState("");
  const [importError, setImportError] = useState("");
  const [importingId, setImportingId] = useState("");

  // ── Community import modal ──
  const [communityModalOpen, setCommunityModalOpen] = useState(false);
  const [creationModalOpen, setCreationModalOpen] = useState(false);
  const [videoUploadModalOpen, setVideoUploadModalOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState(null);
  const [deletePending, setDeletePending] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  useExitProtection(importingId ? "形象正在导入" : deletePending ? "形象正在删除" : "");
  const deleteReturnFocusRef = useRef(null);
  // { appearance, required, afterSave } — required=true right after a creation flow.
  const [personaTarget, setPersonaTarget] = useState(null);

  const reload = useCallback(async ({ force = false, checkDevice = false } = {}) => {
    setRefreshing(true);
    setError("");
    try {
      const records = checkDevice
        ? (await Promise.all([refreshAppearances({ throwOnError: true }), reconcileAppearanceFromDevice()]))[0]
        : await listAppearances({ force });
      setItems(records);
      return records;
    } catch (err) {
      console.error(err);
      setError(err?.message || String(err));
      // Don't blank the grid on transient sync errors: keep whatever we already
      // had on screen, otherwise fall back to the built-in Westie/Terrier so
      // users never see an empty gallery.
      setItems((current) => (current && current.length > 0 ? current : listBuiltinAppearances()));
    } finally {
      setRefreshing(false);
    }
  }, [refreshAppearances, reconcileAppearanceFromDevice]);

  useEffect(() => {
    reload();
  }, [reload]);

  const openPersonaEditor = useCallback((row, options = {}) => {
    if (!row) return;
    setPersonaTarget({
      appearance: row,
      required: Boolean(options.required),
      afterSave: typeof options.afterSave === "function" ? options.afterSave : null,
    });
  }, []);

  const closePersonaEditor = useCallback(() => setPersonaTarget(null), []);

  const handlePersonaSkipped = useCallback(() => {
    const target = personaTarget;
    if (target?.appearance?.id) {
      clearPersonaSetupPending(target.appearance.id);
    }
    setPersonaTarget(null);
    if (target?.afterSave) target.afterSave();
  }, [personaTarget]);

  const handlePersonaSaved = useCallback(
    async (saved) => {
      const target = personaTarget;
      setPersonaTarget(null);
      push({
        tone: "success",
        title: `人设与声音已保存 · ${(target?.appearance?.type === "builtin" ? target.appearance.name : saved?.persona?.display_name) || ""}`,
        message: "正在对话时，将从下一轮回复开始使用新设置。",
      });
      await reload({ force: true });
      if (target?.afterSave) target.afterSave();
    },
    [personaTarget, push, reload],
  );

  // A freshly created appearance (wizard / upload / import) must get its persona and voice
  // before use: the store marks it pending, this effect forces the modal once it is listed.
  useEffect(() => {
    if (!items || personaTarget) return;
    const pending = listPersonaSetupPending();
    if (pending.length === 0) return;
    // A missing or unreadable manifest may return on the next scan.
    // Only an explicit deletion, save or skip can clear the setup marker.
    const row = items.find((item) => pending.includes(item.id) && item.personaVoice && !item.personaVoice.configured);
    if (row) openPersonaEditor(row, { required: true });
  }, [items, personaTarget, openPersonaEditor]);


  // Subscribe to the global generation task so the in-progress card shows live
  // progress regardless of how the user reached the gallery. Auto-reload when
  // a run terminates — the task persists incrementally, so a fresh listing
  // pulls in the new appearance without the user pressing 刷新.
  const [task, setTask] = useState(null);
  const lastEpochRef = useRef(0);
  useEffect(() => {
    return subscribeGenerationTask((s) => {
      setTask(s);
      if (s.completionEpoch > lastEpochRef.current) {
        lastEpochRef.current = s.completionEpoch;
        reload({ force: true });
      }
    });
  }, [reload]);
  const taskVisible = task?.status && task.status !== "idle";
  const [historyRefresh, setHistoryRefresh] = useState(0);

  const openCodexImport = useCallback(async () => {
    setCodexError("");
    setImportError("");
    setCodexPets(null);
    setCodexModalOpen(true);
    setCodexLoading(true);
    try {
      const hasFfmpeg = await checkFfmpegAvailable();
      if (!hasFfmpeg) {
        setCodexError(MEDIA_IMPORT_UNAVAILABLE);
        return;
      }
      const pets = await listCodexPets();
      setCodexPets(sortCodexPetsByModifiedAt(pets));
    } catch (err) {
      console.error(err);
      setCodexError(err?.message || String(err));
    } finally {
      setCodexLoading(false);
    }
  }, []);

  const handleImportPet = useCallback(
    async (petId, { closeModal = "codex" } = {}) => {
      setImportingId(petId);
      setCodexError("");
      setImportError("");
      try {
        const result = await importCodexPet(petId);
        if (closeModal === "codex") setCodexModalOpen(false);
        else if (closeModal === "community") setCommunityModalOpen(false);
        const records = await reload({ force: true });
        const createdId = result?.appearanceId || "";
        const created = createdId ? (records || []).find((row) => row.id === createdId) : null;
        if (created) openPersonaEditor(created, { required: true, afterSave: () => onOpenDetail?.(createdId) });
        else if (createdId) onOpenDetail?.(createdId);
        return { ok: true, appearanceId: createdId };
      } catch (err) {
        console.error(err);
        const message = err?.message || String(err);
        setImportError(message);
        return { ok: false, error: message };
      } finally {
        setImportingId("");
      }
    },
    [reload, onOpenDetail, openPersonaEditor],
  );

  const handleAiGenerateSource = useCallback(() => {
    setCreationModalOpen(false);
    onEnterWizard?.();
  }, [onEnterWizard]);

  const handleVideoUploadSource = useCallback(() => {
    setCreationModalOpen(false);
    setVideoUploadModalOpen(true);
  }, []);

  const handleCodexImportSource = useCallback(() => {
    setCreationModalOpen(false);
    openCodexImport();
  }, [openCodexImport]);

  const handleCommunityImportSource = useCallback(() => {
    setCreationModalOpen(false);
    setCommunityModalOpen(true);
  }, []);

  const handleUploadedVideoCreated = useCallback(
    async (record) => {
      const records = await reload({ force: true });
      const createdId = record?.id || "";
      const created = createdId ? (records || []).find((row) => row.id === createdId) : null;
      if (created) openPersonaEditor(created, { required: true, afterSave: () => onOpenDetail?.(createdId) });
      else if (createdId) onOpenDetail?.(createdId);
    },
    [reload, onOpenDetail, openPersonaEditor],
  );

  const activeAppearanceId = currentDisplay.appearanceUnverified ? "" : currentDisplay.appearance?.id || "";
  const checkHint = APPEARANCE_CHECK_HINTS[currentDisplay.appearanceStatus];

  const requestAppearanceDelete = useCallback((row) => {
    if (!row || row.type === "builtin" || !currentDisplay.appearanceProof) return;
    try {
      assertNoActiveAction(row.id);
    } catch (error) {
      push({ tone: "warning", title: "暂时无法删除形象", message: error.message });
      return;
    }
    deleteReturnFocusRef.current = document.activeElement;
    setDeleteTarget({ ...row, appearanceProof: currentDisplay.appearanceProof });
    setDeleteError("");
  }, [push, currentDisplay.appearanceProof]);

  const closeAppearanceDelete = useCallback(() => {
    if (deletePending) return;
    setDeleteTarget(null);
    setDeleteError("");
    window.setTimeout(() => {
      const previous = deleteReturnFocusRef.current;
      if (previous?.isConnected && typeof previous.focus === "function") {
        previous.focus();
      }
    }, 0);
  }, [deletePending]);

  // Resetting the active appearance needs a device ACK: USB, or a trusted
  // Wi-Fi control channel that reports appearance capacity.
  const canResetActiveDevice = deviceConnected || Boolean(wifi?.appearanceCapacity && wifi?.controlTrusted);

  const confirmAppearanceDelete = useCallback(async (mode) => {
    if (!deleteTarget || deletePending) return;
    const deleteFromPc = mode === "pc-and-device";
    const isActiveOnDevice = deleteTarget.id === activeAppearanceId;
    if (!deleteFromPc && !isActiveOnDevice) return;
    if (isActiveOnDevice && !canResetActiveDevice) {
      setDeleteError("请先通过 USB（或已授权无线控制的 Wi-Fi）连接当前设备，再删除设备端正在使用的形象。");
      return;
    }

    setDeletePending(true);
    setDeleteError("");
    let deletion;
    try {
      deletion = reserveAppearance(deleteTarget.id, "delete");
      const expectedTarget = await verifyAppearanceForDeletion(activeAppearanceId, deleteTarget.appearanceProof);
      if (isActiveOnDevice) {
        const builtinAppearance = listBuiltinAppearances()[0];
        await applyDesktopPet(builtinAppearance, {
          expectedTarget,
          initialProgress: {
            text: "正在把设备恢复为内置默认形象…",
            percent: 0,
          },
        });
      }

      if (deleteFromPc) {
        // Device reset deliberately happens first. If its ACK/sync fails, the
        // local source remains available for a safe retry.
        await deleteAppearance(deleteTarget.id, deletion);
        const records = await refreshAppearances();
        setItems(records);
      }

      push({
        tone: "success",
        title: deleteFromPc
          ? `已从 PC 和设备删除 · ${deleteTarget.name}`
          : `已从设备删除 · ${deleteTarget.name}`,
        message: isActiveOnDevice
          ? "设备已恢复为内置默认形象。"
          : "PC 本地源已删除；当前设备未使用该形象，无需修改设备端。",
      });
      setDeleteTarget(null);
      setDeleteError("");
      window.setTimeout(() => {
        const previous = deleteReturnFocusRef.current;
        if (previous?.isConnected && typeof previous.focus === "function") {
          previous.focus();
        }
      }, 0);
    } catch (deleteFailure) {
      console.error(deleteFailure);
      setDeleteError(deleteFailure?.message || String(deleteFailure));
    } finally {
      deletion?.release();
      setDeletePending(false);
    }
  }, [
    activeAppearanceId,
    applyDesktopPet,
    verifyAppearanceForDeletion,
    canResetActiveDevice,
    deletePending,
    deleteTarget,
    push,
    refreshAppearances,
  ]);

  const refreshButton = (
    <button
      key="refresh"
      type="button"
      className="btn-secondary btn-sm"
      onClick={() => {
        if (galleryTab !== "local") return setCommunityRefresh(n => n + 1);
        setHistoryRefresh(n => n + 1);
        void reload({ force: true, checkDevice: true });
      }}
      disabled={refreshing}
    >
      <RefreshCw size={14} className={refreshing ? "spin" : undefined} />
      刷新
    </button>
  );

  const addAppearanceActions = (
    <div key="add-actions" className="appearance-gallery-actions" aria-label="添加形象">
      {hasWizardDraft && (
        <button type="button" className="btn-secondary btn-sm" onClick={onEnterWizard}>继续编辑草稿</button>
      )}
      <button type="button" className="btn-primary btn-sm" onClick={() => setCreationModalOpen(true)}>
        <Sparkles size={14} /> 新建自定义形象
      </button>
    </div>
  );

  return (
    <PageShell
      title="形象画廊"
      subtitle="选择形象可预览动作、试听提示音，也可以调整人设与声音。"
      actions={[refreshButton, addAppearanceActions]}
      help={onboarding.show}
    >
      <PageOnboardingModal
        id="appearance-gallery"
        open={onboarding.open}
        onClose={onboarding.dismiss}
        title="创建并使用自定义形象，只要三步"
        description="在形象画廊创建和管理形象，在「桌宠伙伴」选择设备当前显示的形象。"
        steps={[
          {
            title: "选择来源",
            description: "AI 生成、上传 MP4、Codex 或社区导入，任选一种。",
          },
          {
            title: "预览并完善",
            description: "进入详情检查各个动作，也可以单独替换视频和声音。",
          },
          {
            title: "应用到设备",
            description: "打开「桌宠伙伴」，跟随目标 Agent，再点顶部的「更换形象」。",
          },
        ]}
        actions={[
          {
            label: "选择创建方式",
            variant: "primary",
            icon: <Sparkles size={14} />,
            onClick: () => {
              setCreationModalOpen(true);
            },
          },
        ]}
      />

      <div className="community-toolbar appearance-toolbar" data-gallery-tab={galleryTab}>
        <div className="community-tabs" role="tablist" aria-label="形象画廊栏目">
          {GALLERY_TABS.map(([id, label]) => (
            <button key={id} type="button" role="tab" aria-selected={galleryTab === id}
              tabIndex={galleryTab === id ? 0 : -1}
              onKeyDown={event => navigateTabs(event, GALLERY_TABS.map(([key]) => key), id, setGalleryTab)}
              onClick={() => setGalleryTab(id)}>{label}</button>
          ))}
        </div>
      </div>
      {galleryTab !== "local" ? <AppearanceCommunity key={galleryTab+communityRefresh} tab={galleryTab} settings={ttsSettings} localItems={items || []}
        refreshLocal={async()=>{await reload({force:true});await refreshAppearances();}}/> : <>
      {error && (
        <div className="message-banner message-banner--error">
          <AlertCircle size={14} /> 读取形象失败：{error}
        </div>
      )}

      {task?.status === "idle" && task.recoveryReadError && (
        <div className="message-banner message-banner--error" role="alert">
          上次生成任务的记录读取失败：{task.recoveryReadError}
          <button type="button" className="btn-secondary btn-sm" onClick={initializeGenerationRecovery}>
            重新读取任务
          </button>
        </div>
      )}
      {!taskVisible && task?.collapsedStatus && (
        <div className="message-banner">
          <span>「{task.appearanceName || "未命名形象"}」还有未完成的动作，已有成果已保留。</span>
          <button type="button" className="btn-secondary btn-sm" onClick={showSavedGenerationTask}>查看未完成任务</button>
        </div>
      )}
      {taskVisible && (
        <Card>
          <RunningTaskCard
            task={task}
            onAbort={abortGenerationTask}
            onDismiss={() => acknowledgeGenerationTask(task.completionEpoch)}
            onOpenDetail={onOpenDetail}
          />
        </Card>
      )}

      <GenerationHistory
        refresh={historyRefresh}
        status={task?.status}
        completionEpoch={task?.completionEpoch}
        onOpenDetail={onOpenDetail}
      />
      {checkHint && <p className="muted small" role="status">{checkHint} 为保护本地素材，暂不能删除。</p>}

      {currentDisplay.appearanceUnverified && !checkHint && (
        <p className="muted small" role="status">设备形象尚未核验。可浏览本地形象，核验素材包后才能删除。</p>
      )}
      {items === null ? (
        <div className="empty-state">
          <Loader size={20} className="spin" />
          <div>
            <strong>正在加载形象列表…</strong>
          </div>
        </div>
      ) : items.length === 0 ? (
        <div className="empty-state">
          <div>
            <strong>还没有自定义形象</strong>
          </div>
          <div className="muted small">
            上传参考图，确认一段试片后，再继续生成完整的 11 段桌宠动画。
          </div>
        </div>
      ) : (
        <div className="appearance-grid region-card">
          {items.map((row) => (
            <AppearanceCard
              key={row.id}
              row={row}
              ttsSettings={ttsLoading ? null : ttsSettings}
              isActive={row.id === activeAppearanceId}
              onOpenDetail={onOpenDetail}
              onRequestDelete={requestAppearanceDelete}
              deleteDisabled={!currentDisplay.appearanceProof}
              onOpenPersona={openPersonaEditor}
              onPublish={setPublishTarget}
            />
          ))}
        </div>
      )}

      </>}
      {publishTarget && <PublishAppearance row={publishTarget} settings={ttsSettings} onClose={()=>setPublishTarget(null)}
        onSubmitted={result=>{setPublishTarget(null);setGalleryTab("mine");push({tone:"success",title:result.status==="published" ? "该版本已上架" : "已提交形象审核"});}}/>}
      {personaTarget && (
        <PersonaVoiceModal
          appearance={personaTarget.appearance}
          required={personaTarget.required}
          onClose={closePersonaEditor}
          onSkip={handlePersonaSkipped}
          onSaved={handlePersonaSaved}
          onOpenApiSettings={onOpenApiSettings}
        />
      )}

      {deleteTarget && (
        <AppearanceDeleteModal
          appearance={deleteTarget}
          activeOnDevice={deleteTarget.id === activeAppearanceId}
          canResetActiveDevice={canResetActiveDevice}
          pending={deletePending}
          error={deleteError}
          onClose={closeAppearanceDelete}
          onConfirm={confirmAppearanceDelete}
        />
      )}

      {creationModalOpen && (
        <CreationSourceModal
          hasWizardDraft={hasWizardDraft}
          onClose={() => setCreationModalOpen(false)}
          onAiGenerate={handleAiGenerateSource}
          onVideoUpload={handleVideoUploadSource}
          onCodexImport={handleCodexImportSource}
          onCommunityImport={handleCommunityImportSource}
        />
      )}

      {videoUploadModalOpen && (
        <VideoUploadModal
          onClose={() => setVideoUploadModalOpen(false)}
          onCreated={handleUploadedVideoCreated}
        />
      )}

      {codexModalOpen && (
        <CodexImportModal
          loading={codexLoading}
          pets={codexPets}
          error={codexError || importError}
          importingId={importingId}
          onClose={() => {
            if (importingId) return;
            setCodexModalOpen(false);
          }}
          onPick={(petId) => handleImportPet(petId, { closeModal: "codex" })}
        />
      )}

      {communityModalOpen && (
        <CommunityImportModal
          importingId={importingId}
          importError={importError}
          onClose={() => {
            if (importingId) return;
            setCommunityModalOpen(false);
          }}
          onImport={(petId) => handleImportPet(petId, { closeModal: "community" })}
        />
      )}

    </PageShell>
  );
}

function CreationSourceModal({
  hasWizardDraft,
  onClose,
  onAiGenerate,
  onVideoUpload,
  onCodexImport,
  onCommunityImport,
}) {
  const options = [
    {
      key: "ai",
      icon: <Sparkles size={18} />,
      title: hasWizardDraft ? "图片AI生成 · 继续草稿" : "图片AI生成",
      desc: hasWizardDraft ? "可以继续编辑当前草稿，或进入后放弃草稿并重新开始。" : "上传参考图，用现有生成向导生成完整状态视频。",
      action: onAiGenerate,
    },
    {
      key: "video",
      icon: <UploadCloud size={18} />,
      title: "自定义上传视频",
      desc: "直接上传 MP4 作为一个状态视频，再到详情页补齐或替换其他状态。",
      action: onVideoUpload,
    },
    {
      key: "codex",
      icon: <Download size={18} />,
      title: "Codex 导入",
      desc: "扫描本机 Codex pets，并转换成 Pet Manager 形象。",
      action: onCodexImport,
    },
    {
      key: "community",
      icon: <Globe size={18} />,
      title: "从 Codex 社区导入",
      desc: "打开社区或粘贴安装命令，再导入到本地形象库。",
      action: onCommunityImport,
    },
  ];

  const dialogRef = useDialogFocus(onClose, false);
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="新建自定义形象" tabIndex={-1} className="modal-card modal-card--wide" onClick={(event) => event.stopPropagation()}>
        <div className="modal-header">
          <div>
            <h3 className="modal-title">新建自定义形象</h3>
            <div className="modal-subtitle">选择素材来源，创建后可在详情页替换每个状态视频。</div>
          </div>
          <button className="icon-btn" type="button" onClick={onClose} aria-label="关闭">
            <X size={16} />
          </button>
        </div>
        <div className="modal-body">
          <div className="creation-source-grid">
            {options.map((option) => (
              <button
                key={option.key}
                type="button"
                data-card-surface="" className="creation-source-card"
                onClick={option.action}
              >
                <span className="creation-source-card__icon">{option.icon}</span>
                <span className="creation-source-card__copy">
                  <strong>{option.title}</strong>
                  <span>{option.desc}</span>
                </span>
              </button>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

function isMp4Upload(file) {
  if (!file) return false;
  if ((file.type || "").toLowerCase() === "video/mp4") return true;
  return /\.mp4$/i.test(file.name || "");
}

function VideoUploadModal({ onClose, onCreated }) {
  const defaultFamily = FAMILIES[0]?.family || "working";
  const [appearanceName, setAppearanceName] = useState("");
  const [description, setDescription] = useState("");
  const [family, setFamily] = useState(defaultFamily);
  const [videoFile, setVideoFile] = useState(null);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const dirty = videoFile || appearanceName.trim() || description.trim() || family !== defaultFamily;
  useExitProtection(!saving && dirty ? "视频形象尚未保存" : "");

  const handleVideoFile = useCallback((file) => {
    if (!file) return;
    if (!isMp4Upload(file)) {
      setError("当前仅支持 MP4 状态视频。");
      setVideoFile(null);
      return;
    }
    setError("");
    setVideoFile(file);
    if (!appearanceName.trim()) {
      setAppearanceName(file.name.replace(/\.mp4$/i, ""));
    }
  }, [appearanceName]);

  const handleDrop = useCallback(
    (event) => {
      event.preventDefault();
      const file = event.dataTransfer.files?.[0];
      if (file) handleVideoFile(file);
    },
    [handleVideoFile],
  );

  const handleCreate = useCallback(async () => {
    if (!videoFile || saving) return;
    const task = Symbol();
    setExitReason(task, "形象视频仍在保存");
    setSaving(true);
    setError("");
    try {
      const videoBytes = await readFileAsBytes(videoFile);
      const record = await saveUploadedVideoAppearance({
        appearanceName: appearanceName,
        description: description,
        family: family,
        videoBytes: videoBytes,
        originalFilename: videoFile.name,
      });
      await onCreated?.(record);
      onClose?.();
    } catch (err) {
      console.error(err);
      setError(err?.message || String(err));
    } finally {
      setExitReason(task, "");
      setSaving(false);
    }
  }, [appearanceName, description, family, onClose, onCreated, saving, videoFile]);

  const dialogRef = useDialogFocus(onClose, saving);
  return (
    <div className="modal-backdrop" onClick={saving ? undefined : onClose}>
      <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="自定义上传视频" tabIndex={-1} className="modal-card modal-card--wide" onClick={(event) => event.stopPropagation()}>
        <div className="modal-header">
          <div>
            <h3 className="modal-title">自定义上传视频</h3>
            <div className="modal-subtitle">上传一个 MP4 作为初始状态视频，其他状态可稍后在详情页替换。</div>
          </div>
          <button className="icon-btn" type="button" onClick={onClose} disabled={saving} aria-label="关闭">
            <X size={16} />
          </button>
        </div>
        <div className="modal-body">
          <div className="video-upload-modal__grid">
            <label
              className="video-upload-modal__drop"
              onDragOver={(event) => event.preventDefault()}
              onDrop={handleDrop}
            >
              <UploadCloud size={24} />
              <strong>{videoFile ? videoFile.name : "选择或拖入 MP4 视频"}</strong>
              <span>当前仅支持 MP4 状态视频</span>
              <input
                type="file"
                accept="video/mp4,.mp4"
                onChange={(event) => handleVideoFile(event.target.files?.[0])}
                disabled={saving}
              />
            </label>
            <div className="video-upload-modal__form">
              <label className="ui-field">
                <span className="ui-field__label">形象名称</span>
                <input
                  className="field-input"
                  value={appearanceName}
                  onChange={(event) => setAppearanceName(event.target.value)}
                  placeholder="例如：小黑猫工作版"
                  disabled={saving}
                />
              </label>
              <label className="ui-field">
                <span className="ui-field__label">初始状态</span>
                <select
                  className="field-input"
                  value={family}
                  onChange={(event) => setFamily(event.target.value)}
                  disabled={saving}
                >
                  {FAMILIES.map((item) => (
                    <option key={item.family} value={item.family}>
                      {appearanceStateLabel(item.family)}
                    </option>
                  ))}
                </select>
              </label>
              <label className="ui-field">
                <span className="ui-field__label">描述</span>
                <textarea
                  className="field-input"
                  value={description}
                  onChange={(event) => setDescription(event.target.value)}
                  placeholder="可选，用来记录这个视频形象的来源或用途。"
                  rows={3}
                  disabled={saving}
                />
              </label>
            </div>
          </div>

          {error && (
            <div className="message-banner message-banner--error">
              <AlertCircle size={14} /> {error}
            </div>
          )}

          <div className="community-actions">
            <button className="btn-secondary" type="button" onClick={onClose} disabled={saving}>
              取消
            </button>
            <button className="btn-primary" type="button" onClick={handleCreate} disabled={!videoFile || saving}>
              {saving ? (
                <>
                  <Loader size={14} className="spin" /> 保存中…
                </>
              ) : (
                <>
                  <UploadCloud size={14} /> 创建形象
                </>
              )}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

function CodexImportModal({ loading, pets, error, importingId, onClose, onPick }) {
  const dialogRef = useDialogFocus(onClose, !!importingId);
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="从 Codex 导入形象" tabIndex={-1} className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <div>
            <h3 className="modal-title">从 Codex 导入形象</h3>
            <div className="modal-subtitle">从 ~/.codex/pets/ 读取已安装的桌宠</div>
          </div>
          <button
            className="icon-btn"
            onClick={onClose}
            disabled={!!importingId}
            aria-label="关闭"
          >
            <X size={16} />
          </button>
        </div>
        <div className="modal-body">
          {loading && (
            <div className="empty-state">
              <Loader size={20} className="spin" />
              <div className="muted small">正在读取 ~/.codex/pets/ …</div>
            </div>
          )}
          {!loading && error && (
            <div
              className="message-banner message-banner--error"
              style={{ whiteSpace: "pre-wrap" }}
            >
              <AlertCircle size={14} /> {error}
            </div>
          )}
          {!loading && !error && pets && pets.length === 0 && (
            <div className="empty-state">
              <div>
                <strong>未在 ~/.codex/pets/ 下找到可导入的宠物</strong>
              </div>
              <div className="muted small">先用 codex 生成一个宠物再回来导入。</div>
            </div>
          )}
          {!loading && !error && pets && pets.length > 0 && (
            <ul className="codex-pet-list">
              {pets.map((pet) => (
                <CodexPetRow
                  key={pet.id}
                  pet={pet}
                  importingId={importingId}
                  onPick={onPick}
                />
              ))}
            </ul>
          )}
        </div>
      </div>
    </div>
  );
}

function CodexPetRow({ pet, importingId, onPick, highlight }) {
  const busy = importingId === pet.id;
  const disabled = !!importingId && !busy;
  const modifiedAtText = formatCodexPetModifiedAt(pet.modifiedAt);
  const previewSrc = codexPetPreviewSrc(pet);
  return (
    <li className={`codex-pet-row${highlight ? " codex-pet-row--new" : ""}`}>
      <div className="codex-pet-preview" aria-hidden="true">
        {previewSrc ? (
          <img className="codex-pet-preview__image" src={previewSrc} alt="" />
        ) : (
          <span className="codex-pet-preview__empty" />
        )}
      </div>
      <div className="codex-pet-info">
        <div className="codex-pet-name">
          {pet.displayName}
          {highlight && <span className="codex-pet-tag">新</span>}
        </div>
        {pet.description && <div className="muted small">{pet.description}</div>}
        <div className="codex-pet-meta">
          <span>{pet.id}</span>
          {modifiedAtText && <span>更新 {modifiedAtText}</span>}
        </div>
      </div>
      <button
        className="btn-primary btn-sm"
        onClick={() => onPick(pet.id)}
        disabled={disabled || busy}
      >
        {busy ? (
          <>
            <Loader size={14} className="spin" /> 转换中…
          </>
        ) : (
          <>
            <Download size={14} /> 导入
          </>
        )}
      </button>
    </li>
  );
}

/**
 * Community-import flow.
 *
 * Step 1 — user opens the modal. We snapshot the pet IDs and modified times
 *          already present in `~/.codex/pets/` so we can diff later. We also
 *          probe ffmpeg up front (the actual import requires it).
 * Step 2 — user can paste a codex-pets.net URL / curl / CLI command for direct
 *          install+import, or open the community source in a browser.
 * Step 3 — for browser installs, the user returns and scans `~/.codex/pets/`.
 */
function CommunityImportModal({ importingId, importError, onClose, onImport }) {
  // Snapshot of codex pet IDs and mtimes at modal open; a later rescan treats
  // new IDs and newer mtimes as freshly installed community assets.
  const [baseline, setBaseline] = useState(null); // Map<string, number> | null
  const [baselineError, setBaselineError] = useState("");
  const [ffmpegOk, setFfmpegOk] = useState(true);

  const [scanning, setScanning] = useState(false);
  const [scanError, setScanError] = useState("");
  const [newPets, setNewPets] = useState(null); // CodexPetSummary[] | null
  const [allPets, setAllPets] = useState(null); // CodexPetSummary[] | null — fallback list
  const [directInput, setDirectInput] = useState("");
  const [directError, setDirectError] = useState("");
  const [directInstalling, setDirectInstalling] = useState(false);
  useExitProtection(directInstalling ? "形象正在导入" : directInput.trim() ? "形象导入信息尚未提交" : "");

  // Take baseline + ffmpeg check on mount.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const [ok, pets] = await Promise.all([
          checkFfmpegAvailable(),
          listCodexPets(),
        ]);
        if (cancelled) return;
        setFfmpegOk(!!ok);
        setBaseline(buildCodexPetSnapshot(pets));
      } catch (err) {
        if (cancelled) return;
        console.error(err);
        setBaselineError(err?.message || String(err));
        setBaseline(buildCodexPetSnapshot());
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const openSource = useCallback(async (url) => {
    try {
      await invoke("open_external_url", { url });
    } catch (err) {
      console.error(err);
      // fall back to window.open — works in pure-web dev, may be a no-op in
      // a Tauri webview but doesn't hurt to try.
      try {
        window.open(url, "_blank", "noopener,noreferrer");
      } catch (_) {
        /* noop */
      }
    }
  }, []);

  const handleScan = useCallback(async () => {
    if (!baseline) return;
    setScanning(true);
    setScanError("");
    try {
      const pets = (await listCodexPets({ force: true })) || [];
      setAllPets(sortCodexPetsByModifiedAt(pets));
      setNewPets(findUpdatedCodexPets(baseline, pets));
    } catch (err) {
      console.error(err);
      setScanError(err?.message || String(err));
    } finally {
      setScanning(false);
    }
  }, [baseline]);

  const directParsed = directInput.trim() ? parseCommunityPetImportInput(directInput) : null;

  const handleDirectImport = useCallback(async () => {
    const parsed = parseCommunityPetImportInput(directInput);
    if (!parsed.ok) {
      setDirectError(parsed.error);
      return;
    }
    if (!ffmpegOk) {
      setDirectError(MEDIA_IMPORT_UNAVAILABLE);
      return;
    }

    setDirectError("");
    setScanError("");
    setDirectInstalling(true);
    try {
      await installCodexCommunityPet(parsed.petId);
      const result = await onImport(parsed.petId);
      if (result?.ok === false) {
        setDirectError(result.error || "安装已完成，但导入到 Pet Manager 失败。");
      }
    } catch (err) {
      console.error(err);
      setDirectError(err?.message || String(err));
    } finally {
      setDirectInstalling(false);
    }
  }, [directInput, ffmpegOk, onImport]);

  const initialLoading = baseline === null;
  const showResults = newPets !== null;

  const dialogRef = useDialogFocus(onClose, !!importingId);
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="从 Codex 社区导入形象" tabIndex={-1} className="modal-card modal-card--wide" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <div>
            <h3 className="modal-title">从 Codex 社区导入形象</h3>
            <div className="modal-subtitle">
              先去社区选择形象，再按一种方式导入。
            </div>
          </div>
          <button
            className="icon-btn"
            onClick={onClose}
            disabled={!!importingId}
            aria-label="关闭"
          >
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {initialLoading ? (
            <div className="empty-state">
              <Loader size={20} className="spin" />
              <div className="muted small">正在准备……</div>
            </div>
          ) : (
            <>
              {!ffmpegOk && (
                <div
                  className="message-banner message-banner--error"
                  style={{ whiteSpace: "pre-wrap", marginTop: 0 }}
                >
                  <AlertCircle size={14} /> {MEDIA_IMPORT_UNAVAILABLE}
                </div>
              )}
              {baselineError && (
                <div className="message-banner message-banner--error" style={{ marginTop: 0 }}>
                  <AlertCircle size={14} /> 读取本地 Codex pets 失败：{baselineError}
                </div>
              )}

              {!showResults && (
                <>
                  <section className="community-source-intro">
                    <div className="community-source-intro__copy">
                      <div className="community-direct__head">
                        <Globe size={16} />
                        <span>先打开社区网站</span>
                      </div>
                      <div className="community-step-desc">
                        在社区里挑选形象，然后使用下方任意一种方式导入到 Pet Manager。
                      </div>
                    </div>
                    <div className="community-source-list">
                      {COMMUNITY_SOURCES.map((src) => (
                        <button
                          key={src.id}
                          type="button"
                          data-card-surface="" className="community-source"
                          onClick={() => openSource(src.url)}
                        >
                          <div className="community-source__icon">
                            <Globe size={18} />
                          </div>
                          <div className="community-source__body">
                            <div className="community-source__title">{src.name}</div>
                            <div className="community-source__url">{src.url}</div>
                          </div>
                          <div className="community-source__cta">
                            <ExternalLink size={14} />
                            <span>打开</span>
                          </div>
                        </button>
                      ))}
                    </div>
                  </section>

                  <div className="community-methods">
                    <section className="community-method">
                      <div className="community-method__head">
                        <span className="community-method__label">方式一</span>
                        <span>社区安装后扫描</span>
                      </div>
                      <div className="community-step-desc">
                        在社区点击 “Install in Codex” 完成安装，回到这里扫描新增形象。
                      </div>
                      <div className="community-actions community-actions--inline">
                        <button
                          type="button"
                          className="btn-primary"
                          onClick={handleScan}
                          disabled={scanning || !!importingId}
                        >
                          {scanning ? (
                            <>
                              <Loader size={14} className="spin" /> 扫描中…
                            </>
                          ) : (
                            <>
                              <CheckCircle2 size={14} /> 扫描最新形象
                            </>
                          )}
                        </button>
                      </div>
                    </section>

                    <section className="community-method community-direct">
                      <div className="community-method__head">
                        <span className="community-method__label">方式二</span>
                        <span>粘贴链接或命令导入</span>
                      </div>
                      <div className="community-step-desc">
                        支持社区页面链接、curl 安装命令或
                        <code>npx codex-pets add sakura-jk</code>。
                      </div>
                      <textarea
                        className="community-import-input"
                        value={directInput}
                        onChange={(event) => {
                          setDirectInput(event.target.value);
                          setDirectError("");
                        }}
                        placeholder={
                          "https://codex-pets.net/pets/sakura-jk\ncurl -fsSL https://codex-pets.net/install/sakura-jk | sh\nnpx codex-pets add sakura-jk"
                        }
                        rows={3}
                        spellCheck={false}
                      />
                      {directParsed?.ok && (
                        <div className="community-direct-status">
                          将安装并导入：<strong>{directParsed.petId}</strong>
                        </div>
                      )}
                      {(directError || importError) && (
                        <div className="message-banner message-banner--error community-inline-error">
                          <AlertCircle size={14} /> {directError || importError}
                        </div>
                      )}
                      <div className="community-actions community-actions--inline">
                        <button
                          type="button"
                          className="btn-primary"
                          onClick={handleDirectImport}
                          disabled={!directInput.trim() || directInstalling || !!importingId}
                        >
                          {directInstalling || importingId ? (
                            <>
                              <Loader size={14} className="spin" /> 安装并导入中…
                            </>
                          ) : (
                            <>
                              <Download size={14} /> 安装并导入
                            </>
                          )}
                        </button>
                      </div>
                    </section>
                  </div>

                  <div className="community-actions">
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={onClose}
                      disabled={!!importingId}
                    >
                      取消
                    </button>
                  </div>
                </>
              )}

              {showResults && (
                <>
                  {scanError && (
                    <div
                      className="message-banner message-banner--error"
                      style={{ marginTop: 0 }}
                    >
                      <AlertCircle size={14} /> 扫描失败：{scanError}
                    </div>
                  )}

                  {importError && (
                    <div
                      className="message-banner message-banner--error"
                      style={{ marginTop: 0 }}
                    >
                      <AlertCircle size={14} /> 导入失败：{importError}
                    </div>
                  )}

                  {newPets.length > 0 ? (
                    <>
                      <div className="community-result-head">
                        <CheckCircle2 size={16} className="community-result-head__icon" />
                        <div>
                          <div className="community-result-title">
                            检测到 {newPets.length} 个新增或更新的形象
                          </div>
                          <div className="muted small">
                            选择一个导入到 Pet Manager，导入过程会在本地用 ffmpeg
                            将精灵图转换为视频。
                          </div>
                        </div>
                      </div>
                      <ul className="codex-pet-list">
                        {newPets.map((pet) => (
                          <CodexPetRow
                            key={pet.id}
                            pet={pet}
                            importingId={importingId}
                            onPick={onImport}
                            highlight
                          />
                        ))}
                      </ul>
                    </>
                  ) : (
                    <div className="empty-state">
                      <div>
                        <strong>没有检测到新的形象</strong>
                      </div>
                        <div className="muted small">
                        请确认已经通过社区安装入口或 npx 命令完成安装。如果只是复制了链接或命令，
                        可以返回上一步粘贴导入。
                      </div>
                    </div>
                  )}

                  {allPets && allPets.length > 0 && newPets.length === 0 && (
                    <details className="community-fallback">
                      <summary>查看本机所有 Codex pets ({allPets.length})</summary>
                      <ul className="codex-pet-list" style={{ marginTop: 10 }}>
                        {allPets.map((pet) => (
                          <CodexPetRow
                            key={pet.id}
                            pet={pet}
                            importingId={importingId}
                            onPick={onImport}
                          />
                        ))}
                      </ul>
                    </details>
                  )}

                  <div className="community-actions">
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => {
                        setNewPets(null);
                        setAllPets(null);
                        setScanError("");
                      }}
                      disabled={!!importingId || scanning}
                    >
                      返回
                    </button>
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={handleScan}
                      disabled={scanning || !!importingId}
                    >
                      {scanning ? (
                        <>
                          <Loader size={14} className="spin" /> 扫描中…
                        </>
                      ) : (
                        <>
                          <RefreshCw size={14} /> 重新扫描
                        </>
                      )}
                    </button>
                  </div>
                </>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}

function confirmAccount(issue) {
  return window.confirm(issue + "\n请先核对原服务账号。确认将旧任务、参考图和后续请求交给当前账号继续处理吗？检查和生成可能产生费用。");
}

function confirmUnknownFrames(count) {
  return window.confirm(`补交 ${count} 个结果未知的首帧？原请求可能已计费。每个动作将补交一次图片请求，并按原流程检查及生成未完成的视频。相关费用由服务商收取。`);
}

function GenerationHistory({ refresh, status, completionEpoch, onOpenDetail }) {
  const [rows, setRows] = useState([]);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    let alive = true;
    setError("");
    void listGenerationHistory().then(history => {
      if (alive) setRows(history);
    }).catch(err => {
      if (!alive) return;
      setRows([]);
      setError(err?.message || "读取生成历史失败");
    });
    return () => { alive = false; };
  }, [refresh, status, completionEpoch, attempt]);

  const notice = error && (
    <div role="alert" className="message-banner message-banner--error">
      {error}
      <button type="button" className="btn-secondary btn-sm" onClick={() => setAttempt(n => n + 1)}>重新读取</button>
    </div>
  );
  if (!rows.length) return notice || null;

  return (
    <details className="region-card appearance-history" onToggle={event => setOpen(event.currentTarget.open)}>
      <summary>生成历史（{rows.length}）</summary>
      {open && <div className="appearance-history__body">
        <p className="muted small">旧任务已保留。恢复时会复用已有成果，补做检查和生成新内容可能产生费用。提交结果未知的视频不会重复提交。</p>
        {notice}
        {rows.map(row => <div key={row.key} className="appearance-history__row">
          <span>{row.appearanceName || "未命名形象"} · {row.createdAt ? new Date(row.createdAt).toLocaleString("zh-CN", { dateStyle: "medium", timeStyle: "short" }) : "时间未知"} · {row.label} · 已保存 {row.completed}/{row.total} 段 · {String(row.id || row.key).slice(0, 8)}</span>
          {row.manualNotice && !hasMotionRecovery(row) && <span className="muted small">{row.manualNotice}</span>}
          {!row.dismissed && !row.finished && <GenerationRecoveryActions job={row} recordKey={row.key} history disabled={status === "running"} onError={setError}/>}
          {row.manualNotice && row.appearanceId && <button type="button" onClick={() => onOpenDetail?.(row.appearanceId)}>查看形象</button>}
        </div>)}
      </div>}
    </details>
  );
}

function hasMotionRecovery(job) {
  return job?.motionResume === true || job?.motionRepairs?.length > 0;
}

function GenerationRecoveryActions({ job, recordKey = "current", history = false, disabled = false, onError }) {
  const expectedId = job?.sessionId || job?.id;
  const resume = options => {
    onError("");
    void resumeGenerationTask(recordKey, { expectedId, confirmAccount, ...options }).catch(error => onError(error.message));
  };
  if (job?.conflictFamily) {
    const family = job.conflictFamily;
    const label = appearanceStateLabel(family) || family;
    return <>
      <span className="muted small">“{label}”已有新视频。两个版本都已保留，选择后只处理本地素材。</span>
      <button type="button" className="btn-primary btn-sm" disabled={disabled}
        onClick={() => resume({ conflictChoice: { family, useGenerated: false } })}>保留当前视频</button>
      <button type="button" className="btn-secondary btn-sm" disabled={disabled}
        onClick={() => resume({ conflictChoice: { family, useGenerated: true,
          confirm: () => window.confirm(`用已生成的视频替换“${label}”当前的本地视频？不会重新生成或发送到设备。`) } })}>使用生成结果</button>
    </>;
  }
  if (job?.conversionPending) {
    return <button type="button" className="btn-primary btn-sm" disabled={disabled}
      onClick={() => resume({})}>重新准备设备格式</button>;
  }
  if (job?.localWriteback) {
    return <button type="button" className="btn-primary btn-sm" disabled={disabled}
      onClick={() => resume({})}>保存已生成的视频到本地</button>;
  }
  if (job?.providerNotice) return <span className="muted small">{job.providerNotice}</span>;
  const count = job?.motionRepairs?.length;
  if (count) {
    if (disabled) return null;
    const repair = <button type="button" className="btn-primary btn-sm" disabled={!expectedId} onClick={() => {
        const expectedMotionFamilies = [...job.motionRepairs];
        const names = expectedMotionFamilies.map(appearanceStateLabel).join("、");
        if (!window.confirm(`付费重做 ${count} 个未通过检查的动作？\n${names}\n\n仅为这 ${count} 个动作各提交 1 段新视频并重新检查，已通过的片段会复用。试片通过后，将继续生成尚未提交的动作。视频和检查按服务商计费。`)) return;
        resume({ repairMotion: true, expectedMotionFamilies });
      }}>重做 {count} 个未通过的动作（付费）</button>;
    if (!job.resumeOtherActions) return repair;
    return <>
      {repair}
      <button type="button" className="btn-secondary btn-sm" disabled={!expectedId}
        onClick={() => resume({ confirmUnknownFrames })}>继续其他动作</button>
      <span className="muted small">继续其他动作会复用已通过的片段和已提交的请求，不重做这 {count} 个未通过的动画。新增检查和生成按服务商计费。</span>
    </>;
  }
  const canResume = job?.motionResume || !job?.manualNotice || job?.unknownFrames?.length > 0;
  return <>
    {canResume && <button type="button" className={history ? "btn-secondary btn-sm" : "btn-primary btn-sm"}
      disabled={disabled} onClick={() => resume({ confirmUnknownFrames })}>{history ? "恢复此任务" : "恢复已有任务"}</button>}
    {job?.motionResume
      ? <span className="muted small">恢复后将按新规则复核已有结果。起势相似时可用已通过检查的参考图继续生成，每段动画都会抽帧检查。复核和新生成的内容按服务商计费。</span>
      : <>
          {!history && canResume && <span className="muted small">复用已有成果，必要时补做检查或提示词，再继续未提交动作，会产生相应费用。</span>}
          <RedrawFramesButton job={job} recordKey={recordKey} disabled={disabled} onError={onError}/>
        </>}
  </>;
}

function RedrawFramesButton({ job, recordKey = "current", disabled = false, onError }) {
  const count = job?.rejectedFrames?.length;
  if (!count) return null;
  return <button type="button" className="btn-secondary btn-sm" disabled={disabled} onClick={() => {
    if (!window.confirm(`重新生成 ${count} 个未通过的首帧？每个动作重画一次，通过检查后继续生成视频。图片、检查和视频按服务商计费。`)) return;
    onError("");
    void resumeGenerationTask(recordKey, { regenerateRejected: true, confirmAccount, expectedId: job.sessionId }).catch(error => onError(error.message));
  }}>重做 {count} 个未通过的首帧</button>;
}

/**
 * Live progress card for the background generation task. Reads from the global
 * generation-task subscription (handed in via props from the gallery), shows
 * per-family stage, and lets the user open the partially-saved appearance or
 * abort the run.
 */
export function RunningTaskCard({ task, onAbort, onDismiss, onOpenDetail, onConfirm = confirmGenerationStage }) {
  const [resumeError, setResumeError] = useState("");
  const progress = task?.progress;
  const { done, total, summary, active, failed, skipped, deferred, warnings } = generationProgress(task);
  const partialId = task?.appearanceId;
  const isRunning = task?.status === "running";
  const isCompleted = task?.status === "completed";
  const isPaused = task?.status === "paused";
  const referenceBlocked = Boolean(progress?.referenceImageError);
  const stageMessage = progress?.motionRepairs?.length
    ? `${progress.motionRepairs.length} 个动作未通过检查。已有结果已保留，确认付费后才会重做。`
    : progress?.message;
  const title = isRunning
    ? `${task.awaiting ? "等待确认" : "正在生成"}「${task?.appearanceName || "未命名形象"}」`
    : isPaused
      ? `「${task?.appearanceName || "未命名形象"}」${task.recoveryLabel || "任务尚未完成"}`
    : isCompleted
      ? `「${task?.appearanceName || "未命名形象"}」${referenceBlocked || task.resumable ? "部分生成完成" : "生成完成"}`
      : `「${task?.appearanceName || "未命名形象"}」${partialId ? "部分已保存，后续未完成" : "生成失败"}`;

  return (
    <div className="running-task-card">
      <div className="running-task-card__head">
        {isRunning ? (
          task.awaiting ? <CheckCircle2 size={16} /> : <Loader size={16} className="spin" />
        ) : isCompleted ? (
          <CheckCircle2 size={16} />
        ) : (
          <AlertCircle size={16} />
        )}
        <div className="running-task-card__title">{title}</div>
        {total > 0 && <span className="muted small">
          {isRunning && !done && !failed.length ? `共 ${total} 个动作` : `${isRunning ? "已完成" : "已保存"} ${done}/${total}`}
        </span>}
        {!isRunning && (
          <button className="icon-btn" type="button" onClick={onDismiss} aria-label="关闭生成提示">
            <X size={14} />
          </button>
        )}
      </div>
      {total > 0 && done > 0 && (
        <div className="running-task-card__bar" role="progressbar" aria-label="已完成动作"
          aria-valuenow={done} aria-valuemin={0} aria-valuemax={total}>
          <div className="running-task-card__bar-fill" style={{ width: `${100 * done / total}%` }} />
        </div>
      )}
      {summary && <TaskActivity summary={summary} active={active} startedAt={task.startedAt} />}
      {!isRunning && <div className="muted small running-task-card__sub">
        {task?.status === "failed"
          ? task.error || stageMessage || "生成失败，请检查设置后重试。"
          : stageMessage || (isCompleted ? "形象已保存到本地形象库。" : "任务已暂停。")}
      </div>}
      {warnings.length > 0 && <div className="small">动作有轻微偏差，已保留「{warnings.join("」、「")}」</div>}
      {deferred.length > 0 && <div className="small">待恢复查询 {deferred.length} 个 · {deferred.join("、")}</div>}
      {failed.length > 0 && <div className="small">失败 {failed.length} 个 · {failed.join("、")}</div>}
      {skipped.length > 0 && <div className="muted small">已跳过 {skipped.length} 个 · {skipped.join("、")}</div>}
      <div className="running-task-card__actions">
        {task.awaiting && (
          <div style={{ width: "100%", display: "grid", gap: 12 }}>
            <strong>{task.awaiting.kind === "reference" ? "确认宠物参考图" : "确认试生成动画"}</strong>
            {task.awaiting.kind === "reference"
              ? <img src={task.awaiting.url} alt="处理后的宠物参考图" style={{ width: 320, maxWidth: "100%", borderRadius: 12, background: "black" }} />
              : <video src={task.awaiting.url} controls loop muted playsInline style={{ width: 320, maxWidth: "100%", borderRadius: 12, background: "black" }} />}
            <p>{task.awaiting.message}</p>
            <button className="btn-primary" onClick={onConfirm}>
              {task.awaiting.kind === "reference" ? "参考图正确，生成一段试片" : "试片满意，生成剩余动作"}
            </button>
            <span className="muted small">点击确认后将提交新的生成请求，可能产生费用。取消可保留已有结果。</span>
          </div>
        )}
        {!isRunning && (task.resumable || hasMotionRecovery(progress)) &&
          <GenerationRecoveryActions job={progress} onError={setResumeError}/>}
        {resumeError && <span role="alert">{resumeError}</span>}
        {!isRunning && task.resumable && <button className="btn-ghost btn-sm" onClick={() => {
          if (window.confirm("放弃继续此任务？已保存的形象保留；云端已提交任务不会取消，也不会自动重新生成。")) {
            void dismissGenerationSession().catch(error => setResumeError(error.message));
          }
        }}>放弃继续此任务</button>}
        {partialId && (
          <button className="btn-secondary btn-sm" onClick={() => onOpenDetail?.(partialId)}>
            <CheckCircle size={14} /> 查看已生成部分
          </button>
        )}
        {isRunning ? (
          <button className="btn-ghost btn-sm" onClick={onAbort}>
            <X size={14} /> 取消生成
          </button>
        ) : (
          <button className="btn-secondary btn-sm" onClick={onDismiss}>
            <X size={14} /> 关闭提示
          </button>
        )}
      </div>
      {!isRunning && <GenerationDiagnostics since={task?.startedAt || 0} />}
      {isRunning && (
        <div className="muted small running-task-card__hint">
          {task.automatic
            ? "可切换页面，请保持客户端运行。重启后可恢复已提交的任务。"
            : "可切换页面，参考图和试片需要手动确认。关闭客户端不会取消已提交的云端任务。"}
        </div>
      )}
    </div>
  );
}

// One clock for the visible card only. Ticks never trigger provider requests
// or rerender the gallery, and elapsed time catches up after the page is hidden.
function TaskActivity({ summary, active, startedAt }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    let timer;
    const tick = () => setNow(Date.now());
    const update = () => {
      clearInterval(timer);
      if (document.hidden) return;
      tick();
      timer = setInterval(tick, 1000);
    };
    update();
    document.addEventListener("visibilitychange", update);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);
  const elapsed = (start, fallback) => {
    const ms = Number.isFinite(start) && start > 0 ? now - start : fallback;
    return formatDuration(Math.floor(ms / 1000));
  };
  const duration = elapsed(startedAt);
  return <>
    <div className="small running-task-card__sub">
      <span role="status">{summary}</span>
      {duration && <span className="muted">本次已用 {duration}</span>}
    </div>
    {active.length > 0 && <ul className="small running-task-card__active" aria-label="正在处理的动作">
      {active.map(action => (
        <li key={action.id}>
          <strong>{action.trial && "试片 · "}{action.name}</strong>
          <span title={action.queries}>{action.stage}</span>
          <span className="muted" title="本次动作已用时间">{elapsed(action.startedAt, action.elapsedMs)}</span>
        </li>
      ))}
    </ul>}
  </>;
}

const previewObservers = new Map();
let galleryObserver;

function observeGalleryPreview(element, setNear) {
  if (typeof IntersectionObserver !== "function") {
    setNear(true);
    return;
  }
  galleryObserver ??= new IntersectionObserver(entries => {
    for (const entry of entries) previewObservers.get(entry.target)?.(entry.isIntersecting);
  }, { rootMargin: "200px 0px" });
  previewObservers.set(element, setNear);
  galleryObserver.observe(element);
  return () => {
    previewObservers.delete(element);
    galleryObserver.unobserve(element);
    if (!previewObservers.size) {
      galleryObserver.disconnect();
      galleryObserver = null;
    }
  };
}

function AppearanceCard({
  row,
  ttsSettings,
  isActive,
  onOpenDetail,
  onRequestDelete,
  deleteDisabled,
  onOpenPersona,
  onPublish,
}) {
  const [previewActive, setPreviewActive] = useState(false);
  const [nearViewport, setNearViewport] = useState(false);
  const cardRef = useRef(null);
  useEffect(() => observeGalleryPreview(cardRef.current, setNearViewport), []);
  const okCount = row.families?.filter?.((f) => f.ok).length || 0;
  const totalCount = row.families?.length || 0;
  const isCodex = row.type === "codex-import";
  const isBuiltin = row.type === "builtin";
  const previewMedia = resolveGalleryPreviewMedia(row);

  return (
    <article
      ref={cardRef}
      className={"appearance-card appearance-card--clickable" + (isActive ? " appearance-card--active is-active" : "")}
      onPointerEnter={() => setPreviewActive(true)}
      onPointerLeave={() => setPreviewActive(false)}
      onFocusCapture={() => setPreviewActive(true)}
      onBlurCapture={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setPreviewActive(false);
      }}
    >
      <div
        data-card-surface="" className={"appearance-channel-preview appearance-card-preview" + (isCodex ? " appearance-card-preview--codex" : "")}
        role="button"
        aria-label={`查看${row.name}的形象详情`}
        tabIndex={0}
        onClick={() => onOpenDetail?.(row.id)}
        onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onOpenDetail?.(row.id); } }}
      >
        {(nearViewport || previewActive) && <AppearancePreview
          media={previewMedia}
          className="appearance-channel-preview__media"
          emptyClassName="appearance-channel-preview__empty"
          playing={previewMedia.kind === "video" && (isActive || previewActive)}
        />}
        {isActive && (
          <span className="appearance-card__badge appearance-card__badge--active">
            <CheckCircle2 size={12} /> 使用中
          </span>
        )}
      </div>
      <div className="appearance-card-body">
        <div
          data-card-surface="" className="appearance-card-main"
          role="button"
          tabIndex={0}
          onClick={() => onOpenDetail?.(row.id)}
          onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onOpenDetail?.(row.id); } }}
        >
          <div className="appearance-card-heading">
            <h4 title={row.name}>{row.name}</h4>
            <div className="appearance-card-tags">
              <span className="appearance-thumb__badge">
                {isBuiltin ? "内置" : isCodex ? "Codex" : "自定义"}
              </span>
            </div>
          </div>
          <p>{row.communityId ? row.description : row.description || (row.provider + " / " + (row.model || "未知模型"))}</p>
          <div className="muted small">
            {okCount}/{totalCount} 个动画可用 · {new Date(row.created_at).toLocaleString("zh-CN", { dateStyle: "medium", timeStyle: "short" })}
          </div>
          <div
            className={"appearance-card__persona" + (row.personaVoice?.configured ? "" : " appearance-card__persona--missing")}
            title={row.personaVoice?.configured ? "实时对话使用的人设与音色" : "还没有设置人设与声音"}
          >
            <Mic size={12} /> {personaSummaryLabel(row.personaVoice, ttsSettings)}
          </div>
        </div>
        <div className="appearance-card-actions local-pet-actions">
          <button
            type="button"
            className="btn-secondary btn-sm persona-voice-btn"
            aria-label={`人设与声音 ${row.name}`}
            onClick={() => onOpenPersona?.(row)}
          >
            <Mic size={14} /> 人设与声音
          </button>
          {!isBuiltin && !row.communityId && (
            <button
              type="button"
              className="btn-secondary btn-sm local-pet-share"
              onClick={() => onPublish(row)}
            >
              <UploadCloud size={14} /> 发布到社区
            </button>
          )}
          {!isBuiltin && (
            <button
              type="button"
              className="btn-ghost btn-sm danger"
              disabled={deleteDisabled}
              title={deleteDisabled ? "核对设备当前形象后可删除" : "删除形象"} aria-label={`删除形象 ${row.name}`}
              onClick={() => onRequestDelete?.(row)}
            >
              <Trash2 size={15} />
            </button>
          )}
        </div>
      </div>
    </article>
  );
}

function AppearanceDeleteModal({
  appearance,
  activeOnDevice,
  canResetActiveDevice,
  pending,
  error,
  onClose,
  onConfirm,
}) {
  const dialogRef = useRef(null);
  const cancelRef = useRef(null);

  useEffect(() => {
    cancelRef.current?.focus();
    const handleKeyDown = (event) => {
      if (event.key === "Escape" && !pending) {
        event.preventDefault();
        onClose?.();
        return;
      }
      if (event.key !== "Tab") return;
      const focusable = Array.from(
        dialogRef.current?.querySelectorAll(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ) || [],
      );
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [onClose, pending]);

  const deviceActionDisabled = pending || !activeOnDevice || !canResetActiveDevice;
  const bothActionDisabled = pending || (activeOnDevice && !canResetActiveDevice);

  return (
    <div className="component-replace-modal" role="presentation">
      <section
        ref={dialogRef}
        className="component-action-confirm appearance-delete-confirm"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="appearance-delete-confirm-title"
        aria-describedby="appearance-delete-confirm-description"
      >
        <span>选择删除范围</span>
        <h2 id="appearance-delete-confirm-title">删除“{appearance.name}”？</h2>
        <p id="appearance-delete-confirm-description">
          {activeOnDevice
            ? canResetActiveDevice
              ? "该形象正在设备上使用。设备端删除会先等待设备确认切回内置默认形象，PC 本地源是否保留由你选择。"
              : "该形象正在设备上使用。请先通过 USB 或已信任的 Wi-Fi 连接当前设备，避免 PC 与设备状态失配。"
            : "该形象当前未同步到设备；可以清理 PC 本地源，但“仅删除设备端”不可用。"}
        </p>
        {error && (
          <p className="component-action-confirm__error" role="alert">{error}</p>
        )}
        <div>
          <button
            ref={cancelRef}
            className="btn-secondary"
            type="button"
            onClick={onClose}
            disabled={pending}
          >
            取消
          </button>
          <button
            className="btn-secondary danger"
            type="button"
            onClick={() => onConfirm?.("device-only")}
            disabled={deviceActionDisabled}
            title={!activeOnDevice ? "当前设备未使用该形象" : !canResetActiveDevice ? "请先通过 USB 或已信任的 Wi-Fi 连接当前设备" : undefined}
          >
            <Unplug size={15} />
            {pending ? "处理中…" : "仅删除设备端"}
          </button>
          <button
            className="btn-ghost danger"
            type="button"
            onClick={() => onConfirm?.("pc-and-device")}
            disabled={bothActionDisabled}
          >
            <Trash2 size={15} />
            {pending ? "处理中…" : "PC 和设备都删除"}
          </button>
        </div>
      </section>
    </div>
  );
}
