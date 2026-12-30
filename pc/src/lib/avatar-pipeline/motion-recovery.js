// A confirmed bad pose is evidence about one candidate image, not about the
// approved character. Never use a rejected image as a video input.
export function canDriveFromReference(session) {
  return session?.automatic === true && session.distinctStartFrames === true &&
    session.config?.provider === "volcengine" && session.referenceApproved === true &&
    session.referenceQuality?.pass !== false && !!session.reference?.bytes?.byteLength &&
    !!session.reference.dataUrl;
}

export function canRepairClip(action) {
  return action?.reviewMotion === true && !action.validated &&
    action.motionQuality?.pass === false && !!action.videoBytes?.byteLength &&
    !!action.taskId && !action.deferred;
}

// An ungraded legacy rejection or an inconclusive review keeps the original
// clip available for a manual decision. Neither authorizes a new paid request.
export function canAutoRepairClip(action) {
  if (!canRepairClip(action)) return false;
  const {issues, localFailure, motionAssessment, motionOnly} = action.motionQuality;
  if (!Array.isArray(issues) || !issues.length || issues.some(s => typeof s !== "string" || !s.trim())) return false;
  if (localFailure === true) return motionAssessment === undefined && motionOnly === undefined;
  return (motionAssessment === "missing" && motionOnly === true) ||
    (motionAssessment === "defect" && motionOnly === false);
}

export function motionRepairFamilies(session) {
  if (!canDriveFromReference(session) || session.finished || session.dismissed ||
      ["converting", "conversion_failed"].includes(session.phase)) return [];
  const ids = session.manifest?.entries?.map(entry => entry.family) || [];
  // Before the trial is approved, a repair may only target the trial itself.
  return (session.trialApproved ? ids : ids.slice(0, 1)).filter(id => canRepairClip(session.actions?.[id]));
}

// A completed, rejected video starts a NEW transaction. Keep the old bytes
// recoverable through cancellation, a failed write, or a lost submit receipt.
// A poll, an ambiguous submission, or a review transport error cannot enter here.
export function reserveClipRepair(action) {
  if (!canRepairClip(action)) throw new Error("动作状态已变化，请刷新后再确认。");
  return {
    useReferenceMotion: true,
    reviewMotion: true,
    motionAttempt: (action.motionAttempt || 0) + 1,
    rejectedClip: {
      taskId: action.taskId,
      videoBytes: action.videoBytes,
      verdict: action.motionQuality,
    },
  };
}
