/**
 * [Input] Appearance gallery source and shared stylesheet.
 * [Output] Node test coverage for live trial and batch progress, motion recovery consent, gallery-only creation/import/detail management,
 *          the source chooser behind 新建自定义形象, video drafts and save protection,
 *          filled card preview media, full Codex import previews, conditional generation history and gallery spacing,
 *          first-visit onboarding, and removal of desktop-pet assignment
 *          controls from the gallery, plus device-aware custom-appearance deletion.
 * [Pos] test node in pc/src
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { runInNewContext } from "node:vm";
import { transformSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { appearanceStateLabel } from "./lib/appearance-state-label.js";
import { generationProgress } from "./lib/generation-progress.js";
import { formatDuration } from "./lib/appearance-transfer-progress.js";

const srcDir = dirname(fileURLToPath(import.meta.url));

function readSource(fileName) {
  return readFileSync(join(srcDir, fileName), "utf8");
}

test("motion recovery confirms only the displayed families and never offers duplicate first-frame generation", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const helpers = gallery.slice(gallery.indexOf("function confirmAccount("), gallery.indexOf("export function RunningTaskCard("));
  const calls = [], prompts = [];
  let consent = false;
  const render = runInNewContext(transformSync(helpers, {loader: "jsx"}).code + "\nGenerationRecoveryActions", {
    React, appearanceStateLabel,
    window: {confirm(message) { prompts.push(message); return consent; }},
    resumeGenerationTask: async (key, options) => calls.push({key, options}),
  });
  const job = {sessionId: "original", rejectedFrames: ["done"], manualNotice: "old", motionRepairs: ["done", "idle.playing"]};
  const props = {job, onError: message => assert.equal(message, "")};
  assert.equal(render({...props, disabled: true}), null);
  for (const history of [false, true]) {
    const key = history ? "archive:original" : "current";
    const view = render(history ? {...props, history, recordKey: key} : props);
    const html = renderToStaticMarkup(view);
    assert.match(html, /重做 2 个未通过的动作（付费）/);
    assert.doesNotMatch(html, /恢复|首帧/);
    consent = false;
    view.props.onClick();
    assert.equal(calls.length, 0);
    assert.match(prompts.at(-1), /任务完成、玩耍[^]*各提交 1 段新视频[^]*试片通过后[^]*按服务商计费/);
    consent = true;
    view.props.onClick();
    assert.equal(calls.length, 1);
    const call = calls.pop();
    assert.equal(call.key, key);
    assert.equal(call.options.expectedId, job.sessionId);
    assert.equal(call.options.repairMotion, true);
    assert.deepEqual([...call.options.expectedMotionFamilies], job.motionRepairs);
    assert.notEqual(call.options.expectedMotionFamilies, job.motionRepairs);
    assert.equal(call.options.regenerateRejected, undefined);
    const other = render({...props, history, recordKey: key, job: {...job, resumeOtherActions: true, unknownFrames: ["error"]}});
    const mixed = renderToStaticMarkup(other);
    assert.match(mixed, /重做 2 个未通过的动作（付费）[^]*继续其他动作[^]*不重做这 2 个未通过的动画/);
    const continueButton = React.Children.toArray(other.props.children).find(child => child.props.children === "继续其他动作");
    continueButton.props.onClick();
    const ordinary = calls.pop();
    assert.equal(ordinary.key, key);
    assert.equal(ordinary.options.expectedId, job.sessionId);
    assert.equal(ordinary.options.repairMotion, undefined);
    consent = false;
    assert.equal(ordinary.options.confirmUnknownFrames(1), false);
    assert.match(prompts.at(-1), /补交 1 个结果未知的首帧/);
    const recheck = render({...props, history, job: {...job, motionRepairs: [], motionResume: true}});
    const recheckHtml = renderToStaticMarkup(recheck);
    assert.match(recheckHtml, history ? /恢复此任务/ : /恢复已有任务/);
    assert.match(recheckHtml, /复核已有结果[^]*按服务商计费/);
    assert.doesNotMatch(recheckHtml, /重做/);
  }
  const legacy = renderToStaticMarkup(render({...props, job: {...job, motionRepairs: []}}));
  assert.match(legacy, /重做 1 个未通过的首帧/);
});

function extractCssRule(css, selector) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const match = css.match(new RegExp(`${escaped}\\s*\\{(?<body>[^}]+)\\}`));
  assert.ok(match, `Expected to find ${selector} CSS rule`);
  return match.groups.body;
}

test("generation history takes no space without records and only expands real tasks", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const source = gallery.slice(gallery.indexOf("function GenerationHistory("), gallery.indexOf("function hasMotionRecovery("));
  const code = transformSync(source, { loader: "jsx" }).code + "\nGenerationHistory";
  function render(rows, { error = "", open = false } = {}) {
    const History = runInNewContext(code, {
      React, useEffect() {},
      useState(initial) {
        const value = Array.isArray(initial) ? rows : initial === "" ? error : initial === false ? open : initial;
        return [value, () => {}];
      },
    });
    return renderToStaticMarkup(React.createElement(History));
  }
  assert.equal(render([]), "");
  const failed = render([], { error: "读取失败" });
  assert.match(failed, /role="alert".*读取失败.*重新读取/);
  assert.doesNotMatch(failed, /<details/);
  const records = [{ key: "archive:example", appearanceName: "示例形象", finished: true }];
  const collapsed = render(records);
  assert.match(collapsed, /<summary>生成历史（1）<\/summary>/);
  assert.doesNotMatch(collapsed, /示例形象|旧任务已保留/);
  assert.match(render(records, { open: true }), /旧任务已保留.*示例形象/);
  assert.equal(render([], { open: true }), "");
  const css = readSource("appearance-community.css");
  assert.match(extractCssRule(css, '.page-shell__body:has(> .appearance-toolbar[data-gallery-tab="local"])'), /row-gap: 12px/);
  assert.match(extractCssRule(css, ".appearance-history > summary"), /padding: 11px 16px/);
});

test("gallery renders inside PageShell with refresh plus a four-source creation chooser", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");
  const actions = extractCssRule(css, ".appearance-gallery-actions");

  assert.match(gallery, /import PageShell from "\.\/shell\/PageShell\.jsx"/);
  assert.match(gallery, /<PageShell\b[\s\S]*title="形象画廊"/);
  assert.match(gallery, /actions=\{\[refreshButton, addAppearanceActions\]\}/);
  assert.match(gallery, /className="appearance-gallery-actions"/);
  assert.match(gallery, /const \[creationModalOpen, setCreationModalOpen\] = useState\(false\);/);
  assert.match(gallery, /onClick=\{\(\) => setCreationModalOpen\(true\)\}/);
  assert.match(gallery, /<CreationSourceModal\b/);
  assert.match(gallery, /onAiGenerate=\{handleAiGenerateSource\}/);
  assert.match(gallery, /onVideoUpload=\{handleVideoUploadSource\}/);
  assert.match(gallery, /onCodexImport=\{handleCodexImportSource\}/);
  assert.match(gallery, /onCommunityImport=\{handleCommunityImportSource\}/);
  assert.match(gallery, /图片AI生成/);
  assert.match(gallery, /自定义上传视频/);
  assert.match(gallery, /Codex 导入/);
  assert.match(gallery, /从 Codex 社区导入/);
  assert.match(css, /\.creation-source-grid\s*\{/);
  assert.match(css, /\.creation-source-card\s*\{/);
  assert.doesNotMatch(gallery, /function SplitButton\(/);
  assert.doesNotMatch(gallery, /split-button__/);
  assert.match(actions, /display:\s*inline-flex;/);
  assert.match(actions, /flex-wrap:\s*wrap;/);
});

test("gallery exposes a first-visit custom-appearance guide that can be reopened", () => {
  const gallery = readSource("AppearanceGallery.jsx");

  assert.match(gallery, /usePageOnboarding\(ONBOARDING_PAGE_IDS\.APPEARANCE_GALLERY\)/);
  assert.match(gallery, /help=\{onboarding\.show\}/);
  assert.match(gallery, /<PageOnboardingModal/);
  assert.match(gallery, /title="创建并使用自定义形象，只要三步"/);
  assert.match(gallery, /选择来源/);
  assert.match(gallery, /预览并完善/);
  assert.match(gallery, /应用到设备/);
  assert.match(gallery, /label: "选择创建方式"/);
  assert.match(gallery, /setCreationModalOpen\(true\)/);
});

test("gallery can create a custom appearance from an uploaded MP4 state video", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");

  assert.match(gallery, /saveUploadedVideoAppearance/);
  assert.match(gallery, /import \{ FAMILIES \} from "\.\/lib\/avatar-pipeline\/families\.js";/);
  assert.match(gallery, /const \[videoUploadModalOpen, setVideoUploadModalOpen\] = useState\(false\);/);
  assert.match(gallery, /function VideoUploadModal\(/);
  assert.match(gallery, /accept="video\/mp4,\.mp4"/);
  assert.match(gallery, /readFileAsBytes\(videoFile\)/);
  assert.match(gallery, /saveUploadedVideoAppearance\(\{[\s\S]*appearanceName:[\s\S]*family:[\s\S]*videoBytes:/);
  // 2026-09-18: a new upload first forces 人设与声音, then opens the detail page
  assert.match(gallery, /afterSave: \(\) => onOpenDetail\?\.\(createdId\)/);
  assert.match(gallery, /当前仅支持 MP4 状态视频/);
  assert.match(gallery, /className="video-upload-modal__drop"/);
  assert.match(gallery, /className="video-upload-modal__grid"/);
  assert.match(css, /\.video-upload-modal__grid\s*\{/);
  assert.match(css, /\.video-upload-modal__drop\s*\{/);
});

test("video creation protects only edited drafts and holds a separate reason until the save finishes", async () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const code = gallery.slice(gallery.indexOf("function isMp4Upload("), gallery.indexOf("function CodexImportModal("));
  const state = [], tasks = new Map(), inputs = {};
  let index, reason, finish;
  const render = runInNewContext(transformSync(code, { loader: "jsx" }).code + "\nVideoUploadModal", {
    React: {
      createElement(tag, props) {
        if (props?.className === "btn-primary") inputs.save = props.onClick;
        if (props?.onChange) inputs[props.type || tag] = props.onChange;
      },
    },
    X: "i", UploadCloud: "i", AlertCircle: "i", Loader: "i",
    FAMILIES: [{ family: "welcome" }, { family: "working" }], appearanceStateLabel,
    useDialogFocus() {}, useCallback: fn => fn,
    useState(initial) {
      const i = index++;
      if (!(i in state)) state[i] = initial;
      return [state[i], value => { state[i] = value; }];
    },
    useExitProtection(value) { reason = value; },
    setExitReason(id, value) { if (value) tasks.set(id, value); else tasks.delete(id); },
    readFileAsBytes: async () => new Uint8Array([1]),
    saveUploadedVideoAppearance: () => new Promise(resolve => { finish = resolve; }),
  });
  function fields() {
    index = 0;
    render({});
    return inputs;
  }
  fields();
  assert.equal(reason, "");
  for (const [name, value, initial] of [["input", "小黑猫", ""], ["textarea", "描述", ""], ["select", "working", "welcome"]]) {
    fields()[name]({ target: { value } });
    fields();
    assert.match(reason, /尚未保存/);
    fields()[name]({ target: { value: initial } });
    fields();
    assert.equal(reason, "");
  }
  fields().file({ target: { files: [{ name: "cat.mp4" }] } });
  fields().input({ target: { value: "" } });
  const form = fields();
  assert.match(reason, /尚未保存/);
  const pending = form.save();
  await new Promise(setImmediate);
  fields();
  assert.equal(reason, "");
  assert.deepEqual([...tasks.values()], ["形象视频仍在保存"]);
  finish({});
  await pending;
  assert.equal(tasks.size, 0);
});

test("gallery keeps desktop-pet assignment controls out of cards", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");

  assert.doesNotMatch(gallery, /AppearanceChannelModal/);
  assert.doesNotMatch(gallery, /ChannelSwitchConfirmModal/);
  assert.doesNotMatch(gallery, /setChannelModal/);
  assert.doesNotMatch(gallery, /handleSetDesktopPet/);
  assert.doesNotMatch(gallery, /onSetAsDesktopPet/);
  assert.doesNotMatch(gallery, /desktop-pet-btn/);
  assert.doesNotMatch(gallery, /appearance-card-assigned/);
  assert.doesNotMatch(css, /\.desktop-pet-btn/);
  assert.doesNotMatch(css, /\.appearance-card-assigned/);
  assert.doesNotMatch(css, /\.modal-card--channel/);
  assert.doesNotMatch(css, /\.appearance-channel-progress/);
});

test("gallery does not surface agent binding badges on appearance cards", () => {
  const gallery = readSource("AppearanceGallery.jsx");

  assert.doesNotMatch(gallery, /configuredAgentIdsForAppearance/);
  assert.doesNotMatch(gallery, /configuredAgentIds/);
  assert.doesNotMatch(gallery, /channelLabelForId/);
  assert.doesNotMatch(gallery, /agentAppearanceMap/);
  assert.doesNotMatch(gallery, /enabledAgents/);
  assert.match(gallery, /className="appearance-card-tags"/);
  assert.match(gallery, /isBuiltin \? "内置" : isCodex \? "Codex" : "自定义"/);
});

test("gallery reads shared current-device state for active badges and safe deletion", () => {
  const gallery = readSource("AppearanceGallery.jsx");

  assert.match(gallery, /useDeviceContext\(\)/);
  assert.match(gallery, /currentDisplay,[\s\S]*deviceConnected,[\s\S]*applyDesktopPet,[\s\S]*refreshAppearances,[\s\S]*= useDeviceContext\(\)/);
  assert.match(gallery, /const activeAppearanceId = currentDisplay\.appearanceUnverified \? "" : currentDisplay\.appearance\?\.id \|\| "";/);
  assert.match(gallery, /deleteDisabled=\{!currentDisplay\.appearanceProof\}/);
  assert.match(gallery, /await verifyAppearanceForDeletion\(activeAppearanceId, deleteTarget\.appearanceProof\)[\s\S]*await applyDesktopPet\(builtinAppearance,\s*\{\s*expectedTarget,/);
  assert.match(gallery, /refreshAppearances\(\{ throwOnError: true \}\), reconcileAppearanceFromDevice\(\)/);
  assert.doesNotMatch(gallery, /invoke\("usb_get_status"\)/);
  assert.doesNotMatch(gallery, /invoke\("usb_scan_devices"\)/);
  assert.doesNotMatch(gallery, /invoke\("check_device_availability"\)/);
});

test("custom appearance cards offer device-only or PC-and-device deletion", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");

  assert.match(gallery, /deleteAppearance/);
  assert.match(gallery, /onRequestDelete=\{requestAppearanceDelete\}/);
  assert.match(gallery, /function AppearanceDeleteModal\(/);
  assert.match(gallery, /仅删除设备端/);
  assert.match(gallery, /PC 和设备都删除/);
  assert.match(gallery, /if \(isActiveOnDevice\) \{[\s\S]*await applyDesktopPet\([\s\S]*await deleteAppearance\(deleteTarget\.id, deletion\)/);
  assert.match(gallery, /row\.type === "builtin"/);
  assert.match(gallery, /!isBuiltin && \([\s\S]*aria-label=\{`删除形象 \$\{row\.name\}`\}/);
  assert.match(css, /\.appearance-card-actions\s*\{/);
  assert.match(css, /\.appearance-delete-confirm\s*\{/);
});

test("active appearance deletion allows USB or trusted Wi-Fi in both handler and modal", () => {
  const gallery = readSource("AppearanceGallery.jsx");

  assert.match(gallery, /const canResetActiveDevice = deviceConnected \|\| Boolean\(wifi\?\.appearanceCapacity && wifi\?\.controlTrusted\);\s*\n\s*const confirmAppearanceDelete/);
  assert.match(gallery, /canResetActiveDevice,\s*deletePending,\s*deleteTarget,\s*push,\s*refreshAppearances,\s*\]\);/);
  assert.match(gallery, /<AppearanceDeleteModal[\s\S]*?canResetActiveDevice=\{canResetActiveDevice\}/);
  assert.match(gallery, /const deviceActionDisabled = pending \|\| !activeOnDevice \|\| !canResetActiveDevice;/);
  assert.match(gallery, /请先通过 USB 或已信任的 Wi-Fi 连接当前设备/);
  assert.doesNotMatch(gallery, /请先通过 USB 连接当前设备/);
});

test("community import starts with the source website before showing two methods", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");
  const intro = extractCssRule(css, ".community-source-intro");
  const methods = extractCssRule(css, ".community-methods");

  assert.match(gallery, /name:\s*"Codex Pets"/);
  assert.match(gallery, /className="community-source-intro"[\s\S]*className="community-source__title">\{src\.name\}[\s\S]*className="community-methods"/);
  assert.match(intro, /border:\s*1px solid var\(--line\);/);
  assert.match(methods, /display:\s*grid;/);
  assert.match(methods, /gap:\s*12px;/);
});

test("gallery card previews fit width while Codex imports show the whole subject", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");
  const appearanceGrid = extractCssRule(css, ".appearance-grid");
  const cardPreviewMedia = extractCssRule(css, ".appearance-card-preview .appearance-channel-preview__media");
  const codexPreviewMedia = extractCssRule(css, ".appearance-card-preview--codex .appearance-channel-preview__media");

  assert.match(appearanceGrid, /grid-template-columns:\s*repeat\(auto-fill,\s*minmax\(240px,\s*1fr\)\);/);
  assert.match(gallery, /appearance-card-preview--codex/);
  assert.match(gallery, /playing=\{previewMedia\.kind === "video" && \(isActive \|\| previewActive\)\}/);
  assert.match(cardPreviewMedia, /object-fit:\s*contain/);
  assert.match(cardPreviewMedia, /object-position:\s*center\s+center/);
  assert.match(cardPreviewMedia, /transform-origin:\s*center\s+center;/);
  assert.doesNotMatch(cardPreviewMedia, /transform:\s*scale\(/);
  assert.doesNotMatch(css, /\.appearance-card-preview--codex\s*\{[\s\S]*background:\s*var\(--surface\);/);
  assert.match(codexPreviewMedia, /object-fit:\s*contain/);
  assert.match(codexPreviewMedia, /object-position:\s*center\s+center/);
  assert.match(codexPreviewMedia, /max-width:\s*64%;/);
  assert.match(codexPreviewMedia, /max-height:\s*72%;/);
  assert.match(codexPreviewMedia, /align-self:\s*center;/);
  assert.match(codexPreviewMedia, /justify-self:\s*center;/);
  assert.match(codexPreviewMedia, /transform-origin:\s*center\s+center;/);
  assert.doesNotMatch(codexPreviewMedia, /object-position:\s*center\s+top;/);
  assert.match(css, /\.appearance-card-preview\s*\{[\s\S]*height:\s*clamp\(120px,\s*11vw,\s*170px\);/);
  assert.match(css, /\.appearance-card-preview\s*\{[\s\S]*padding:\s*12px\s+18px\s+16px;/);
  assert.match(css, /\.appearance-card-preview\s*\{[\s\S]*background:\s*#000;/);
  assert.doesNotMatch(css, /\.appearance-card--clickable:hover [^{]*\.appearance-channel-preview__media\s*\{[^}]*transform:\s*scale/);
});

test("codex import rows use backend-generated preview images instead of local file backgrounds", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");
  const codexPreview = extractCssRule(css, ".codex-pet-preview");

  assert.doesNotMatch(gallery, /convertFileSrc/);
  assert.match(gallery, /function codexPetPreviewSrc/);
  assert.match(gallery, /className="codex-pet-preview"/);
  assert.match(gallery, /className="codex-pet-preview__image"/);
  assert.match(gallery, /src=\{previewSrc\}/);
  assert.match(codexPreview, /overflow:\s*hidden;/);
  assert.doesNotMatch(codexPreview, /background-size:\s*800%\s+900%;/);
  assert.match(css, /\.codex-pet-preview__image\s*\{[\s\S]*object-fit:\s*contain;/);
});

test("gallery cards surface the active appearance as a read-only badge", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const css = readSource("styles.css");

  assert.doesNotMatch(gallery, /function CustomCard\(/);
  assert.match(gallery, /function AppearanceCard\(/);
  assert.match(gallery, /<AppearanceCard\b/);
  assert.match(gallery, /isActive=\{row\.id === activeAppearanceId\}/);
  assert.match(gallery, /appearance-card__badge--active/);
  assert.match(gallery, /<CheckCircle2 size=\{12\} \/> 使用中/);
  assert.match(gallery, /<AppearancePreview[\s\S]*<\/div>\s*<div className="appearance-card-body">[\s\S]*className="appearance-card-tags"/);

  const activeCard = extractCssRule(css, ".appearance-card.is-active");
  assert.match(activeCard, /border-color:\s*var\(--accent\);/);
});

test("gallery cards are compact now that desktop-pet actions are removed", () => {
  const css = readSource("styles.css");
  const card = extractCssRule(css, ".appearance-card");
  const body = extractCssRule(css, ".appearance-card-body");
  const main = extractCssRule(css, ".appearance-card-main");

  assert.match(card, /height:\s*100%;/);
  assert.match(body, /flex:\s*1;/);
  assert.match(body, /min-height:\s*144px;/);
  assert.match(main, /flex:\s*1;/);
});

test("gallery uses cached appearance and Codex scans with explicit force refreshes", () => {
  const gallery = readSource("AppearanceGallery.jsx");

  assert.match(gallery, /getCachedAppearances/);
  assert.match(gallery, /listAppearances\(\{ force \}\)/);
  assert.match(gallery, /reload\(\{ force: true \}\)/);
  assert.match(gallery, /from "\.\/lib\/codex-pets-client\.js"/);
  assert.match(gallery, /listCodexPets\(\)/);
  assert.match(gallery, /listCodexPets\(\{ force: true \}\)/);
  assert.doesNotMatch(gallery, /invoke\("list_codex_pets"\)/);
  assert.doesNotMatch(gallery, /invoke\("install_codex_community_pet"/);
  assert.doesNotMatch(gallery, /saveAgentAppearanceMap\(nextMap\)/);
});

test("community installation immediately imports and prepares the appearance", () => {
  const gallery = readSource("AppearanceGallery.jsx");
  const installOffset = gallery.indexOf("await installCodexCommunityPet(parsed.petId)");
  const importOffset = gallery.indexOf("const result = await onImport(parsed.petId)", installOffset);

  assert.notEqual(installOffset, -1);
  assert.ok(importOffset > installOffset);
});

test("generation task card remains visible through terminal state until it is acknowledged", () => {
  const gallery = readSource("AppearanceGallery.jsx");

  assert.match(gallery, /import Card from "\.\/shell\/Card\.jsx"/);
  assert.match(
    gallery,
    /\{taskVisible && \(\s*<Card>\s*<RunningTaskCard/,
  );
  assert.match(gallery, /const taskVisible = task\?\.status && task\.status !== "idle";/);
  assert.match(gallery, /onDismiss=\{\(\) => acknowledgeGenerationTask\(task\.completionEpoch\)\}/);
  assert.match(gallery, /task\?\.status === "completed"/);
  assert.match(gallery, /task\?\.status === "failed"/);
});

const gallery = readSource("AppearanceGallery.jsx");
const card = gallery.slice(gallery.indexOf("function hasMotionRecovery("), gallery.indexOf("const previewObservers"))
  .replace("export function RunningTaskCard", "function RunningTaskCard");
const noOp = () => null;
const RunningTaskCard = runInNewContext(transformSync(card, { loader: "jsx" }).code + "\nRunningTaskCard", {
  React, useState: React.useState, useEffect: React.useEffect, Date: { now: () => 200_000 },
  generationProgress, formatDuration, confirmGenerationStage: noOp,
  Loader: noOp, CheckCircle: noOp, CheckCircle2: noOp, AlertCircle: noOp, X: noOp, GenerationDiagnostics: noOp,
});
function renderTask(progress, overrides = {}) {
  const task = { status: "running", automatic: true, startedAt: 70_000, progress, ...overrides };
  return renderToStaticMarkup(React.createElement(RunningTaskCard, { task }));
}

test("the first clip shows the actual trial, timing and motion replacement without claiming an unknown queue state", () => {
  const welcome = { status: "polling", providerState: "unknown", startedAt: 125_000,
    attempt: 7, taskId: "raw-task", error: "raw-error", motionAttempt: 1 };
  const progress = { stage: "generating", trialFamily: "welcome", total: 11, completed: 0,
    message: "raw-provider-response", families: { welcome, working: {status: "pending"} } };
  const trial = renderTask(progress);
  assert.match(trial, /共 11 个动作.*试片通过检查后.*本次已用 2 分 10 秒.*试片 · 欢迎.*已查询云端状态 7 次.*补做 · 等待云端状态.*1 分 15 秒.*取消生成/);
  assert.doesNotMatch(trial, /0\/11|排队中|生成中|raw-|working|工作|welcome/);
  const reference = renderTask({ ...progress, stage: "processing", imageStage: "cloud_downloading" });
  assert.match(reference, /正在下载参考图/);
  assert.doesNotMatch(reference, /raw-|试片|补做/);
  welcome.status = "checking";
  assert.match(renderTask({ ...progress, stage: "trial_review" }), /试片 · 欢迎.*补做 · 检查中/);
  const confirmation = renderTask(progress, { awaiting: { kind: "trial" }, automatic: false });
  assert.match(confirmation, /等待确认.*试片满意，生成剩余动作/);
  assert.doesNotMatch(confirmation, /本次已用|检查中|补做/);
});

test("batch progress distinguishes prepared frames and simultaneous video stages from saved or failed actions", () => {
  const progress = { stage: "generating", concurrency: 3, preparing: 1, completed: 3, families: {
    welcome: { status: "done", warning: "raw-advisory" },
    working: { status: "polling", providerState: "queued", elapsedMs: 9000 },
    "idle.wandering": { status: "polling", providerState: "running" },
    "touch.lick": { status: "downloading" },
    "idle.playing": { status: "failed", error: "raw-error" },
    "idle.default": { status: "failed", skipped: true },
    "touch.right": { status: "preparing_frame" },
    "touch.left": { status: "frame_ready" },
    "idle.jumping": { status: "deferred", providerState: "running", pressure: "overloaded" },
  }};
  const html = renderTask(progress);
  assert.match(html, /已完成 1\/9.*aria-valuenow="1".*并发上限 3 个动作.*正在准备 1 个首帧.*1 个首帧已就绪/);
  assert.match(html, /工作.*排队中.*9 秒.*散步.*生成中.*亲近回应.*下载中.*触碰右侧.*准备首帧/);
  assert.match(html, /轻微偏差.*欢迎.*待恢复查询 1 个 · 跳跃.*失败 1 个 · 玩耍.*已跳过 1 个 · 静候/);
  assert.doesNotMatch(html, /raw-|试片|云端繁忙/);
  progress.families.working.pressure = "rate_limited";
  const throttled = renderTask(progress);
  assert.match(throttled, /云端限流/);
  assert.doesNotMatch(throttled, /排队中/);
  for (const status of ["completed", "paused", "failed"]) {
    const result = renderTask({ ...progress, completed: 1 }, { status });
    assert.match(result, /已保存 1\/9.*轻微偏差.*欢迎.*待恢复查询 1 个 · 跳跃.*关闭提示/);
    assert.doesNotMatch(result, /本次已用|云端限流|下载中|准备首帧|raw-/);
  }
});
