import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { transformSync } from "esbuild";
import React from "react";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "AppearanceCommunity.jsx"), "utf8");

// Exercise the real cover JSX and its effect without a browser or a Tauri process.
const coverCode = transformSync(source + "\nexport { PublicCover };", { loader: "jsx", format: "cjs" }).code;
function coverFixture(request) {
  const module = { exports: {} };
  let image, effect, dispose;
  const hooks = {
    ...React,
    useState(initial) { return [image ??= initial, value => { image = value; }]; },
    useEffect(fn, deps) { effect = { fn, deps }; },
  };
  runInNewContext(coverCode, { module, require: name => name === "react" ? hooks : { appearanceRequest: request } });
  const hash = "a".repeat(64);
  let previous;
  return {
    hash,
    render() {
      const view = module.exports.PublicCover({ hash, src: "remote", name: "伙伴" });
      if (!previous || effect.deps.some((v, i) => v !== previous[i])) {
        dispose?.();
        dispose = effect.fn();
        previous = effect.deps;
      }
      return view;
    },
    unmount() { dispose?.(); },
    state() { return image.stage; },
  };
}

test("only failed lazy public covers read the same digest once, without requesting video or owner media", async () => {
  assert.match(source, /coverSrc && !ownerPreview && <PublicCover key=\{coverHash\} hash=\{coverHash\}/);
  const calls = [];
  const cover = coverFixture(async (action, { id }) => { calls.push([action, id]); return "/9j/2Q=="; });
  const first = cover.render();
  assert.equal(first.props.loading, "lazy");
  assert.equal(first.props.src, "remote");
  assert.equal(calls.length, 0);
  first.props.onError();
  first.props.onError();
  assert.equal(cover.render().type, "span");
  cover.render();
  await new Promise(setImmediate);
  const local = cover.render();
  assert.equal(local.props.src, "data:image/jpeg;base64,/9j/2Q==");
  local.props.onError();
  assert.equal(cover.render().props.children, "封面暂不可用");
  assert.deepEqual(calls, [["appearanceMedia", cover.hash]]);
});

test("failed native reads stop and an old cover cannot receive late image data", async () => {
  for (const request of [async () => "invalid", async () => { throw Error("unavailable"); }]) {
    const cover = coverFixture(request);
    cover.render().props.onError();
    cover.render();
    await new Promise(setImmediate);
    assert.equal(cover.render().props.children, "封面暂不可用");
  }
  let finish;
  const stale = coverFixture(() => new Promise(resolve => { finish = resolve; }));
  stale.render().props.onError();
  stale.render();
  stale.unmount();
  finish("/9j/2Q==");
  await new Promise(setImmediate);
  assert.equal(stale.state(), "loading");
});

test("AppearanceCommunity uses explicit click-button preview with action switching and no hover autoplay or background prefetch", () => {
  assert.match(source, /f\.family === "welcome"/, "default click preview prefers the welcome action");
  assert.match(source, /className="pet-media-preview"[\s\S]*?预览动作/, "cards show an explicit click-to-preview button on the cover");
  assert.match(source, /aria-label="选择动作"/, "active preview exposes the action switcher dropdown");
  assert.match(source, /结束预览/, "active preview exposes an explicit stop button");
  const communityFn = source.slice(source.indexOf("export default function AppearanceCommunity("));
  assert.doesNotMatch(communityFn, /onPointerEnter|onPointerMove|onPointerLeave|onMouseEnter|onMouseLeave/, "cards must not trigger hover autoplay");
  assert.doesNotMatch(source, /schedulePrefetch/, "entering the community page must not run background video prefetch");
  assert.match(source, /video\.defaultMuted = true;\s*video\.muted = true;\s*const promise = video\.play\(\);/, "WKWebView autoplay after click still uses explicit defaultMuted/muted and video.play()");
  assert.match(source, /const mountVideo = Boolean\(cachedSrc\) && playing;/, "only the actively previewed card mounts a video element once a playable source is resolved");
  assert.match(source, /video\.removeAttribute\("src"\);\s*try \{\s*video\.load\(\);/, "stopping preview releases its media element immediately");
  assert.match(source, /communityPreviewManager\.hydrate\(/, "read-only disk cache hydration keeps previously clicked previews instant");
  assert.match(source, /communityPreviewManager\.requestHover\(videoHash\)/, "clicking preview loads and caches the selected clip through the single-slot disk cache");
  assert.match(source, /communityPreviewManager\.cancelAll\(\)/, "stopping preview or leaving the community view cancels in-flight downloads");
  assert.match(source, /disablePictureInPicture/);
});

test("community click preview video avoids dual-stream contention and owns its src inside the cleanup effect", () => {
  const media = source.slice(source.indexOf("function CommunityMedia("), source.indexOf("function DownloadProgress("));
  const videoStart = media.indexOf("<video\n");
  assert.ok(videoStart > 0, "CommunityMedia renders a preview <video> element");
  const previewVideo = media.slice(videoStart, media.indexOf("/>", videoStart));
  assert.match(previewVideo, /\bcontrols\b/, "click preview shows native playback controls");
  assert.doesNotMatch(previewVideo, /\bsrc=/, "React must not bind src on the preview video: it commits the new src before the old cleanup strips it");
  assert.match(
    media,
    /node\.src = cachedSrc;\s*playMutedVideo\(node\);\s*return \(\) => \{\s*releaseVideoElement\(node\);/,
    "the effect assigns the local/cached source then plays, and its cleanup releases the same node",
  );
  assert.match(media, /communityPreviewManager\.loadBlobFallback\(/, "falls back to local blob URL if the asset protocol errors");
  assert.match(media, /forceRefresh: true/, "can re-download a corrupted cached preview once on error");
  assert.match(media, /pet-media-loading/, "shows a subtle loading indicator during cold first-click downloads");
});
