import coverage from "../../skills/petui/contracts/device-text-coverage.json";

const bitmap = new Uint8Array(65536);
for (const [first, last] of coverage.ranges) bitmap.fill(1, first, last + 1);
const extra = new Set(coverage.appSymbols);
const fields = new Set(coverage.fields);

export function missingDeviceGlyphs(text, wasm = false) {
  return [...new Set(Array.from(text).filter(ch => {
    const cp = ch.codePointAt(0);
    return !bitmap[cp] && !(wasm ? cp === 0xfe0f || cp === 0x200d : extra.has(cp)) && !/[\r\n\t]/.test(ch);
  }))];
}

export function missingDashboardGlyphs(dashboard) {
  const missing = new Set();
  function visit(value) {
    for (const [key, child] of Object.entries(value || {})) {
      if (typeof child === "string" && fields.has(key)) {
        for (const ch of missingDeviceGlyphs(child)) missing.add(ch);
      } else if (key === "texts" && Array.isArray(child)) {
        for (const entry of child) if (typeof entry === "string") {
          for (const ch of missingDeviceGlyphs(entry)) missing.add(ch);
        }
      } else if (child && typeof child === "object") visit(child);
    }
  }
  visit(dashboard);
  return [...missing].slice(0, 16).join(" ");
}
