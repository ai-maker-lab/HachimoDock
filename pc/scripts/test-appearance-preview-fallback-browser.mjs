// Mount the production preview and let Chromium report real media decode failures.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.PET_TEST_URL || "http://127.0.0.1:4173";
assert.equal(new URL(base).hostname, "127.0.0.1");
const browser = await chromium.launch({ headless: true, executablePath: process.env.PET_TEST_BROWSER });
try {
  const page = await browser.newPage();
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.protocol === "blob:" || url.protocol === "data:") return route.continue();
    if (url.origin !== base) return route.abort();
    if (url.pathname === "/__preview_test") {
      return route.fulfill({ contentType: "text/html", body: '<div id="root"></div>' });
    }
    return route.continue();
  });
  await page.goto(base + "/__preview_test");
  await page.evaluate(async () => {
    const Refresh = (await import("/@react-refresh")).default;
    Refresh.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {};
    window.$RefreshSig$ = () => type => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    window.fileReads = 0;
    window.__TAURI_INTERNALS__ = { invoke: async command => {
      if (command !== "plugin:fs|read_file") throw Error(command);
      window.fileReads++;
      return [0, 1, 2];
    } };
    const React = (await import("/node_modules/.vite/deps/react.js")).default;
    const client = await import("/node_modules/.vite/deps/react-dom_client.js");
    const { default: Preview } = await import("/src/AppearancePreview.jsx");
    const root = (client.createRoot || client.default.createRoot)(document.getElementById("root"));
    const source = { kind: "image", label: "原图",
      src: "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/%3E" };
    window.show = media => root.render(React.createElement(Preview, { media }));
    window.useGoodImage = () => window.show({ ...source, label: "替换图", path: "fixture/image" });
    window.show({ kind: "video", src: "data:video/mp4;base64,AAAA", path: "fixture/video",
      mime: "video/mp4", fallback: source });
  });
  await page.waitForFunction(() => document.querySelector('img[alt="原图"]')?.naturalWidth === 8);
  assert.equal(await page.evaluate(() => window.fileReads), 1);
  await page.evaluate(() => window.useGoodImage());
  await page.waitForFunction(() => document.querySelector('img[alt="替换图"]')?.naturalWidth === 8);
  assert.equal(await page.evaluate(() => window.fileReads), 2);
  await page.evaluate(async () => {
    const React = (await import("/node_modules/.vite/deps/react.js")).default;
    const client = await import("/node_modules/.vite/deps/react-dom_client.js");
    const { AvatarWizardStep1 } = await import("/src/CustomAvatarWizard.jsx");
    const node = document.body.appendChild(document.createElement("div"));
    const root = (client.createRoot || client.default.createRoot)(node);
    delete window.__TAURI_INTERNALS__;
    window.revoked = [];
    const revoke = URL.revokeObjectURL.bind(URL);
    URL.revokeObjectURL = url => { window.revoked.push(url); revoke(url); };
    window.reference = name => root.render(React.createElement(AvatarWizardStep1, {
      file: new File(['<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>'], name, { type: "image/svg+xml" }),
      identityFields: false, inputRef: { current: null }, onFileChange: () => {},
    }));
    window.closeReference = () => root.unmount();
    window.reference("one.svg");
  });
  const preview = page.getByRole("img", { name: "预览", exact: true });
  await preview.waitFor();
  const firstUrl = await preview.getAttribute("src");
  assert.match(firstUrl, /^blob:/);
  await page.evaluate(() => window.reference("two.svg"));
  await page.waitForFunction(old => document.querySelector(".dropzone__preview")?.src !== old &&
    window.revoked.includes(old), firstUrl);
  const secondUrl = await preview.getAttribute("src");
  await page.evaluate(() => window.closeReference());
  assert.equal(await page.evaluate(url => window.revoked.includes(url), secondUrl), true);
  console.log("PASS corrupt MP4 restores the source image; corrupt local image uses its asset URL; one file read per preview; shared reference step revokes object URLs on file replacement and unmount.");
} finally {
  await browser.close();
}
