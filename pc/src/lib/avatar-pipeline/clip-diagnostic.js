// Offline triage only. Inspect bounded box headers, never decode, copy the
// payload or export bytes. A structurally complete MP4 can still fail decoding.
const MAX_HEADERS = 2048;
const VIDEO_CODECS = new Map([
  ["avc1", "h264"], ["avc3", "h264"], ["hev1", "hevc"], ["hvc1", "hevc"],
  ["av01", "av1"], ["vp09", "vp9"],
]);
export function probeClip(bytes) {
  const result = { container: "unknown", structure: "unknown", codec: "unknown" };
  try {
    const view = ArrayBuffer.isView(bytes)
      ? new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
      : new DataView(bytes);
    const end = view.byteLength;
    if (end < 4) return result;
    if (view.getUint32(0) === 0x1a45dfa3) return { ...result, container: "webm" };
    const tag = offset => String.fromCharCode(view.getUint8(offset), view.getUint8(offset+1),
      view.getUint8(offset+2), view.getUint8(offset+3));
    if (end < 8 || !["ftyp","styp","free","moov","mdat","wide"].includes(tag(4))) {
      // Error documents can arrive with an HTTP success status. No snippets leave here.
      let i = view.getUint8(0) === 239 && view.getUint8(1) === 187 && view.getUint8(2) === 191 ? 3 : 0;
      while (i < Math.min(end, 64) && [9,10,13,32].includes(view.getUint8(i))) i++;
      if (i < end && [123,91].includes(view.getUint8(i))) result.container = "json";
      if (i+4 <= end && ["<!do","<htm","<bod","<hea"].includes(tag(i).toLowerCase())) result.container = "html";
      return result;
    }
    result.container = "mp4";
    let remaining = MAX_HEADERS, moov = false, mdat = false;
    // Recurse only along the fixed sample-description path. Do not infer codecs
    // from strings inside an mdat, track name, cover or untrusted metadata.
    const path = ["moov", "trak", "mdia", "minf", "stbl", "stsd"];
    function walk(start, limit, depth) {
      let offset = start;
      while (offset < limit) {
        if (--remaining < 0) return "unknown";
        if (limit-offset < 8) return "truncated";
        const type = tag(offset+4);
        let size = view.getUint32(offset), header = 8;
        if (size === 1) {
          if (limit-offset < 16) return "truncated";
          size = view.getUint32(offset+8) * 2**32 + view.getUint32(offset+12);
          header = 16;
        } else if (size === 0) size = limit-offset;
        if (size < header || size > limit-offset) return "truncated";
        if (!depth && type === "mdat" && size > header) mdat = true;
        if (!depth && type === "moov" && size > header) moov = true;
        if (depth === path.length && VIDEO_CODECS.has(type)) {
          result.codec = VIDEO_CODECS.get(type);
        } else if (type === path[depth]) {
          const child = offset + header + (type === "stsd" ? 8 : 0);
          if (child > offset+size) return "truncated";
          const state = walk(child, offset+size, depth+1);
          if (state !== "complete") return state;
        }
        offset += size;
      }
      return "complete";
    }
    result.structure = walk(0, end, 0);
    if (result.structure === "complete" && !(mdat && moov)) result.structure = "missing_boxes";
    return result;
  } catch {
    return result; // Diagnostics must not replace the original exception.
  }
}
