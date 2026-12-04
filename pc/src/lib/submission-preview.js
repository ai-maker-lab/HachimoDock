// Resolve only the requested asset. A name match is never proof of identity.
export async function readSubmissionPreview(hash, family, records, read, active) {
  if (!/^[a-f0-9]{64}$/.test(hash)) return null;
  for (const record of records) {
    if (!/^[a-zA-Z0-9_-]+$/.test(record.id)) continue;
    const dir = "custom-appearances/" + record.id + "/";
    const paths = family
      ? [record.families?.find(item => item.family === family)?.videoPath]
      : [dir + "submission-cover.jpg", record.source_preview, record.source_image];
    for (const path of new Set(paths)) {
      if (!active()) return null;
      if (!path?.startsWith(dir) || path.includes("..") || path.includes("\\")) continue;
      try {
        const bytes = await read(path);
        if (!active()) return null;
        const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
        if (Array.from(digest, byte => byte.toString(16).padStart(2, "0")).join("") === hash) return bytes;
      } catch { /* A removed or changed local asset can be skipped. */ }
    }
  }
  return null;
}
