// Bound the UI wait. Only a read may be abandoned. The migration owns its
// writes until settled, so retries can join it without duplicating a write.
export async function withDesktopReadTimeout(read, ms, label) {
  let timer;
  try {
    return await Promise.race([
      Promise.resolve().then(read),
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error(label + "读取超时，请重试。")), ms);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

export const readDesktopConfigs = (initialize, ms = 5000) =>
  withDesktopReadTimeout(initialize, ms, "形象生成配置");

// Device bindings and optional generation credentials are independent services.
// A failed credential migration must not lock the entire desktop application.
export async function loadDesktopStartup(initializeConfigs, loadBindings, timeouts = {}) {
  const [configs, bindings] = await Promise.allSettled([
    readDesktopConfigs(initializeConfigs, timeouts.configs),
    withDesktopReadTimeout(loadBindings, timeouts.bindings ?? 12000, "设备绑定"),
  ]);
  if (bindings.status === "rejected") throw bindings.reason;
  return {
    bindings: bindings.value,
    configError: configs.status === "rejected"
      ? configs.reason?.message || String(configs.reason)
      : "",
  };
}
