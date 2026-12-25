// Every error path throws an AvocetError with its code.

import assert from "node:assert/strict";
import { test } from "node:test";
import { AvocetError, createEncoder, init, presetDefaults } from "../../dist/node.js";

const GOOD = {
  width: 64,
  height: 48,
  fps: [25, 1],
  input: "i420",
  preset: "ultrafast",
  rate: { qp: 26 },
  keyint: 1,
  annexb: true,
};

/** Asserts that `fn` rejects or throws an AvocetError with `code`. */
async function throwsCode(code, fn) {
  let caught = null;
  try {
    await fn();
  } catch (e) {
    caught = e;
  }
  assert.ok(caught instanceof AvocetError, `expected an AvocetError, got ${caught}`);
  assert.equal(caught.name, "AvocetError");
  assert.equal(caught.code, code, caught.message);
  assert.ok(caught.message.length > 0);
  return caught;
}

const without = (key) => Object.fromEntries(Object.entries(GOOD).filter(([k]) => k !== key));

const OPTION_CASES = [
  ["invalid-option", "options not an object", null],
  ["invalid-option", "width missing", without("width")],
  ["invalid-option", "annexb missing", without("annexb")],
  ["invalid-option", "an unknown option", { ...GOOD, keyInt: 1 }],
  ["invalid-option", "width a string", { ...GOOD, width: "64" }],
  ["invalid-option", "width not an integer", { ...GOOD, width: 64.5 }],
  ["invalid-option", "width negative", { ...GOOD, width: -64 }],
  ["invalid-option", "fps not a pair", { ...GOOD, fps: [25] }],
  ["invalid-option", "two rate kinds", { ...GOOD, rate: { qp: 26, crf: 23 } }],
  ["invalid-option", "no rate kind", { ...GOOD, rate: {} }],
  ["invalid-option", "vbvKbit without bitrateKbps", { ...GOOD, rate: { qp: 26, vbvKbit: 100 } }],
  ["invalid-option", "qp not an integer", { ...GOOD, rate: { qp: 26.5 } }],
  ["invalid-option", "crf not finite", { ...GOOD, rate: { crf: Infinity } }],
  ["invalid-option", "keyint a word", { ...GOOD, keyint: "never" }],
  ["invalid-option", "annexb a number", { ...GOOD, annexb: 1 }],
  ["unknown-preset", "a preset index", { ...GOOD, preset: "0" }],
  ["unknown-preset", "a capitalised preset", { ...GOOD, preset: "Ultrafast" }],
  ["unknown-input", "an x264 colourspace outside the four", { ...GOOD, input: "yv12" }],
  ["odd-dimension", "odd width", { ...GOOD, width: 63 }],
  ["zero-dimension", "zero height", { ...GOOD, height: 0 }],
  ["zero-fps", "zero fps denominator", { ...GOOD, fps: [25, 0] }],
  ["out-of-range", "negative qp", { ...GOOD, rate: { qp: -1 } }],
  ["no-level-fits", "a picture beyond every level", { ...GOOD, width: 16384, height: 16384 }],
  ["invalid-option", "tune not a string", { ...GOOD, tune: 1 }],
  ["unknown-tune", "an unknown tune", { ...GOOD, tune: "cinema" }],
  ["unknown-tune", "a capitalised tune", { ...GOOD, tune: "PSNR" }],
  ["invalid-option", "two psy tunes", { ...GOOD, tune: "film,grain" }],
  ["invalid-option", "aqMode a string", { ...GOOD, aqMode: "1" }],
  ["invalid-option", "aqMode not an integer", { ...GOOD, aqMode: 1.5 }],
  ["out-of-range", "aqMode 4", { ...GOOD, aqMode: 4 }],
  ["invalid-option", "aqStrength not finite", { ...GOOD, aqStrength: NaN }],
  ["out-of-range", "aqStrength negative", { ...GOOD, aqStrength: -0.5 }],
];

for (const [code, what, opts] of OPTION_CASES) {
  test(`createEncoder: ${what} is ${code}`, async () => {
    await throwsCode(code, () => createEncoder(opts));
  });
}

test("the loader refuses an unknown build and a second, different build", async () => {
  await throwsCode("invalid-option", () => init("sse2"));
  const loaded = await init("auto");
  assert.equal(await init(loaded), loaded);
  await throwsCode("invalid-option", () => init(loaded === "simd128" ? "scalar" : "simd128"));
});

test("encode: a frame of the wrong size or type", async () => {
  const enc = await createEncoder(GOOD);
  await throwsCode("frame-size", () => enc.encode(new Uint8Array(enc.frameLength - 1)));
  await throwsCode("frame-size", () => enc.encode(new Uint8Array(enc.frameLength + 1)));
  await throwsCode("invalid-option", () => enc.encode(new Uint16Array(enc.frameLength)));
  await throwsCode("invalid-option", () => enc.encode([1, 2, 3]));
  enc.encode(new Uint8Array(enc.frameLength));
  enc.free();
});

test("every call after free is freed", async () => {
  const enc = await createEncoder(GOOD);
  enc.free();
  for (const call of ["headers", "flush", "decoderConfig", "lastFrame", "free"]) {
    await throwsCode("freed", () => enc[call]());
  }
  await throwsCode("freed", () => enc.encode(new Uint8Array(enc.frameLength)));
});

test("presetDefaults: unknown names", async () => {
  await throwsCode("unknown-preset", () => presetDefaults("turbo"));
  await throwsCode("invalid-option", () => presetDefaults(3));
});
