/** Offline tests for public pagination, local upgrade eligibility and confirmation. */
import test from "node:test";
import assert from "node:assert/strict";
import { readLibrarySnapshot, withUpgradeWarnings, communityUpgradeFor, fetchUpgradeCatalog, isSameUpgrade } from "./community-upgrades.js";

const work = Object.freeze({
  id: "sample-tool", name: "工具", version: "1.10.0", available: true,
  official: true, contentHash: "a".repeat(64),
});
const builtin = Object.freeze({ id: work.id, builtin: true, version: "1.9.9" });
const local = Object.freeze({
  id: work.id, isLocal: true, version: "1.9.0", versionHash: "b".repeat(16),
});
const receipt = { id: work.id, version: local.version, contentHash: "b".repeat(64) };
const published = { ...work, official: false };
const provenance = { reservedIds: [], owned: {}, downloaded: { [local.id]: receipt } };

test("browse uses anonymous latest pages and returns every original work, including the last page", async () => {
  const rows = Array.from({ length: 249 }, (_, i) => ({ ...work, id: "tool-" + i }));
  const offsets = [];
  const map = await fetchUpgradeCatalog(async (action, fields) => {
    const offset = offsets.length * 50;
    assert.equal(action, "browse");
    assert.deepEqual(fields, { order: "latest", offset });
    offsets.push(offset);
    const items = rows.slice(offset, offset + 50);
    return { items, total: rows.length, nextOffset: offset + 50 < rows.length ? offset + 50 : null };
  });
  assert.deepEqual(offsets, [0, 50, 100, 150, 200]);
  assert.equal(map.size, rows.length);
  assert.equal(map.get("tool-248"), rows.at(-1));
  const empty = await fetchUpgradeCatalog(() => ({ items: [], total: 0, nextOffset: null }));
  assert.equal(empty.size, 0);
});

test("incomplete, excessive, nonadvancing and changing pages never publish partial results", async () => {
  const first = { items: [work], total: 2, nextOffset: 1 };
  const last = { items: [{ ...work, id: "other" }], total: 2, nextOffset: null };
  for (const page of [
    null, {}, { ...first, items: null }, { ...first, nextOffset: null }, { ...first, nextOffset: 0 },
    { ...first, nextOffset: 2 }, { ...first, nextOffset: "1" }, { ...first, items: [] },
    { ...first, total: 0 }, { ...first, total: -1 }, { ...first, total: "2" },
    { ...first, total: 1.5 }, { ...first, total: 10_001 }, { ...first, total: Infinity },
    { ...first, items: Array(51).fill(work) },
  ]) {
    await assert.rejects(fetchUpgradeCatalog(() => page), /社区列表/);
  }
  for (const page of [
    { ...last, total: 3, nextOffset: 2 }, { ...last, items: [work] },
    { ...last, items: [{ ...work, version: "2.0.0" }] }, { ...last, nextOffset: 2 },
  ]) {
    await assert.rejects(fetchUpgradeCatalog((_, { offset }) => offset ? page : first), /社区列表/);
  }
  await assert.rejects(fetchUpgradeCatalog((_, { offset }) => {
    if (offset) throw new Error("网络中断");
    return first;
  }), /网络中断/);
});

test("unsupported public IDs do not hide valid updates or shift subsequent offsets", async () => {
  const unsupported = [{ id: "../foreign" }, { id: "a".repeat(45) }, { id: ["sample-tool"] }, null];
  const map = await fetchUpgradeCatalog((_, { offset }) => {
    if (offset === 0) return { items: unsupported, total: 5, nextOffset: 4 };
    assert.equal(offset, 4);
    return { items: [work], total: 5, nextOffset: null };
  });
  assert.deepEqual([...map.values()], [work]);
  for (const row of unsupported.slice(0, -1)) {
    assert.equal(communityUpgradeFor({ ...builtin, ...row }, { ...work, ...row }), null);
  }
});

test("stale checks abort before requesting, between pages and before returning a final page", async () => {
  let calls = 0;
  await assert.rejects(fetchUpgradeCatalog(() => { calls++; }, () => false), { name: "AbortError" });
  assert.equal(calls, 0);
  for (const total of [1, 2]) {
    let current = true;
    await assert.rejects(fetchUpgradeCatalog(async () => {
      calls++;
      current = false;
      return { items: [work], total, nextOffset: total === 1 ? null : 1 };
    }, () => current), { name: "AbortError" });
  }
  assert.equal(calls, 2);
});

test("upgrades require a matching ID, available release, full hash and strictly higher SemVer", () => {
  assert.equal(communityUpgradeFor(builtin, work), work);
  assert.equal(communityUpgradeFor({ ...builtin, version: "1.10.0-rc.2" }, work), work);
  for (const version of ["1.10.0", "1.10.0+other", "1.11.0", "unknown", "", null]) {
    assert.equal(communityUpgradeFor({ ...builtin, version }, work), null);
  }
  for (const change of [
    { id: "other" }, { version: "v2" }, { version: " 2.0.0" }, { version: ["2.0.0"] },
    { available: false }, { available: undefined }, { available: 1 },
    { contentHash: undefined }, { contentHash: "f".repeat(16) }, { contentHash: "B".repeat(64) },
    { requirements: { media: "audio.player" } },
  ]) {
    assert.equal(communityUpgradeFor({ ...builtin, name: work.name }, { ...work, ...change }), null);
  }
  assert.equal(communityUpgradeFor({ ...builtin, isDeviceOnly: true }, work), null);
  assert.equal(communityUpgradeFor(null, work), null);
  assert.equal(communityUpgradeFor(builtin, null), null);
});

test("built-in upgrades require official releases; local work needs native provenance", () => {
  const copy = { ...local, isBundledCopy: true };
  assert.equal(communityUpgradeFor(copy, work), work);
  assert.equal(communityUpgradeFor(copy, published), null);
  assert.equal(communityUpgradeFor(builtin, published), null);
  assert.equal(communityUpgradeFor(local, work), null);
  assert.equal(communityUpgradeFor(local, published, provenance), published);
  assert.equal(communityUpgradeFor(local, published, { reservedIds: [], owned: { [local.id]: {} } }), published);
  assert.equal(communityUpgradeFor(local, published, { ...provenance, downloaded: Object.create(provenance.downloaded) }), null);
  assert.equal(communityUpgradeFor(local, work, { downloaded: { [local.id]: { id: "other" } } }), null);
});

test("restored older revisions use the current local version, not the latest receipt", () => {
  const restored = { ...local, version: "1.0.0", versionHash: "d".repeat(16) };
  const previous = { ...published, version: receipt.version, contentHash: receipt.contentHash };
  assert.equal(communityUpgradeFor(restored, previous, provenance), previous);
  assert.equal(communityUpgradeFor(local, previous, provenance), null);
  assert.equal(communityUpgradeFor({ ...local, version: "2.0.0" }, published, provenance), null);
});

test("reserved IDs require official maintenance even for a previously downloaded work", () => {
  for (const id of [work.id, "official-tool", "hachimo-tool"]) {
    const state = { reservedIds: [work.id], downloaded: { [id]: { ...receipt, id } } };
    assert.equal(communityUpgradeFor({ ...local, id }, { ...published, id }, state), null);
    const official = { ...work, id };
    assert.equal(communityUpgradeFor({ ...local, id }, official, state), official);
  }
});

test("previewing the built-in cannot bypass protection for the same local ID", () => {
  const preview = source => ({ ...builtin, sourceAlternatives: [source, builtin] });
  assert.equal(communityUpgradeFor(preview(local), work), null);
  assert.equal(communityUpgradeFor(preview(local), work, provenance), work);
  assert.equal(communityUpgradeFor(preview({ ...local, isBundledCopy: true }), work), work);
  assert.equal(communityUpgradeFor(preview({ ...local, version: "2.0.0", isBundledCopy: true }), work), null);
  assert.equal(communityUpgradeFor(preview({ ...local, id: "other" }), work), work);
  assert.equal(communityUpgradeFor({ ...local, sourceAlternatives: [local, builtin] }, work), null);
});

test("confirmation binds the exact ID, published version and full content hash", () => {
  assert.equal(isSameUpgrade(work, { ...work, name: "新的展示名" }), true);
  for (const change of [
    { id: "other" }, { version: "1.10.0+other" }, { version: "1.11.0" },
    { contentHash: "a".repeat(63) + "b" }, { contentHash: undefined },
  ]) assert.equal(isSameUpgrade(work, { ...work, ...change }), false);
  assert.equal(isSameUpgrade(work, null), false);
  assert.equal(isSameUpgrade({}, {}), false);
});

test("a damaged component keeps its warning without suppressing an unrelated official upgrade", () => {
  const broken = { ...builtin, id: "sample" };
  for (const [libraryPath, warning] of [
    ["/test", "sample：损坏"],
    ["/test", "sample 组件清单与安装位置不符，请重新导入"],
    ["/test", "/test/sample/v1：损坏"],
    ["C:\\test", "C:\\test\\sample\\v1：损坏"],
  ]) {
    const snapshot = readLibrarySnapshot({ components: [builtin], libraryPath, warnings: [warning] });
    const [bad, good] = withUpgradeWarnings([broken, builtin], snapshot);
    assert.equal(snapshot.warningText, warning);
    assert.equal(communityUpgradeFor(bad, { ...work, id: broken.id }), null);
    assert.equal(communityUpgradeFor(good, work), work);
    assert.equal(good, builtin);
  }
  assert.throws(() => readLibrarySnapshot({ warnings: ["error"] }), /清单/);
  const items = [broken, builtin];
  assert.equal(withUpgradeWarnings(items, readLibrarySnapshot({ components: [], warnings: [] })), items);
});
