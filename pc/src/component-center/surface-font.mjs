// Alpha masks are shared across previews, independent of foreground or target size.
import {deviceFaces, glyphLevel} from "./wasm-preview/device-faces.mjs";

let loading;
export function loadSurfaceFace() {
  return loading ??= import("virtual:p4-wasm-font").then(({default: fonts}) => {
    const faces = deviceFaces(fonts);
    const masks = [new Map(), new Map()];
    function mask(ink, bold) {
      const cache = masks[bold ? 1 : 0];
      const {font, glyph} = ink;
      if (cache.has(glyph)) return cache.get(glyph);
      const [, , width, height] = glyph;
      if (!width || !height) return null;
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      const context = canvas.getContext("2d");
      const image = context.createImageData(width, height);
      for (let y = 0; y < height; ++y) for (let x = 0; x < width; ++x) {
        const alpha = glyphLevel(font, glyph, x, y);
        image.data[4*(y*width+x)+3] = bold ? Math.min(255, alpha * 1.18) : alpha;
      }
      context.putImageData(image, 0, 0);
      const url = canvas.toDataURL();
      if (cache.size >= 256) cache.delete(cache.keys().next().value);
      cache.set(glyph, url);
      return url;
    }
    return {...faces, mask};
  }).catch(() => { loading = undefined; return null; });
}
