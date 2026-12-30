// Run from pc with node tests/desktop-theme-picker.mjs [--webkit].
// Mount the two real controls without starting Tauri or contacting the network.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium, webkit } from "playwright";
import { DESKTOP_THEME_KEY } from "../src/lib/desktop-theme.js";

const engine = process.argv.includes("--webkit") ? webkit : chromium;
const { outputFiles } = await build({
  stdin: {
    resolveDir: process.cwd(),
    loader: "jsx",
    contents: `
      import React from "react";
      import { createRoot } from "react-dom/client";
      import Picker, { SidebarThemePicker } from "./src/DesktopThemePicker.jsx";
      import "./src/desktop-theme-pine.css";
      import { restoreDesktopTheme } from "./src/lib/desktop-theme.js";
      restoreDesktopTheme();
      createRoot(document.querySelector("main")).render(<>
        <aside className="app-sidebar"><SidebarThemePicker /></aside>
        <button>Outside</button>
        <Picker />
      </>);
    `,
  },
  bundle: true, write: false, outfile: "picker.js", loader: { ".svg": "dataurl" },
  define: { "process.env.NODE_ENV": '"production"' },
});
const asset = ext => outputFiles.find(file => file.path.endsWith(ext)).text;
const browser = await engine.launch({
  executablePath: engine === chromium ? process.env.PET_TEST_BROWSER : undefined,
});
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 760 } });
  const url = "http://theme.invalid/";
  await page.route("**/*", route => route.request().url() === url
    ? route.fulfill({ contentType: "text/html", body: "<!doctype html><main></main>" })
    : route.abort());
  const toggle = page.locator(".sidebar-theme__toggle");
  const expanded = async value => assert.equal(await toggle.getAttribute("aria-expanded"), String(value));
  const choice = (where, theme) => page.locator(`input[name="${where}-theme"][value="${theme}"]`);
  async function launch() {
    await page.goto(url);
    await page.addStyleTag({ content: asset(".css") });
    await page.addScriptTag({ content: asset(".js") });
    await toggle.waitFor();
  }
  await launch();
  await expanded(true);
  assert.equal(await toggle.locator("span").innerText(), "欢乐元旦");
  assert(await choice("sidebar", "strawberry").isChecked());
  await launch(); // No click needed to keep the default on the next launch.
  await expanded(false);
  assert(await choice("desktop", "strawberry").isChecked());
  for (const [where, previous] of [["sidebar", null], ["desktop", "apricot"], ["sidebar", "classic"], ["desktop", "pine"]]) {
    await page.evaluate(previous => {
      localStorage.clear();
      if (previous) {
        localStorage.setItem("pet-manager.desktop-theme", previous);
        localStorage.setItem("pet-manager.desktop-theme.v2", previous);
      }
    }, previous);
    await launch();
    await expanded(true);
    assert(await choice("sidebar", "strawberry").isChecked());
    assert.equal(await page.evaluate(key => localStorage.getItem(key), DESKTOP_THEME_KEY), "strawberry");
    assert.equal(await page.getByRole("radio", { name: "欢乐元旦" }).count(), 2);
    await page.getByText("Outside").click();
    await expanded(true);
    await choice(where, "classic").click();
    await expanded(false);
    assert.equal(await page.evaluate(() => localStorage.getItem("pet-manager.desktop-theme")), previous);
    assert.equal(await page.evaluate(() => localStorage.getItem("pet-manager.desktop-theme.v2")), previous);
    assert(await choice("desktop", "classic").isChecked());
    await launch();
    await expanded(false);
    assert(await choice("desktop", "classic").isChecked());
    await toggle.click();
    await page.keyboard.press("Escape");
    await expanded(false);
    await toggle.click();
    await choice("sidebar", "classic").press("ArrowLeft");
    await expanded(false);
    assert(await choice("desktop", "pine").isChecked());
    await launch();
    await expanded(false);
    assert(await choice("desktop", "pine").isChecked());
  }
  for (const where of ["sidebar", "desktop"]) {
    await page.evaluate(() => localStorage.clear());
    await launch();
    await expanded(true);
    await choice(where, "strawberry").click();
    await expanded(false);
    await launch();
    await expanded(false);
    assert(await choice("desktop", "strawberry").isChecked());
  }
  const picker = page.locator(".sidebar-theme");
  for (const theme of ["apricot", "classic", "pine", "strawberry"]) {
    await choice("desktop", theme).click();
    assert.equal(await page.locator("html").getAttribute("data-desktop-theme"), theme);
    await expanded(false);
    for (const open of [false, true]) {
      if (open) await toggle.click();
      await expanded(open);
      const style = await picker.evaluate(node => ({
        divider: getComputedStyle(node).borderTopWidth,
        art: getComputedStyle(node, "::before").backgroundImage !== "none",
        inset: node.querySelector("button").getBoundingClientRect().top - node.getBoundingClientRect().top,
      }));
      assert.deepEqual(style, { divider: "0px", art: theme === "pine", inset: 19 }, theme);
    }
    await toggle.click();
    await expanded(false);
  }
  console.log(engine.name(), "first launch, both selectors, keyboard, restart and shared sidebar layout passed");
} finally {
  await browser.close();
}
