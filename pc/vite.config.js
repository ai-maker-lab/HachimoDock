

import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { wasmPreviewFontPlugin } from "./scripts/wasm-preview-font.mjs";
import { componentUiMetadataPlugin } from "./scripts/component-ui-metadata.mjs";

export default defineConfig({
  build: process.env.PET_MANAGER_COMPOSER_DIAGNOSTIC === "1" ? {
    rollupOptions: { input: { diagnostic: "composer-diagnostic.html" } },
  } : {},
  server: {host: "127.0.0.1", proxy: {'/community/':'http://127.0.0.1:4300'}},
  plugins: [componentUiMetadataPlugin(), wasmPreviewFontPlugin(), react()],
});
