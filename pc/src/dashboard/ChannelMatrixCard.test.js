/**
 * [Input] Read ChannelMatrixCard.jsx and the base and companion stylesheets.
 * [Output] Static Node coverage: default export, visible unavailable-client/CLI Agent rows, removed redundant session controls, followed row state, per-agent appearance saving, picker-open appearance refresh, USB-only followed-agent gating/sync, inline USB sync progress, AgentAppearancePickerModal subcomponent and compact picker modal CSS.
 * [Pos] test node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "ChannelMatrixCard.jsx"), "utf8");
const styles = readFileSync(join(here, "../styles.css"), "utf8");
const theme = readFileSync(join(here, "../companion-theme.css"), "utf8");
const layout = readFileSync(join(here, "../desktop-theme-layout.css"), "utf8");

function extractCssRule(css, selector) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const match = css.match(new RegExp(`${escaped}\\s*\\{([\\s\\S]*?)\\n\\}`));
  return match ? match[1] : "";
}

test("All supported agents are rendered without a secondary reveal step", () => {
  assert.match(source, /<div className="channel-matrix__rows">\s*\{visibleAgents\.map\(/);
  assert.doesNotMatch(source, /visibleAgents\.slice|查看全部 Agent|<Card\.Collapsible/);
});

test("The dashboard keeps a 4:3 frame and fits the entire source without stretching", () => {
  assert.match(extractCssRule(theme, ".companion-hero .film"), /aspect-ratio:\s*4\s*\/\s*3/);
  const media = extractCssRule(theme, ".companion-hero .companion-media");
  assert.match(media, /object-fit:\s*contain/);
  assert.match(media, /height:\s*100%/);
});

test("ChannelMatrixCard has a default export", () => {
  assert.match(source, /export default function ChannelMatrixCard\s*\(/);
});

test("ChannelMatrixCard keeps supported agents visible and marks unavailable clients or CLIs", () => {
  assert.match(source, /visibleAgents/);
  assert.match(source, /dashboardAgents\(agentOptions\)/);
  assert.match(source, /visibleAgents\.map\s*\(/);
  assert.match(source, /is-undetected/);
  assert.match(source, /未检测到客户端或 CLI/);
  assert.match(source, /安装对应客户端或 CLI 后重新扫描/);
  assert.doesNotMatch(source, /channel-row__change-inline/);
  assert.match(source, /!isDetected \? \(/);
  assert.match(source, /className="channel-row__unavailable"/);
  assert.match(source, /不可用/);
  assert.match(source, /const canFollow = Boolean\(usb\?\.connected \|\| wifi\)/);
  assert.match(source, /enabledAgents.size >= 3/);
  assert.match(source, /本地预览 · 设备形象未核验/);

  assert.match(extractCssRule(styles, ".channel-row.is-undetected .channel-row__status"), /color:\s*var\(--text-faint\)/);
  const unavailableActionRule = extractCssRule(styles, ".channel-row__unavailable");
  assert.match(unavailableActionRule, /background:\s*var\(--surface-muted\)/);
});

test("waiting MiCO keeps the native detail and queue actions without showing stale health", () => {
  assert.match(source, /const waitingForMico = micoRuntimePending\(agent\)/);
  assert.match(source, /waitingForMico \? "已安装 · 后台未就绪" : isCurrentTarget/);
  assert.match(source, /title=\{\[agent\.detail, healthTip\]/);
  assert.match(source, /!waitingForMico && problem/);
  assert.match(source, /changeFollow\(rememberAgent, agent\.id\)/);
  assert.match(source, /changeFollow\(enableQueuedAgent, agent\.id\)/);
});

test("Agent dividers follow grid positions and do not change with follow or detection state", () => {
  const agentCard = extractCssRule(layout, "& .card:has(> .card__body > .channel-matrix)");
  assert.match(agentCard, /& > \.card__body\s*\{[^}]*border-top:\s*0;/);
  const row = extractCssRule(styles, ".channel-row");
  assert.match(row, /border-bottom:\s*1px solid/);
  assert.doesNotMatch(row, /\b(?:border|border-radius|box-shadow):/);
  assert.match(extractCssRule(styles, ".channel-row:last-child"), /border-bottom-color:\s*transparent/);
  const wide = extractCssRule(styles, "@media (min-width: 901px)");
  assert.match(wide, /\.channel-matrix__rows\s*\{[^}]*repeat\(2,/);
  assert.match(wide, /\.channel-row:nth-last-child\(2\):nth-child\(odd\)\s*\{\s*border-bottom-color:\s*transparent/);
  // State styles may target children such as the status dot, never the row itself.
  for (const css of [styles, theme, layout]) {
    assert.doesNotMatch(css, /\.channel-row(?:\.is-(?:active|current-target|undetected)|\[aria-current="true"\])\s*[,{]/);
  }
});

test("ChannelMatrixCard destructures multiple fields from useDeviceContext", () => {
  assert.match(source, /useDeviceContext\s*\(\s*\)/);
  assert.match(source, /appearances/);
  assert.match(source, /enabledAgents/);
  assert.match(source, /agentOptions/);
  assert.match(source, /currentDisplay/);
  assert.match(source, /\busb\b/);
  assert.match(source, /applyDesktopPet/);
  assert.match(source, /rememberAgent/);
  assert.match(source, /refresh/);
});

test("Devin configuration remains available in its row and requires detection", () => {
  assert.match(source, /agent\.id === "devin"[\s\S]*?<DevinConfigurationButton disabled=\{!isDetected\} \/>/);
  const config = readFileSync(join(here, "DevinConfigurationButton.jsx"), "utf8");
  assert.match(config, /disabled=\{disabled\}/);
  assert.match(config, /invoke\("devin_cloud_get_config"\)/);
  assert.match(config, /invoke\("devin_cloud_save_config"/);
  assert.match(config, /invoke\("devin_cloud_test"\)/);
});

test("ChannelMatrixCard applies is-active class to the active channel row", () => {
  assert.match(source, /is-active/);
  assert.match(source, /isFollowed/);
  // Must be conditional based on active channel
  assert.match(source, /isFollowed\s*\?\s*["'].*is-active.*["']/);
});

test("Non-followed agents show a follow button while the active one is marked followed", () => {
  assert.match(source, /已跟随/);
  assert.match(source, /跟随/);
  assert.match(source, /channel-row__follow-current/);
  assert.match(source, /channel-row__follow-button/);
  assert.match(source, /changeFollow\(enableQueuedAgent, agent\.id\)/);
});

test("Removes redundant Agent guidance and device-session controls", () => {
  assert.doesNotMatch(source, /选择设备端需要展示实时状态的Agent/);
  assert.doesNotMatch(source, /活跃会话/);
  assert.doesNotMatch(source, /显示会话/);
  assert.doesNotMatch(source, /session-display-setting/);
  assert.doesNotMatch(source, /import Switch/);
  assert.doesNotMatch(styles, /\.session-display-setting/);
});

test("The shared appearance picker targets the pet", () => {
  assert.match(source, /onConfirm=\{handleConfirmAppearance\}/);
  assert.match(source, /applyDesktopPet\(appearance/);
});

test("Opening the appearance picker is immediate while disk records refresh in the background", () => {
  assert.match(source, /const\s+openPicker\s*=\s*useCallback\(\s*\(agentId\)\s*=>/);
  assert.match(source, /setPickerState\(\{\s*agentId\s*\}\);[\s\S]*refreshAppearances\(\)\.catch/);
  assert.doesNotMatch(source, /await\s+refresh\(\)/);
  assert.ok(source.indexOf("setPickerState({ agentId })") < source.indexOf("refreshAppearances().catch"));
  assert.match(source, /onClick=\{\(\)\s*=>\s+openPicker\(activeAgentId\)\}/);
});

test("All selected agents share the persona and voice", () => {
  assert.match(source, /所有已跟随的 Agent 共用这个形象、人设和声音/);
});

test("USB appearance sync progress stays inline and survives dashboard tab unmounts", () => {
  assert.match(source, /appearanceSync/);
  assert.match(source, /const\s+syncing\s*=\s*appearanceSync\?\.pending\s*===\s*true/);
  assert.match(source, /appearanceSync\?\.progress/);
  assert.doesNotMatch(source, /const \[syncProgress,\s*setSyncProgress\]\s*=\s*useState\(null\)/);
  assert.doesNotMatch(source, /const \[syncing,\s*setSyncing\]\s*=\s*useState\(false\)/);
  assert.doesNotMatch(source, /setSyncProgress\(normalizeSyncProgress\(p\)\)/);
  assert.doesNotMatch(source, /onProgress:\s*\(p\)\s*=>\s*push\(\{\s*tone:\s*"info"/);
  assert.match(source, /className="channel-matrix-sync"/);
  assert.match(source, /role="progressbar"/);
  assert.match(source, /aria-valuenow=\{syncProgress\.percent\}/);
  assert.match(source, /cancelAppearanceSync/);
  assert.match(source, /handleCancelAppearanceSync/);
  assert.match(source, /syncProgress\.indeterminate \? "取消形象切换" : "中断形象传输"/);
  assert.match(source, /variant="danger"/);
  assert.match(source, /中断传输/);

  const stripRule = extractCssRule(styles, ".channel-matrix-sync");
  const cancelRule = extractCssRule(styles, ".channel-matrix-sync__cancel");
  const barRule = extractCssRule(styles, ".channel-matrix-sync__bar > span");
  assert.match(stripRule, /display:\s*grid/);
  assert.match(stripRule, /grid-template-columns:[^;]*auto/);
  assert.doesNotMatch(stripRule, /position:\s*(fixed|absolute)/);
  assert.match(cancelRule, /justify-self:\s*end/);
  assert.match(barRule, /width:\s*var\(--sync-progress\)/);
});

test("Changing focus calls the selection handler independently of appearance transfer", () => {
  assert.match(source, /changeFollow\(rememberAgent, id\)/);
  assert.doesNotMatch(source, /followAgent\(agentId, appearance/);
});

test("AgentAppearancePickerModal subcomponent is declared in the same file", () => {
  assert.match(source, /function AgentAppearancePickerModal\s*\(/);
});

test("FormosaPickerModal CSS stays compact when only a few appearances exist", () => {
  const modalRule = extractCssRule(styles, ".modal-card--formosa-picker");
  const gridRule = extractCssRule(styles, ".formosa-picker__grid");
  const pickerStageRule = extractCssRule(styles, ".formosa-picker__stage");
  const pickerMediaRule = extractCssRule(styles, ".formosa-picker__media");
  assert.match(modalRule, /width:\s*min\(/);
  assert.doesNotMatch(modalRule, /(^|\n)\s*width:\s*100%/);
  assert.match(gridRule, /repeat\(auto-fit,\s*minmax\(140px,\s*180px\)\)/);
  assert.doesNotMatch(gridRule, /repeat\(auto-fill,/);
  assert.match(gridRule, /justify-content:\s*start/);
  assert.match(source, /className="formosa-picker__stage"/);
  assert.match(pickerStageRule, /height:\s*150px/);
  assert.match(pickerStageRule, /place-items:\s*center/);
  assert.match(pickerStageRule, /background:\s*#000/);
  assert.match(pickerMediaRule, /object-fit:\s*contain/);
  assert.match(pickerMediaRule, /object-position:\s*center\s+center/);
  assert.doesNotMatch(source, /className="channel-row__thumb-wrap"/);
  assert.match(source, /className="companion-media"/);
  assert.match(styles, /\.modal-card--formosa-picker\s+\.modal-footer\s*\{/);
});

test("The Agent list does not read, overwrite or expose the saved DeepSeek timeout", () => {
  assert.doesNotMatch(source, /(?:load|save)_dsh_approval_timeout|channel-row__approval-timeout|审批超时时间/);
});

test("Sync progress shows transferred files, megabytes and a remaining-time estimate", () => {
  assert.match(source, /import \{[\s\S]*?describeTransferProgress,[\s\S]*?recordTransferSample,[\s\S]*?\} from "\.\.\/lib\/appearance-transfer-progress\.js"/);
  assert.match(source, /function useTransferProgress\(appearanceSync, syncing\)/);
  assert.match(source, /useTransferProgress\(appearanceSync, syncing\)/);
  // The pure module owns the counters, percentage and ETA copy.
  const progress = readFileSync(join(here, "../lib/appearance-transfer-progress.js"), "utf8");
  assert.match(progress, /已传 \$\{files\.currentFile\}\/\$\{files\.totalFiles\} 个文件/);
  assert.match(progress, /约剩余 \$\{formatDuration\(rate\.remainingSeconds\)\}/);
  assert.match(source, /className="channel-matrix-sync__eta"/);
  assert.match(source, /syncProgress\.remainingText/);
  assert.match(source, /aria-valuenow=\{syncProgress\.percent\}/);
  // A stage without byte counters names the step instead of showing a frozen 0%.
  assert.match(source, /正在切换形象 · 形象素材传输中/);
  const etaRule = extractCssRule(styles, ".channel-matrix-sync__eta");
  assert.match(etaRule, /grid-column:\s*1 \/ -1/);
  assert.match(extractCssRule(styles, ".channel-matrix-sync__eta span"), /font-variant-numeric:\s*tabular-nums/);
});

test("A transfer locks the appearance switch button and the picker against repeat clicks", () => {
  // The hero switch button is disabled while pending and says so.
  assert.match(source, /syncing \? <Loader size=\{15\} className="spin" \/> : <Repeat2 size=\{15\} \/>/);
  assert.match(source, /syncing \? "形象传输中…" : "更换形象"/);
  assert.match(source, /aria-busy=\{syncing \|\| undefined\}/);
  assert.match(source, /形象正在传输，完成后才能更换；请勿重复点击。/);
  // The picker modal blocks confirm, options, overlay close and Escape while pending.
  assert.match(source, /const canConfirm = Boolean\(selected\) && !syncing/);
  assert.match(source, /className="message-banner message-banner--info formosa-picker__lock" role="status"/);
  assert.match(source, /形象正在传输，已锁定重复提交/);
  assert.match(source, /onClick=\{syncing \? undefined : onClose\}/);
  assert.match(source, /const dialogRef = useDialogFocus\(onClose, syncing\)/);
  assert.match(source, /\{syncing \? "传输中…" : "确认"\}/);
  const lockRule = extractCssRule(styles, ".formosa-picker__lock");
  assert.match(lockRule, /margin-bottom:\s*10px/);
  assert.match(extractCssRule(styles, ".message-banner--info"), /background:/);
});

test("Switching an appearance reports its outcome with the new name and a retry entry", () => {
  assert.match(source, /push\(\{ tone: "success", title: `已切换形象：\$\{appearance\.name\}`, message: notice \|\| "设备已确认新形象生效" \}\)/);
  // Failures explain the reason and offer a retry that re-runs the same appearance.
  assert.match(source, /push\(describeAppearanceOutcome\(\{[\s\S]*?ok: false,[\s\S]*?appearanceName: appearance\.name,[\s\S]*?retry: \(\) => \{ void handleRetryAppearance\(appearance\.id, appearance\.name\); \}/);
  assert.match(source, /const handleRetryAppearance = useCallback\(async \(appearanceId, appearanceName\) => \{/);
  assert.match(source, /await retryAppearanceSwitch\(appearanceId\)/);
  // A race with another transfer is never queued as a second sync.
  assert.match(source, /msg === FOLLOW_ASSIGNMENT_BUSY_MESSAGE \|\| err\?\.superseded === true/);
  assert.match(source, /已有形象切换正在处理/);
  // An explicit cancellation keeps its own wording.
  assert.match(source, /title: "形象传输已中断", message: "已停止本次操作。"/);
  // Results confirmed from another view (gallery, other tab) surface here exactly once,
  // and clear provider state so returning to Home never replays the toast.
  assert.match(source, /if \(!appearanceSettled\?\.seq \|\| consumedSettledRef\.current === appearanceSettled\.seq\) return;/);
  assert.match(source, /consumedSettledRef\.current = appearanceSettled\.seq;/);
  assert.match(source, /acknowledgeAppearanceSettled\?\.\(appearanceSettled\.seq\)/);
  assert.match(source, /shouldToastSettledAppearance\(appearanceSettled\)/);
  assert.match(source, /useEffect\(\(\) => \{[\s\S]*?appearanceSettled[\s\S]*?\}, \[acknowledgeAppearanceSettled, appearanceSettled, push\]\);/);
});

test("Followed agents share one scope for quota reads and dials, other rows keep their angle brackets", () => {
  assert.match(source, /const quotaIds = followedQuotaIds\(visibleAgents, enabledAgents\)/);
  assert.match(source, /useAgentQuotas\(quotaIds, active\)/);
  assert.match(source, /quotaIds\.includes\(agent\.id\) \? <AgentQuota agent=\{agent\} quota=\{quota\} \/> :\s*<span className="channel-row__icon"/);
  assert.match(source, /<span className="channel-row__icon" aria-hidden="true"><Code size=\{16\} \/><\/span>/);
  assert.doesNotMatch(source, /const AGENT_ICONS\s*=/);
  assert.doesNotMatch(source, /\b(Bot|Braces|Ghost|Terminal|Zap)\b/);
});
