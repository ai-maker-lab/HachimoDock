import { sleep } from "./http.js";

// This is a local admission limit, not an estimate of a customer's quota.
// Keep custom endpoints at the old limit. Only try a fourth Volcano slot
// after a full healthy wave. Old receipts and cached clips are not samples.
export function createGenerationScheduler(provider, { signal, now = Date.now, wait = sleep, onWaiting } = {}) {
  const adaptive = provider === "volcengine" || provider === "kling";
  const ceiling = provider === "volcengine" ? 4 : 3;
  let limit = 3;
  let healthy = 0;
  let epoch = 0;
  let blockedUntil = 0;

  function pressure(kind, delayMs = 0) {
    if (!adaptive || !["rate_limited", "overloaded", "retrying"].includes(kind)) return;
    epoch++;
    healthy = 0;
    limit = Math.min(limit, kind === "rate_limited" ? 1 : 2);
    blockedUntil = Math.max(blockedUntil, now() + delayMs);
  }

  function failed(error) {
    const status = error?.status ?? error?.diagnostic?.status ?? error?.cause?.status;
    if (status === 429) pressure("rate_limited", 15_000);
    if (status === 503) pressure("overloaded", 10_000);
    healthy = 0;
  }

  async function waitForCooldown() {
    while (blockedUntil > now()) await wait(blockedUntil - now(), signal);
  }

  // Only an uninterrupted series of fresh, successful submissions can grow
  // the window. A task already running when a throttle arrived cannot do so.
  async function run(indices, execute, shouldStop) {
    const active = new Set();
    let failure;
    try {
      for (const index of indices) {
        while (true) {
          if (failure) throw failure;
          if (signal?.aborted || shouldStop()) return;
          if (active.size >= limit) await Promise.race(active);
          else if (blockedUntil > now()) {
            onWaiting?.(true);
            try { await waitForCooldown(); }
            finally { onWaiting?.(false); }
          }
          else break;
        }
        const started = epoch;
        const task = execute(index).then(freshSuccess => {
          if (adaptive && freshSuccess && started === epoch && limit < ceiling && ++healthy >= Math.max(2, limit)) {
            limit++;
            healthy = 0;
          }
        }).catch(error => { failure ||= error; }).finally(() => active.delete(task));
        active.add(task);
      }
      await Promise.all(active);
      if (failure) throw failure;
    } finally {
      // Persist any returned receipts before unwinding on cancellation or a
      // checkpoint failure. Never leave a worker writing to a finished job.
      await Promise.allSettled(active);
    }
  }

  return {
    get limit() { return limit; },
    get cooling() { return blockedUntil > now(); },
    pressure, failed, waitForCooldown, run,
  };
}
