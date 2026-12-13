// Drafts are plain data. A refresh should only replace fields the user has
// left untouched, including nested generation parameters.
export function rebaseDraft(previous, draft, saved) {
  if (JSON.stringify(previous) === JSON.stringify(draft)) return saved;
  if (JSON.stringify(previous) === JSON.stringify(saved)) return draft;
  if ([previous, draft, saved].every(x => x && typeof x === "object" && !Array.isArray(x))) {
    const result = {};
    for (const key of new Set([...Object.keys(draft), ...Object.keys(saved)])) {
      const value = rebaseDraft(previous[key], draft[key], saved[key]);
      if (value !== undefined) result[key] = value;
    }
    return result;
  }
  return draft;
}

export function refreshGenerationFields(previous, saved, setters) {
  const reset = !previous || previous.providerId !== saved.providerId;
  for (const [field, set] of Object.entries(setters)) {
    if (reset || field === "apiKey") set(saved[field]);
    else set(current => rebaseDraft(previous[field], current, saved[field]));
  }
}

const endpoint = value => (value || "").trim().replace(/\/+$/, "");
export function generationEndpointIssue(providerId, baseUrl, saved) {
  if (providerId === "custom" && endpoint(baseUrl) !== endpoint(saved.baseUrl)) {
    return "请先在模型配置中为新接口地址保存 API Key。";
  }
  return "";
}

export function rebaseSettingsDraft(previous, draft, saved) {
  const next = rebaseDraft({ ...previous, apiKey: "" }, draft, { ...saved, apiKey: "" });
  // A key in the input field belongs to the exact address the user entered it for.
  if (draft.providerId === "custom" && draft.apiKey) return { ...next, baseUrl: draft.baseUrl };
  return next;
}
