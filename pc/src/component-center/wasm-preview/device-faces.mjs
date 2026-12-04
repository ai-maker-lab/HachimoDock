// Both preview paths use the same device bitmaps and 16 px layout metrics.
const decoded = new WeakMap();
export function deviceFaces(fonts) {
  if (decoded.has(fonts)) return decoded.get(fonts);
  const [font16, font32, shared] = fonts.map(font => {
    const lookup = new Uint16Array(65536);
    for (const [start, length, first, sparse] of font.mappings) {
      if (sparse) sparse.forEach((offset, i) => { lookup[start + offset] = first + i; });
      else for (let i = 0; i < length; i++) lookup[start + i] = first + i;
    }
    return { ...font, lookup, bitmap: Uint8Array.from(atob(font.bitmap), c => c.charCodeAt(0)) };
  });
  function advance(cp, nextCp) {
    if (cp === 0xfe0f || cp === 0x200d) return 0;
    const id = font16.lookup[cp];
    const next = font16.lookup[nextCp];
    const { kerning } = font16;
    const l = kerning.left[id], r = kerning.right[next];
    const kern = l && r ? kerning.values[(l - 1) * kerning.columns + r - 1] * kerning.scale >> 4 : 0;
    const base = id ? font16.glyphs[id] : null;
    return base ? ((base[1] + kern + 8) >> 4) || base[2] : cp >= 0x2300 ? 16 : 10;
  }
  function ink(cp, px) {
    const nativeId = px >= 24 ? font32.lookup[cp] : 0;
    const sharedId = shared?.lookup[cp];
    const font = sharedId ? shared : nativeId ? font32 : font16;
    const glyph = font.glyphs[sharedId || nativeId || font16.lookup[cp] || font16.lookup[63]];
    return {font, glyph, em: font === font16 ? 16 : 32};
  }
  const faces = {font16, advance, ink};
  decoded.set(fonts, faces);
  return faces;
}
export function glyphLevel(font, glyph, x, y) {
  const [start, , width, height] = glyph;
  if (x < 0 || y < 0 || x >= width || y >= height) return 0;
  const mask = (1 << font.bpp) - 1;
  const bit = (y * width + x) * font.bpp;
  return ((font.bitmap[start + (bit >>> 3)] >>> (8 - font.bpp - (bit & 7))) & mask) * (255 / mask);
}
