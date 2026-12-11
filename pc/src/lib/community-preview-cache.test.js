import test from "node:test";
import assert from "node:assert/strict";
import { createCommunityPreviewManager } from "./community-preview-cache.js";

const H1 = "1".repeat(64);
const H2 = "2".repeat(64);
const H3 = "3".repeat(64);

function deferred() {
  let resolve, reject;
  const promise = new Promise((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

test("hydrate populates disk-cached previews immediately so hover makes zero network requests", async () => {
  const calls = [];
  const manager = createCommunityPreviewManager({
    request: async (action, fields) => {
      calls.push([action, fields]);
      if (action === "appearancePreviewCacheStatus") {
        return {
          cached: {
            [H1]: { path: `/cache/${H1}.mp4`, relativePath: `community-preview-cache/${H1}.mp4` },
          },
        };
      }
      throw new Error(`unexpected action ${action}`);
    },
    toAssetUrl: (path) => `asset://localhost${path}`,
  });

  await manager.hydrate([H1, H2, "not-a-hash"]);
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0], ["appearancePreviewCacheStatus", { hashes: [H1, H2] }]);

  const hit = await manager.requestHover(H1);
  assert.equal(hit.assetUrl, `asset://localhost/cache/${H1}.mp4`);
  assert.equal(calls.length, 1, "disk-cached hover must not hit network");
});

test("hovering a card already being prefetched reuses the in-flight promise without restarting", async () => {
  const gate = deferred();
  const fetches = [];
  const manager = createCommunityPreviewManager({
    prefetchDelayMs: 0,
    prefetchResumeMs: 0,
    request: (action, fields) => {
      if (action === "appearancePreviewFetch") {
        fetches.push(fields);
        return gate.promise;
      }
      return Promise.resolve({ ok: true });
    },
    toAssetUrl: (path) => `asset://localhost${path}`,
  });

  manager.schedulePrefetch([H1, H2]);
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(fetches.length, 1);
  assert.deepEqual(fetches[0], { id: H1, priority: "prefetch" });

  const hoverPromise = manager.requestHover(H1);
  assert.equal(fetches.length, 1, "hover must attach to the existing in-flight download");

  gate.resolve({ hash: H1, path: `/cache/${H1}.mp4`, relativePath: `community-preview-cache/${H1}.mp4` });
  const result = await hoverPromise;
  assert.equal(result.assetUrl, `asset://localhost/cache/${H1}.mp4`);
});

test("hovering a different uncached card preempts background prefetch and resumes prefetch after hover resolves", async () => {
  const gates = new Map();
  const fetches = [];
  const manager = createCommunityPreviewManager({
    prefetchDelayMs: 0,
    prefetchResumeMs: 0,
    request: (action, fields) => {
      if (action === "appearancePreviewFetch") {
        fetches.push(fields);
        const key = `${fields.priority}:${fields.id}:${fetches.length}`;
        const d = deferred();
        gates.set(key, d);
        return d.promise;
      }
      return Promise.resolve({ ok: true });
    },
    toAssetUrl: (path) => `asset://localhost${path}`,
  });

  manager.schedulePrefetch([H1, H3]);
  await new Promise((r) => setTimeout(r, 15));
  assert.deepEqual(fetches[0], { id: H1, priority: "prefetch" });

  // User hovers H2 while H1 is prefetching -> H2 starts immediately with priority=hover.
  const hoverH2 = manager.requestHover(H2);
  assert.equal(fetches.length, 2);
  assert.deepEqual(fetches[1], { id: H2, priority: "hover" });

  // Rust cancels prefetch H1 because hover H2 bumped the epoch.
  gates.get(`prefetch:${H1}:1`).resolve({ hash: H1, cancelled: true });
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(fetches.length, 2, "prefetch must stay yielded while uncached hover H2 is active");

  // Hover H2 finishes -> background prefetch resumes cleanly with H1 (re-queued at front).
  gates.get(`hover:${H2}:2`).resolve({ hash: H2, path: `/cache/${H2}.mp4`, relativePath: `community-preview-cache/${H2}.mp4` });
  const h2 = await hoverH2;
  assert.equal(h2.assetUrl, `asset://localhost/cache/${H2}.mp4`);

  await new Promise((r) => setTimeout(r, 25));
  assert.equal(fetches.length, 3);
  assert.deepEqual(fetches[2], { id: H1, priority: "prefetch" });

  manager.cancelAll();
  gates.get(`prefetch:${H1}:3`).resolve({ hash: H1, cancelled: true });
});

test("loadBlobFallback reads local cached file into a bounded LRU blob URL cache", async () => {
  let seq = 0;
  const revoked = [];
  const manager = createCommunityPreviewManager({
    maxBlobFallbacks: 2,
    readFileBytes: async () => new Uint8Array([0, 0, 0, 24]),
    createObjectUrl: () => `blob:preview-${++seq}`,
    revokeObjectUrl: (url) => revoked.push(url),
  });

  const u1 = await manager.loadBlobFallback(H1, `community-preview-cache/${H1}.mp4`);
  const u2 = await manager.loadBlobFallback(H2, `community-preview-cache/${H2}.mp4`);
  assert.equal(u1, "blob:preview-1");
  assert.equal(u2, "blob:preview-2");
  // Touch H1 so H2 becomes LRU, then load H3 -> H2 should be revoked.
  assert.equal(manager.getBlobFallback(H1), u1);
  const u3 = await manager.loadBlobFallback(H3, `community-preview-cache/${H3}.mp4`);
  assert.equal(u3, "blob:preview-3");
  assert.deepEqual(revoked, [u2]);
});

test("cancelAll notifies Rust to cancel active preview downloads and stops queued prefetches", async () => {
  const actions = [];
  const manager = createCommunityPreviewManager({
    prefetchDelayMs: 20,
    request: async (action) => {
      actions.push(action);
      return { ok: true };
    },
  });

  manager.schedulePrefetch([H1, H2]);
  manager.cancelAll();
  await new Promise((r) => setTimeout(r, 40));
  assert.deepEqual(actions, ["appearancePreviewCancel"]);
});

test("evicted in-memory previews refetch while disk-backed previews stay resolved", async () => {
  const fetched = [];
  const revoked = [];
  let sequence = 0;
  const manager = createCommunityPreviewManager({
    maxBlobFallbacks: 1,
    request: async (action, { id }) => {
      assert.equal(action, "appearancePreviewFetch");
      fetched.push(id);
      return id === H3 ? { path: "/cache/clip.mp4", relativePath: "clip.mp4" } : { base64: "YQ==" };
    },
    readFileBytes: async () => Uint8Array.of(1),
    toAssetUrl: (path) => `asset://localhost${path}`,
    createObjectUrl: () => `blob:preview-${++sequence}`,
    revokeObjectUrl: (url) => revoked.push(url),
  });
  await manager.requestHover(H1);
  await manager.requestHover(H2);
  assert.equal(manager.getResolved(H1), null);
  await manager.requestHover(H1);
  assert.equal(manager.getBlobFallback(H1), "blob:preview-3");
  await manager.requestHover(H3);
  await manager.loadBlobFallback(H3, "clip.mp4");
  await manager.requestHover(H2);
  const disk = await manager.requestHover(H3);
  assert.equal(disk.assetUrl, "asset://localhost/cache/clip.mp4");
  assert.deepEqual(fetched, [H1, H2, H1, H3, H2]);
  assert.deepEqual(revoked, [1, 2, 3, 4].map((id) => `blob:preview-${id}`));
});
