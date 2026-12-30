/**
 * [Input] Public community pages, the selected library source and local provenance.
 * [Output] A complete public catalog and strictly newer releases eligible for download.
 * [Sync] Keep community-upgrades.test.js and component-center/.folder.md in sync.
 */
import { compareVersions } from "./catalog-state.js";

const validId = id => typeof id === "string" && /^[a-z][a-z0-9_-]{0,43}$/.test(id);
const validHash = hash => typeof hash === "string" && /^[a-f0-9]{64}$/.test(hash);
const versionText = value => typeof value === "string" && value === value.trim();
const MAX_ITEMS = 10_000;
const PAGE_SIZE = 50;

// Browse only public pages. Local IDs and receipts stay on this computer.
// The server lists one latest release per ID. During concurrent publication
// an offset can repeat an ID and skip another, invalidating the snapshot.
export async function fetchUpgradeCatalog(request, isCurrent = () => true) {
  const works = new Map();
  const assertCurrent = () => {
    if (!isCurrent()) throw new DOMException("已停止检查社区更新", "AbortError");
  };
  let total;
  let offset = 0;
  for (let page = 0; page < MAX_ITEMS / PAGE_SIZE; page++) {
    assertCurrent();
    const response = await request("browse", { order: "latest", offset });
    assertCurrent();
    const { items, total: count, nextOffset } = response || {};
    if (!Array.isArray(items) || items.length > PAGE_SIZE ||
        !Number.isSafeInteger(count) || count < 0 || count > MAX_ITEMS ||
        (total !== undefined && count !== total)) {
      throw new Error("社区列表数量异常或已变化，请刷新后重试。");
    }
    total = count;
    const end = offset + items.length;
    if (end > total || (end === total ? nextOffset !== null : !items.length || nextOffset !== end)) {
      throw new Error("社区列表分页不完整，请刷新后重试。");
    }
    for (const work of items) {
      // Count all rows for pagination even if a future server supports IDs
      // this client cannot download.
      if (!validId(work?.id)) continue;
      if (works.has(work.id)) throw new Error("社区列表包含重复的组件，请刷新后重试。");
      works.set(work.id, work);
    }
    if (nextOffset === null) return works;
    offset = nextOffset;
  }
  throw new Error("社区列表页数超出检查范围。");
}

function newerThan(work, source) {
  return versionText(source.version) && compareVersions(work.version, source.version) === 1;
}

function hasReceipt(records, id) {
  const record = records && Object.hasOwn(records, id) && records[id];
  return Boolean(record && (record.id === undefined || record.id === id));
}

// A usable snapshot can contain warnings for unrelated packages. Native
// selected-version warnings start with the exact ID. Legacy scans instead
// identify an unreadable revision by its path inside the returned library.
export function readLibrarySnapshot(snapshot) {
  if (!Array.isArray(snapshot?.components) || !Array.isArray(snapshot.warnings ?? [])) {
    throw new Error("本机组件库返回的清单不完整。");
  }
  const warnings = snapshot.warnings ?? [];
  const libraryPath = String(snapshot.libraryPath || "");
  const root = libraryPath.replaceAll("\\", "/").replace(/\/+$/, "");
  const blockedIds = new Set();
  for (const warning of warnings) {
    const text = String(warning).replaceAll("\\", "/");
    const id = root && text.startsWith(root + "/")
      ? text.slice(root.length + 1).split("/", 1)[0]
      : text.split(/[：:\s]/, 1)[0];
    if (validId(id)) blockedIds.add(id);
  }
  return { components: snapshot.components, libraryPath, warningText: warnings.join("；"), blockedIds };
}

export function withUpgradeWarnings(items, warnings) {
  if (!warnings?.blockedIds.size) return items;
  return items.map(item => warnings.blockedIds.has(item.id) ? { ...item, upgradeBlocked: true } : item);
}

export function communityUpgradeFor(item, work, provenance) {
  if (!validId(item?.id) || item.id !== work?.id || item.upgradeBlocked || item.isDeviceOnly ||
      work.available !== true || work.requirements?.media === "audio.player" ||
      !validHash(work.contentHash) || !versionText(work.version) || !newerThan(work, item)) return null;

  const id = item.id;
  const official = work.official === true;
  if (!official && (!Array.isArray(provenance?.reservedIds) ||
      provenance.reservedIds.includes(id) || id.startsWith("official-") || id.startsWith("hachimo-"))) return null;

  // A built-in preview may have a separate local package of the same ID.
  // The native download checks that package, even while the preview shows
  // the built-in. Never let switching previews bypass its protection.
  const local = item.sourceAlternatives?.find(source => source?.id === id && source.isLocal);
  if (local && !newerThan(work, local)) return null;
  const source = local || item;
  const pureBuiltin = !local && !item.isLocal && item.builtin === true;
  if (official && (pureBuiltin || source.isBundledCopy === true)) return work;
  // Native provenance is keyed by ID. The latest receipt may be newer than
  // a manually restored revision, so compare against the selected version.
  return hasReceipt(provenance?.owned, id) || hasReceipt(provenance?.downloaded, id) ? work : null;
}

export function isSameUpgrade(work, detail) {
  return validId(work?.id) && work.id === detail?.id &&
    versionText(work.version) && work.version === detail.version &&
    compareVersions(work.version, detail.version) === 0 &&
    validHash(work.contentHash) && work.contentHash === detail.contentHash;
}
