

export function createAsyncCache({ ttlMs = 30_000, now = () => Date.now() } = {}) {
  let cachedValue;
  let hasCachedValue = false;
  let expiresAt = 0;
  let pending = null;
  let revision = 0;

  return {
    async get(loader, { force = false } = {}) {
      const currentTime = now();
      if (!force && hasCachedValue && currentTime < expiresAt) {
        return cachedValue;
      }
      if (!force && pending) {
        return pending;
      }

      const requestRevision = ++revision;
      const request = Promise.resolve()
        .then(loader)
        .then((value) => {
          if (requestRevision === revision) {
            cachedValue = value;
            hasCachedValue = true;
            expiresAt = now() + ttlMs;
          }
          return value;
        })
        .finally(() => {
          if (pending === request) pending = null;
        });
      pending = request;
      return request;
    },

    peek() {
      const currentTime = now();
      return hasCachedValue && currentTime < expiresAt ? cachedValue : undefined;
    },

    invalidate() {
      revision++;
      cachedValue = undefined;
      hasCachedValue = false;
      expiresAt = 0;
      pending = null;
    },
  };
}
