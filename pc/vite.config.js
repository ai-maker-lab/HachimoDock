/**
 * [Input] Prototype runtime requirements with no bundled credentials.
 * [Output] Vite runtime configuration and app-only command diagnostics without embedded credentials.
 * [Pos] config node in ref
 * [Sync] If this file changes, update this header and `pc/.folder.md`.
 */

import { posix } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { wasmPreviewFontPlugin } from "./scripts/wasm-preview-font.mjs";
import { componentUiMetadataPlugin } from "./scripts/component-ui-metadata.mjs";

// Keep Tauri plugins, test harnesses and the telemetry transport on the original API.
export function clientActivityPlugin() {
  const root = fileURLToPath(new URL("./src/", import.meta.url)).replaceAll("\\", "/");
  const bridge = root + "lib/activity-core.js";
  return {
    name: "client-activity",
    enforce: "pre",
    resolveId(source, importer) {
      if (source !== "@tauri-apps/api/core" || !importer) return null;
      const path = posix.normalize(importer.split("?")[0].replaceAll("\\", "/"));
      if (!path.startsWith(root) || !/\.[cm]?[jt]sx?$/.test(path)) return null;
      if (path === bridge || path === root + "lib/client-activity.js") return null;
      if (/\/(?:node_modules|__tests__|tools)\/|\.(?:test|spec)\./.test(path.slice(root.length - 1))) return null;
      return bridge;
    },
  };
}

const diagnostic = process.env.PET_MANAGER_COMPOSER_DIAGNOSTIC === "1";
export default defineConfig({
  build: diagnostic ? {
    rollupOptions: { input: { diagnostic: "composer-diagnostic.html" } },
  } : {},
  server: {host: "127.0.0.1", proxy: {'/community/':'http://127.0.0.1:4300'}},
  plugins: [!diagnostic && clientActivityPlugin(), componentUiMetadataPlugin(), wasmPreviewFontPlugin(), react()],
});
