import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const app = readFileSync(new URL("../App.jsx", import.meta.url), "utf8");
test("bound sidebar omits duplicated summaries and first-time users can start binding", () => {
  const sidebar = app.slice(app.indexOf("<aside"), app.indexOf("</aside>"));
  assert.doesNotMatch(sidebar, /ContextRail|进行中或未保存/);
  assert.match(sidebar, /!activeBoardDeviceId &&/);
  assert.match(sidebar, /onClick=\{\(\) => setView\("setup"\)\}>\s*<Plus size=\{14\} \/>绑定设备/);
});

test("the sidebar collapses to an icon rail led by the app mark", () => {
  const sidebar = app.slice(app.indexOf("<aside"), app.indexOf("</aside>"));
  assert.match(app, /className=\{`app-layout\$\{sidebarCollapsed \? " is-sidebar-collapsed" : ""\}`\}/);
  assert.match(sidebar, /<img className="sidebar-brand__cat" src=\{hachimoMark\}/);
  assert.match(sidebar, /className="sidebar-collapse-toggle"\s+onClick=\{toggleSidebar\}/);
  assert.match(sidebar, /aria-expanded=\{!sidebarCollapsed\}/);
  // Collapsed icons get a styled tooltip; a native title would show a second one.
  const nav = sidebar.slice(sidebar.indexOf("<nav"), sidebar.indexOf("</nav>"));
  assert.doesNotMatch(nav, /\stitle="/);
  assert.equal((nav.match(/data-tooltip="/g) || []).length, 7);
  assert.match(app, /isSidebarToggleShortcut\(event, isMacHost\)/);
});

test("narrow windows keep the left rail instead of the former stacked top navigation", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8")
    + readFileSync(new URL("../companion-theme.css", import.meta.url), "utf8");
  assert.doesNotMatch(css, /grid-template-areas:\s*"brand nav"/);
  assert.doesNotMatch(css, /grid-template-areas: "brand bind" "nav nav"/);
  assert.match(css, /\.app-layout\.is-sidebar-collapsed \{\s*--sidebar-width: 64px;/);
});
