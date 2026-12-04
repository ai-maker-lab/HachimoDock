// Volatile preview data is private to a component runtime, outside state snapshots.
const stores = new WeakMap();
const encoder = new TextEncoder();
export const VAULT_PROFILE = "component-vault-v1";

export function credentialVariables(runtime) {
  const privateNames = new Set();
  for (const rule of runtime.transitions || []) {
    if (typeof rule?.credential?.var === "string") privateNames.add(rule.credential.var);
  }
  for (const {var: committed, draft_var: draft} of runtime.form?.fields || []) {
    if (privateNames.has(committed) || privateNames.has(draft)) {
      if (committed) privateNames.add(committed);
      if (draft) privateNames.add(draft);
    }
  }
  return privateNames;
}

function textLimit(runtime, name) {
  const field = runtime.form?.fields?.find(f => f.var === name || f.draft_var === name);
  return Math.min(field?.max_bytes ?? Infinity, runtime.quota === "p4-quota-v3" ? 127 : 63);
}

export function validateCredentialActions(runtime) {
  if (Object.hasOwn(runtime, "hachiCredentials") && runtime.hachiCredentials !== VAULT_PROFILE) {
    throw new TypeError("hachiCredentials 必须是 component-vault-v1");
  }
  const rules = runtime.transitions || [], ticks = runtime.tick || [];
  const branches = [...rules.map(r => r?.else), ...ticks, ...ticks.map(t => t?.then)].filter(Boolean);
  if (branches.some(r => Object.hasOwn(r, "credential"))) throw new TypeError("credential 只能用于主 transition");
  if (!rules.some(r => r && Object.hasOwn(r, "credential"))) return;
  const form = runtime.form || {};
  const reserved = new Set([form.focus_var, form.active_var, ...(runtime.program?.outputs || []),
    ...Object.entries(form.keyboard || {}).filter(([k]) => k.endsWith("_var")).map(([,v]) => v),
    ...(runtime.surface?.elements || []).filter(n => n.type === "longtext").map(n => n.count_var)]);
  for (const f of form.fields || []) if (f.kind !== "text") { reserved.add(f.var); reserved.add(f.draft_var); }
  const local = (k, type) => typeof k === "string" && Object.hasOwn(runtime.vars || {}, k) &&
    runtime.vars[k]?.type === type && !reserved.has(k) &&
    !(runtime.host && (!runtime.ownership || runtime.ownership.host?.includes(k)));
  for (const rule of rules) {
    if (!rule || !Object.hasOwn(rule, "credential")) continue;
    const a = rule.credential;
    if (runtime.hachiCredentials !== VAULT_PROFILE || Object.hasOwn(runtime, "hachiWasm") ||
        runtime.host && (!runtime.ownership || rule.on?.startsWith("host.")) ||
        ["local", "instrument", "media"].some(k => Object.hasOwn(runtime, k)) ||
        ["p4-side-scene-v1", "p4-touch-slice-v1"].includes(runtime.scene?.engine) ||
        ["tab.next", "tab.prev", ...Object.values(form.actions || {})].includes(rule.on) ||
        Object.hasOwn(runtime.program?.actions || {}, rule.on)) {
      throw new TypeError("credential 动作需要声明式组件的本地 transition");
    }
    if (!a || !["write", "read", "erase"].includes(a.op) || !Number.isInteger(a.slot) || a.slot < 0 || a.slot >= 8 ||
        Object.keys(a).length !== (a.op === "erase" ? 3 : 4) || !local(a.result, "int") ||
        (a.op !== "erase" && !local(a.var, "string"))) throw new TypeError("credential 操作、槽号或变量无效");
    const limits = Object.hasOwn(runtime.limits || {}, a.result) ? runtime.limits[a.result] : [-1e9, 1e9];
    if (!Array.isArray(limits) || limits.length !== 2 || !limits.every(Number.isInteger) ||
        limits[0] > -3 || limits[1] < (a.op === "read" ? textLimit(runtime, a.var) : 0)) {
      throw new TypeError("credential.result 的 limits 无法容纳返回值");
    }
  }
  for (const key of credentialVariables(runtime)) {
    if ((Object.hasOwn(runtime.vars[key], "init") && runtime.vars[key].init !== "") || runtime.persist?.vars?.includes(key) ||
        [...rules, ...branches].some(r => r?.set && Object.hasOwn(r.set, key) && r.set[key] !== "")) {
      throw new TypeError("凭据字符串须为空初值，不可写入非空字面值或加入 persist.vars");
    }
  }
}

export function applyCredential(runtime, action, vars) {
  let slots = stores.get(runtime);
  if (!slots) { slots = new Map(); stores.set(runtime, slots); }
  if (action.op === "erase") { slots.delete(action.slot); return 0; }
  const limit = textLimit(runtime, action.var);
  if (action.op === "read") {
    const value = slots.get(action.slot);
    vars[action.var] = "";
    if (value === undefined) return -1;
    const length = encoder.encode(value).length;
    const form = runtime.form;
    const editor = form?.engine === "p4-app-form-v2" ||
      form?.fields?.some(f => f.var === action.var || f.draft_var === action.var);
    if (length > limit || (editor && /[\u0000-\u001f\u007f-\u009f]/u.test(value))) return -2;
    vars[action.var] = value;
    return length;
  }
  const value = vars[action.var];
  if (typeof value !== "string" || !value || /\u0000|[\uD800-\uDFFF]/u.test(value) ||
      encoder.encode(value).length > limit) return -2;
  slots.set(action.slot, value);
  return 0;
}
