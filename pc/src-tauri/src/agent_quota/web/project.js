// Executed only in an isolated official quota page. This is an expression for
// Tauri's eval_with_callback (no JS-to-native bridge or imported credentials).
// Request shapes: steipete/CodexBar docs/workbuddy.md, Javis603/token-monitor
// pull/524 and cclank/tokei docs/doubaowork.md. Only project numeric fields.
(() => {
  'use strict';
  const key = '__GENERATION__';
  const site = '__PROVIDER__';
  const interactive = __INTERACTIVE__;
  const work = site === 'workbuddy';
  const origin = work ? 'https://www.workbuddy.cn' : 'https://www.doubao.com';
  const target = work ? '/profile/plans-usage' : '/member/quota-management';
  const here = () => window === window.top && location.origin === origin
    && location.pathname.replace(/\/$/, '') === target;
  if (!here() || document.readyState === 'loading' || (!work && site !== 'doubao-work')) return null;
  if (Object.hasOwn(window, key)) return window[key]();

  const amount = x => {
    if (typeof x === 'string' && x.length <= 32 && /^\d+(?:\.\d+)?$/.test(x)) return x;
    if (Number.isFinite(x) && x >= 0 && x <= 1e12) return x;
    throw new Error();
  };
  const project = body => {
    if (body?.code !== 0) return null;
    if (work) {
      const list = body.data?.Packages;
      if (!Array.isArray(list) || list.length > 100) return null;
      const packages = [];
      for (const item of list) {
        if (typeof item?.CapacityUnit !== 'string') return null;
        if (item.CapacityUnit !== 'credits') continue;
        const row = {total: amount(item.CycleTotalCapacity), remaining: amount(item.CycleRemainCapacity)};
        if (item.CycleFrozenCapacity != null) row.frozen = amount(item.CycleFrozenCapacity);
        packages.push(row);
      }
      return packages.length ? {packages} : null;
    }
    const groups = body.data?.window_limit_section?.window_limit_groups;
    if (!Array.isArray(groups) || groups.length > 40) return null;
    const general = groups.filter(g => g?.feature_group === 'general');
    if (general.length !== 1) return null;
    const limits = general[0].window_limits;
    if (!Array.isArray(limits) || limits.length > 32) return null;
    const windows = [];
    for (const item of limits) {
      const kind = item?.window_type;
      if (kind !== 1 && kind !== 2) continue;
      const {used_percent, less_than_one_percent, start_time, end_time} = item;
      if (windows.some(w => w.window_type === kind)
          || !Number.isFinite(used_percent) || used_percent < 0 || used_percent > 100
          || typeof less_than_one_percent !== 'boolean'
          || (less_than_one_percent && used_percent >= 1)
          || !Number.isSafeInteger(start_time) || !Number.isSafeInteger(end_time)
          || start_time < 0 || end_time < 0) return null;
      windows.push({window_type: kind, used_percent, less_than_one_percent, start_time, end_time});
    }
    return windows.length ? {windows} : null;
  };

  // Fallback accepts only explicit first-party labels on the quota page.
  // Ambiguous or missing figures never become zero or a token estimate.
  function visible() {
    const readings = new Map();
    const label = work ? /^(?:本期剩余积分|可用积分|剩余积分)$/ : /^(?:当前时段|7\s*天)(?:额度|用量)?$/;
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let n = 0; n < 3500; n++) {
      const node = walk.nextNode();
      if (!node) break;
      if (node.length > 18 || !label.test(node.data.trim())) continue;
      let el = node.parentElement;
      if (!el || el.closest('form,input,textarea,[contenteditable],[hidden],[aria-hidden="true"]')
          || !el.getClientRects().length) continue;
      const kind = work ? 0 : node.data.trim().startsWith('7') ? 2 : 1;
      for (let level = 0; level < 3 && el && el !== document.body; level++, el = el.parentElement) {
        if (el.childElementCount > 8) break;
        const text = el.innerText;
        if (!text || text.length > 96) continue;
        const match = work
          ? text.match(/^(?:本期剩余积分|可用积分|剩余积分)[\s:：]*(\d{1,3}(?:,\d{3})+|\d+)(\.\d+)?\s*\/\s*(\d{1,3}(?:,\d{3})+|\d+)(\.\d+)?\s*(?:积分|credits)?$/i)
          : text.match(/^(?:当前时段|7\s*天)(?:额度|用量)?[\s:：]*(?:已用|已使用|已消耗)[\s:：]*(<\s*1|\d+(?:\.\d+)?)\s*%$/);
        if (!match) continue;
        if (readings.has(kind)) return null;
        if (work) {
          const value = i => amount(match[i].replaceAll(',', '') + (match[i+1] || ''));
          readings.set(kind, {remaining: value(1), total: value(3)});
        } else {
          const under = match[1][0] === '<';
          const used = under ? 0 : Number(match[1]);
          if (used > 100) return null;
          readings.set(kind, {window_type: kind, used_percent: used, less_than_one_percent: under});
        }
        break;
      }
    }
    if (!readings.size) return null;
    return work ? {packages: [...readings.values()]} : {windows: [...readings.values()]};
  }

  async function summary() {
    const endpoint = work ? '/billing/meter/get-user-resource-summary'
      : '/alice/commerce/sale/subscription/overview/?aid=497858&web_platform=work_desktop';
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 7000);
    try {
      // Only the browser handles its own first-party login on this origin.
      const response = await fetch(origin + endpoint, {
        method: 'POST', mode: 'same-origin', credentials: 'same-origin',
        redirect: 'error', cache: 'no-store', referrerPolicy: 'origin',
        headers: {'Content-Type': 'application/json', Accept: 'application/json'},
        body: work ? '{}' : '{"product_line":"membership"}', signal: controller.signal
      });
      if (!here() || response.status !== 200 || response.redirected || response.url !== origin + endpoint
          || !/^application\/json\b/i.test(response.headers.get('content-type') || '')) return null;
      const reader = response.body.getReader();
      const decoder = new TextDecoder('utf-8', {fatal:true});
      let json = '', size = 0;
      for (;;) {
        const {done, value} = await reader.read();
        if (done) break;
        size += value.byteLength;
        if (size > 256 * 1024) { controller.abort(); return null; }
        json += decoder.decode(value, {stream:true});
      }
      return here() ? project(JSON.parse(json + decoder.decode())) : null;
    } finally { clearTimeout(timer); }
  }

  let result = null, pending = false, next = 0;
  function poll() {
    if (!here()) return null;
    if (result) return result;
    if (!pending && Date.now() >= next) {
      pending = true;
      next = interactive ? Date.now() + 15000 : Infinity;
      summary().then(value => { if (here()) result = value; })
        .catch(() => {}).finally(() => { pending = false; });
    }
    return pending ? null : visible();
  }
  Object.defineProperty(window, key, {value: poll});
  return poll();
})()
