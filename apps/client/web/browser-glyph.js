const MONO_ALPHA_THRESHOLD = 32;
const MONO_CHANNEL_SPREAD = 12;
const MONO_WHITE_FLOOR = 220;

const FALLBACK_STACK =
  '"Apple Symbols", "Segoe UI Symbol", "Noto Sans Symbols 2", "DejaVu Sans", "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", "PingFang SC", "Hiragino Sans", monospace';

function fontSpec(px, bold, italic) {
  const style = italic ? "italic " : "";
  const weight = bold ? "700 " : "400 ";
  return `${style}${weight}${px}px ${FALLBACK_STACK}`;
}

export function extractGlyph(rgba, canvasWidth, canvasHeight, penX, baselineY) {
  let minX = canvasWidth;
  let minY = canvasHeight;
  let maxX = -1;
  let maxY = -1;
  let color = false;

  for (let y = 0; y < canvasHeight; y += 1) {
    const row = y * canvasWidth * 4;
    for (let x = 0; x < canvasWidth; x += 1) {
      const idx = row + x * 4;
      const a = rgba[idx + 3];
      if (a === 0) continue;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
      if (!color && a >= MONO_ALPHA_THRESHOLD) {
        const r = rgba[idx];
        const g = rgba[idx + 1];
        const b = rgba[idx + 2];
        const hi = Math.max(r, g, b);
        const lo = Math.min(r, g, b);
        if (hi - lo > MONO_CHANNEL_SPREAD || lo < MONO_WHITE_FLOOR) {
          color = true;
        }
      }
    }
  }

  if (maxX < minX || maxY < minY) return null;

  const width = maxX - minX + 1;
  const height = maxY - minY + 1;
  const bytes = new Uint8Array(color ? width * height * 4 : width * height);

  if (color) {
    let dst = 0;
    for (let y = minY; y <= maxY; y += 1) {
      const row = y * canvasWidth * 4;
      for (let x = minX; x <= maxX; x += 1) {
        const src = row + x * 4;
        bytes[dst] = rgba[src];
        bytes[dst + 1] = rgba[src + 1];
        bytes[dst + 2] = rgba[src + 2];
        bytes[dst + 3] = rgba[src + 3];
        dst += 4;
      }
    }
  } else {
    let dst = 0;
    for (let y = minY; y <= maxY; y += 1) {
      const row = y * canvasWidth * 4;
      for (let x = minX; x <= maxX; x += 1) {
        bytes[dst] = rgba[row + x * 4 + 3];
        dst += 1;
      }
    }
  }

  return {
    width,
    height,
    left: minX - penX,
    top: baselineY - minY,
    color,
    bytes,
  };
}

export function browserGlyph(doc) {
  let canvas = null;
  let ctx = null;

  function ensureContext() {
    if (ctx) return ctx;
    if (!doc) return null;
    canvas = doc.createElement("canvas");
    ctx = canvas.getContext("2d", { willReadFrequently: true });
    return ctx;
  }

  return {
    measure(px, bold, italic, text) {
      const context = ensureContext();
      if (!context || !text) return 0;
      context.font = fontSpec(px, bold, italic);
      return context.measureText(text).width || 0;
    },

    rasterize(px, bold, italic, text, offset) {
      const context = ensureContext();
      if (!context || !canvas || !text) return null;
      const spec = fontSpec(px, bold, italic);
      context.font = spec;
      const measured = Math.ceil(context.measureText(text).width || px);
      const pad = Math.max(4, Math.ceil(px));
      const width = Math.max(measured + pad * 2, Math.ceil(px * 3));
      const height = Math.max(Math.ceil(px * 3), 16);
      if (canvas.width < width) canvas.width = width;
      if (canvas.height < height) canvas.height = height;
      const penX = pad;
      const baselineY = Math.ceil(px * 2);

      context.clearRect(0, 0, width, height);
      context.font = spec;
      context.fillStyle = "#ffffff";
      context.textBaseline = "alphabetic";
      context.textAlign = "left";
      context.fillText(text, penX + offset, baselineY);

      const image = context.getImageData(0, 0, width, height);
      return extractGlyph(image.data, width, height, penX, baselineY);
    },
  };
}
