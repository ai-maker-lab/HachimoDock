// Only render the host's typed link metadata. A component cannot supply UI
// markup, a grant command, or a different field in a confirmation message.
export const linkStates = Object.freeze({
  locked: "未授权", offline: "等待来源更新", stale: "数据已过期", ready: "可用",
});

export function confirmFieldLink(link, offer, receiver) {
  if (link.state !== "locked" || link.component !== offer?.component ||
      link.field !== offer?.field || link.unit !== offer?.unit ||
      !/^[a-f0-9]{16}$/.test(offer?.sourceHash ?? "") ||
      !Number.isInteger(offer.ttlSec) || offer.ttlSec < 1 || offer.ttlSec > 3600) {
    throw new Error("来源或有效期已变化，请刷新后再核对。");
  }
  return {
    title: "允许本次会话共享一个整数？",
    description: `允许 ${receiver} 读取 ${link.component} 的 ${link.field}（${link.unit}）及采样时间，结果可显示在设备上。数值在 ${offer.ttlSec} 秒后过期。授权在任一组件停用、更新或客户端退出时失效。`,
    confirmLabel: "允许本次共享",
    args: { alias: link.alias, sourceHash: offer.sourceHash },
  };
}

// On a lost connection keep just enough information to revoke an existing
// grant. A computed label, mixed-owner variable or action context can embed
// the old value, so discard the whole projection rather than one binding.
export function visibleFieldSnapshot(snapshot, fresh) {
  if (!snapshot?.fieldLinks?.length || fresh) return snapshot;
  return { service:"composition", enabled:false, fieldLinks:snapshot.fieldLinks,
    permissions:snapshot.permissions, waitingForSnapshot:true };
}
