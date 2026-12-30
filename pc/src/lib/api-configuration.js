/**
 * [Input] Browser API-configuration changes plus provider/ASR status values.
 * [Output] Shared API configuration event, editable LLM defaults, provider/endpoint-specific saved models and key masks, fixed ASR/TTS 2.0 defaults, and readiness helpers.
 * [Pos] config helper in pc/src/lib
 * [Sync] If this file changes, update this header and `pc/src/.folder.md`.
 */

import { DEFAULT_LITE_MODEL } from "./text-models.js";
export const API_CONFIGURATION_UPDATED_EVENT = "pet-manager:api-configuration-updated";
export const DEFAULT_LLM_PROVIDER = "doubao";

/** 对话大模型默认值（与 Rust `voice_chat_settings::LLM_PRESETS` 一致），模型名可修改。 */
export const LLM_PRESETS = [
  { id: "deepseek", label: "DeepSeek", baseUrl: "https://api.deepseek.com", model: "deepseek-flash" },
  { id: "doubao", label: "豆包", baseUrl: "https://ark.cn-beijing.volces.com/api/v3", model: DEFAULT_LITE_MODEL },
  { id: "mimo", label: "MiMo", baseUrl: "https://api.xiaomimimo.com/v1", model: "mimo-v2.6-flash" },
];

export const MIMO_CONNECTIONS = [
  { ...LLM_PRESETS.find(preset => preset.id === "mimo"), label: "按量 API" },
  { id: "mimo-token-plan-cn", label: "Token Plan", baseUrl: "https://token-plan-cn.xiaomimimo.com/v1", model: "mimo-v2.6-flash" },
];

export function mimoConnection(providerId) {
  return MIMO_CONNECTIONS.find(connection => connection.id === providerId);
}

function llmPreset(providerId) {
  return LLM_PRESETS.find(preset => preset.id === providerId) || mimoConnection(providerId);
}

// Match the official endpoints accepted by web_search::provider, including
// official addresses entered under the custom provider.
export function searchGuideProviders(providerId, baseUrl, mode) {
  if (mode === "deepSeek") return ["deepseek"];
  let base = (llmPreset(providerId)?.baseUrl || baseUrl || "").trim().replace(/\/+$/, "");
  if (base.endsWith("/chat/completions")) base = base.slice(0, -"/chat/completions".length);
  else if (!/\/v[13]$/.test(base)) base += "/v1";
  let provider = LLM_PRESETS.find(preset => preset.baseUrl === base)?.id;
  if (base === "https://api.deepseek.com/v1") provider = "deepseek";
  if (/^https:\/\/token-plan-(cn|sgp|ams)\.xiaomimimo\.com\/v1$/.test(base)) provider = "mimo";
  const sources = provider ? [provider] : [];
  if (mode === "autoWithDeepSeek" && provider !== "deepseek") sources.push("deepseek");
  return sources;
}

export const DEFAULT_TTS_RESOURCE_ID = "seed-tts-2.0";

function restoreLlmCredential(current) {
  const endpoint = (current.llmBaseUrl || "").trim().replace(/\/+$/, "");
  const scope = current.llmProvider === "custom" ? `custom:${endpoint}` : current.llmProvider;
  const masked = current.llmApiKeyMasks?.[scope] || "";
  return { ...current, llmApiKey: "", llmApiKeyMasked: masked, llmConfigured: Boolean(masked),
    llmTone: "muted", llmMessage: masked ? "已读取该服务的 API Key，点击保存应用切换。"
      : "此服务尚未配置 API Key，请填写后保存；不会沿用其他服务的 Key。" };
}

export function selectLlmProvider(current, providerId) {
  if (current.llmProvider === providerId) return current;
  const preset = llmPreset(providerId);
  const baseUrl = preset?.baseUrl || current.llmCustomBaseUrl || "";
  const scope = providerId === "custom" ? "custom:" + baseUrl.trim().replace(/\/+$/, "") : providerId;
  return restoreLlmCredential({ ...current, llmProvider: providerId, llmBaseUrl: baseUrl,
    llmModel: current.llmModels?.[scope] || preset?.model || "" });
}

export function changeLlmEndpoint(current, baseUrl) {
  const normalize = (value) => (value || "").trim().replace(/\/+$/, "");
  const changed = current.llmProvider === "custom" && normalize(current.llmBaseUrl) !== normalize(baseUrl);
  const next = { ...current, llmBaseUrl: baseUrl };
  if (!changed) return next;
  const savedModel = current.llmModels?.["custom:" + normalize(baseUrl)];
  return restoreLlmCredential({ ...next, llmModel: savedModel ?? current.llmModel });
}

export function describeLlmPreset(providerId, model) {
  const preset = llmPreset(providerId);
  if (!preset) return "自定义 OpenAI 兼容端点";
  return `${preset.label} · ${model?.trim() || preset.model} · ${preset.baseUrl}`;
}

export const ASR_RESOURCE_OPTIONS = [
  { id: "volc.seedasr.sauc.duration", label: "豆包 ASR 2.0" },
];

export function providerCredentialsConfigured(_providerId, config = {}) {
  return Boolean(config.apiKey?.trim());
}
export function emitApiConfigurationUpdated(detail = {}) {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent(API_CONFIGURATION_UPDATED_EVENT, { detail }));
}
