/** [Input] Public records, local library and live device inventory.
 * [Output] Honest version states and bounded local-only favorites; no credentials.
 * [Sync] Keep component-center/.folder.md and community-model.test.js in sync. */
export const COMMUNITY_TABS = [
  ["local", "我的组件"],
  ["discover", "社区广场"],
  ["favorites", "我的收藏"],
  ["created", "我的创作"],
];
export const COMMUNITY_CATEGORIES = [
  ["", "全部"],
  ["hachimi", "哈基米专属"],
  ["game", "小游戏"],
  ["productivity", "效率"],
  ["tool", "工具"],
  ["relax", "放松"],
  ["life", "生活"],
];
export function publicationFormFields(pkg, previous) {
  const declaredCategory = COMMUNITY_CATEGORIES.some(([id]) => id && id === pkg.category);
  return {
    description: previous?.description || pkg.description || "",
    summary: previous?.summary || pkg.summary || Array.from(pkg.description || "").slice(0, 160).join(""),
    category: previous?.category || (declaredCategory ? pkg.category : pkg.kind === "game" ? "game" : "tool"),
    releaseNotes: pkg.releaseNotes || "",
  };
}
export const FAVORITES_KEY = "pet-manager:community-favorites:v1";
export const NAME_KEY = "pet-manager:community-display-name:v1";
export const CONTACT_URL = "https://github.com/ai-maker-lab/HachimoDock/issues";
import {compareVersions} from './catalog-state.js';
import {isWithdrawnComponent} from './library-order.js';
export {compareVersions};
export function versionState(work, local, inventory) {
  const installed =
    inventory?.freshness === "live"
      ? inventory.items?.find((item) => item.id === work?.id)
      : null;
  const difference = compareVersions(local?.version, work?.version);
  const differentContent = Boolean(local?.versionHash && work?.contentHash && difference === 0 && !work.contentHash.startsWith(local.versionHash));
  const officialBundled = work?.official === true && local?.isBundledCopy === true;
  const contentConflict = differentContent && !officialBundled;
  return {
    localLabel: local ? `本机 ${local.version || "版本未知"}` : "尚未下载",
    deviceLabel:
      inventory?.freshness !== "live"
        ? "设备未核对"
        : installed
          ? `设备 ${installed.version || "版本未核验"}`
          : "未安装到设备",
    updateAvailable: Boolean(local && (difference === -1 || (differentContent && officialBundled))),
    localNewer: Boolean(local && difference === 1),
    contentConflict,
    versionUnknown: Boolean(local && difference === null),
    installed: Boolean(installed),
  };
}
export function readFavorites(storage) {
  try {
    const entries = JSON.parse(storage.getItem(FAVORITES_KEY) || "[]");
    return Array.isArray(entries)
      ? entries
          .filter((v) => v && /^[a-z][a-z0-9_-]{0,43}$/.test(v.id) && !isWithdrawnComponent(v))
          .slice(0, 200)
      : [];
  } catch {
    return [];
  }
}
export function updateFavorites(entries, work) {
  if (isWithdrawnComponent(work)) return entries;
  if (entries.some((v) => v.id === work.id))
    return entries.filter((v) => v.id !== work.id);
  // Public metadata only; never serialize package paths, private settings or tokens.
  const { id, name, version, author, summary, category, covers, available } =
    work;
  return [
    { id, name, version, author, summary, category, covers, available },
    ...entries,
  ].slice(0, 200);
}
export function publicationCandidates(items, provenance, owned) {
  if (!Array.isArray(provenance?.reservedIds) || !provenance.downloaded) return [];
  const candidates = new Map();
  for (const item of items) {
    for (const source of item.sourceAlternatives || [item]) {
      const {id, libraryPath} = source;
      if (!source.isLocal || !libraryPath || source.isBundledCopy || isWithdrawnComponent(source)
          || !/^[a-z][a-z0-9_-]{0,43}$/.test(id || "") || /^(official-|hachimo-)/.test(id)
          || provenance.reservedIds.includes(id)
          || (Object.hasOwn(provenance.downloaded, id) && !Object.hasOwn(owned, id))) continue;
      candidates.set(libraryPath, source);
    }
  }
  return [...candidates.values()];
}

export function publicationReceiptError(receipt, id, version) {
  if (receipt?.canPublish === false) return receipt.warning || "社区未通过此组件的发布预检。";
  if (receipt?.serverChecked !== true || receipt.canPublish !== true)
    return "尚未取得社区预检通过回执，请重新检查。";
  if (receipt.id !== id || !receipt.version || (version && receipt.version !== version)
      || !/^[a-f0-9]{64}$/.test(receipt.contentHash || "") || !Array.isArray(receipt.files)
      || !receipt.files.length || !receipt.files.every(name => typeof name === "string"))
    return "预检回执与所选本地组件不匹配，请重新检查。";
  return "";
}

export function canUnlistPublication(work) {
  return Boolean(work?.published?.available === true && work?.published?.official !== true);
}

export function isAuthorUnlistedPublication(work) {
  return Boolean(
    work?.published?.available === false &&
      (work.published.canRepublish === true || work.published.unlistedBy === "author"),
  );
}

export function isAdminUnlistedPublication(work) {
  return Boolean(work?.published?.available === false && !isAuthorUnlistedPublication(work));
}

export function publicationStatus(work) {
  if (work.status === "pending") return "待审核";
  if (work.published?.available === false) {
    if (work.status === "rejected" && work.afterUnlist === true && isAuthorUnlistedPublication(work)) {
      return "需修改";
    }
    return "已下架";
  }
  if (work.status === "rejected") return "需修改";
  if (work.status === "withdrawn") return "已下架";
  return work.available ? "已上架" : "已下架";
}

export function publicationStatusTone(work) {
  const label = publicationStatus(work);
  if (label === "已上架") return "approved";
  if (label === "待审核") return "pending";
  if (label === "需修改") return "rejected";
  return "unlisted";
}

export function publicationDisplayVersion(work) {
  if (publicationStatus(work) === "已下架" && work?.published?.version) {
    return work.published.version;
  }
  return work?.version || "";
}

export function publicationSubtitle(work) {
  if (work?.published?.available === true && work.status !== "approved") {
    return `公开版本仍为 ${work.published.version}`;
  }
  if (work?.published?.available === false) {
    if (isAuthorUnlistedPublication(work)) {
      if (work.status === "pending") {
        return `原版本 ${work.published.version} 已下架，新版本审核通过后将重新上架`;
      }
      if (work.status === "rejected" && work.afterUnlist === true) {
        return `原版本 ${work.published.version} 已下架，修改后可重新提交审核上架`;
      }
      return `已下架，可提交高于 ${work.published.version} 的版本重新审核上架`;
    }
    return "作品已下架，如需恢复请联系开发者";
  }
  return work?.summary || "";
}

export function publicationReviewFeedback(work) {
  if (!work?.reviewReason || work.status === "withdrawn") return "";
  if (work.published?.available === false && !work.afterUnlist) return "";
  return work.reviewReason;
}

export function unlistConfirmDescription(work) {
  if (work?.status === "pending") {
    const liveVersion = work.published?.version || work.version;
    return `下架后，已公开的 ${liveVersion} 将从社区广场和设备目录移除，不再提供新下载，同时取消当前待审核的 ${work.version} 更新。其他用户已下载的本地副本不受影响。后续如需重新上架，可提交更高版本重新审核。`;
  }
  return "下架后，该组件将从社区广场和设备目录移除，不再提供新下载；其他用户已下载的本地副本不受影响。后续如需重新上架，可提交更高版本重新审核。";
}
export function readableBytes(bytes) {
  return Number(bytes) >= 1048576
    ? `${(bytes / 1048576).toFixed(1)} MB`
    : `${Math.max(1, Math.round(Number(bytes || 0) / 1024))} KB`;
}

// An older service can return a separately authored card summary.
export function publicationDescription(work) {
  const summary = (work?.summary || "").trim();
  const description = (work?.description || "").trim();
  if (!summary || description.startsWith(summary)) return description;
  return description ? summary + "\n\n" + description : summary;
}
