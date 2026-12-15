import assert from "node:assert/strict";
import test from "node:test";
import { extractGlyph } from "./web/browser-glyph.js";

test("extractGlyph trims monochrome white ink into an alpha mask with baseline offsets", () => {
  const width = 8;
  const height = 8;
  const rgba = new Uint8ClampedArray(width * height * 4);
  const put = (x, y, r, g, b, a) => {
    const i = (y * width + x) * 4;
    rgba[i] = r;
    rgba[i + 1] = g;
    rgba[i + 2] = b;
    rgba[i + 3] = a;
  };
  put(3, 2, 255, 255, 255, 120);
  put(4, 2, 255, 255, 255, 255);
  put(4, 3, 254, 255, 253, 200);

  const glyph = extractGlyph(rgba, width, height, 2, 6);
  assert.ok(glyph);
  assert.equal(glyph.color, false);
  assert.equal(glyph.width, 2);
  assert.equal(glyph.height, 2);
  assert.equal(glyph.left, 1);
  assert.equal(glyph.top, 4);
  assert.deepEqual([...glyph.bytes], [120, 255, 0, 200]);
});

test("extractGlyph preserves full RGBA for colored emoji ink", () => {
  const width = 6;
  const height = 6;
  const rgba = new Uint8ClampedArray(width * height * 4);
  const i = (2 * width + 3) * 4;
  rgba[i] = 240;
  rgba[i + 1] = 160;
  rgba[i + 2] = 40;
  rgba[i + 3] = 255;

  const glyph = extractGlyph(rgba, width, height, 1, 5);
  assert.ok(glyph);
  assert.equal(glyph.color, true);
  assert.equal(glyph.width, 1);
  assert.equal(glyph.height, 1);
  assert.equal(glyph.left, 2);
  assert.equal(glyph.top, 3);
  assert.deepEqual([...glyph.bytes], [240, 160, 40, 255]);
});

test("extractGlyph returns null for blank cells", () => {
  const rgba = new Uint8ClampedArray(4 * 4 * 4);
  assert.equal(extractGlyph(rgba, 4, 4, 1, 3), null);
});
