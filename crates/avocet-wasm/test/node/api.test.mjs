// The API around the stream: loader choice, headers, avcC, lastFrame, copies, types.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as avocet from "../../dist/node.js";
import { syntheticI420, syntheticRgba } from "../support/media.mjs";

const OPTS = { width: 64, height: 48, fps: [25, 1], input: "i420", preset: "ultrafast", rate: { qp: 26 }, keyint: 1, annexb: true };

test("the loader picks simd128 when the probe validates, scalar otherwise", async () => {
  assert.equal(avocet.chooseBuild(() => true), "simd128");
  assert.equal(avocet.chooseBuild(() => false), "scalar");
  assert.equal(avocet.chooseBuild((b) => b === avocet.SIMD_PROBE), "simd128");
  assert.equal(WebAssembly.validate(avocet.SIMD_PROBE), true);
  assert.equal(await avocet.init("auto"), "simd128");
});

test("the probe is invalid without its v128 type and instruction", () => {
  const p = new Uint8Array(avocet.SIMD_PROBE);
  p[14] = 0x7f; // result type i32: the v128.const no longer type-checks
  assert.equal(WebAssembly.validate(p), false);
});

test("the glue never resolves a module itself (bundlers would look for a missing file)", () => {
  const glue = readFileSync(new URL("../../dist/glue.js", import.meta.url), "utf8");
  assert.equal(glue.includes("import.meta.url"), false);
  assert.equal(glue.includes("_bg.wasm"), false);
});

test("the .d.ts union lists exactly the module's error codes", async () => {
  const dts = readFileSync(new URL("../../dist/index.d.ts", import.meta.url), "utf8");
  const union = dts.match(/export type AvocetErrorCode =([^;]+);/)[1];
  const listed = [...union.matchAll(/"([a-z-]+)"/g)].map((m) => m[1]);
  assert.deepEqual(listed, await avocet.errorCodes());
});

test("headers are the first frame's SPS, PPS and SEI", async () => {
  const enc = await avocet.createEncoder(OPTS);
  const hdr = enc.headers();
  const first = enc.encode(syntheticI420(64, 48, 0));
  assert.deepEqual(first.subarray(0, hdr.length), hdr);
  assert.deepEqual(enc.lastFrame().nals.slice(0, 3).map((n) => n.type), [7, 8, 6]);
  assert.equal(enc.lastFrame().nals[3].type, 5);
  enc.free();
});

test("encode returns a copy that later calls leave alone", async () => {
  const enc = await avocet.createEncoder(OPTS);
  const a = enc.encode(syntheticI420(64, 48, 0));
  const keep = a.slice();
  enc.encode(syntheticI420(64, 48, 1));
  assert.deepEqual(a, keep);
  assert.notEqual(a.buffer, enc.headers().buffer);
  enc.free();
});

test("lastFrame is null before the first frame", async () => {
  const enc = await avocet.createEncoder(OPTS);
  assert.equal(enc.lastFrame(), null);
  enc.free();
});

test("decoderConfig is the avcC of the stream's SPS and PPS", async () => {
  const enc = await avocet.createEncoder({ ...OPTS, annexb: false });
  const hdr = enc.headers();
  const sps = hdr.subarray(4, 4 + new DataView(hdr.buffer).getUint32(0));
  const ppsAt = 4 + sps.length;
  const pps = hdr.subarray(ppsAt + 4, ppsAt + 4 + new DataView(hdr.buffer).getUint32(ppsAt));
  const avcc = enc.decoderConfig();
  assert.deepEqual([...avcc.subarray(0, 6)], [1, sps[1], sps[2], sps[3], 0xff, 0xe1]);
  assert.equal((avcc[6] << 8) | avcc[7], sps.length);
  assert.deepEqual(avcc.subarray(8, 8 + sps.length), sps);
  const p = 8 + sps.length;
  assert.equal(avcc[p], 1);
  assert.equal((avcc[p + 1] << 8) | avcc[p + 2], pps.length);
  assert.deepEqual(avcc.subarray(p + 3), pps);
  enc.free();
});

test("Uint8ClampedArray input (getImageData) encodes like Uint8Array", async () => {
  const opts = { ...OPTS, input: "rgba" };
  const frame = syntheticRgba(64, 48, 0);
  const a = await avocet.createEncoder(opts);
  const b = await avocet.createEncoder(opts);
  assert.deepEqual(a.encode(new Uint8ClampedArray(frame.buffer)), b.encode(frame));
  a.free();
  b.free();
});

test("a subarray view encodes its own bytes only", async () => {
  const frame = syntheticI420(64, 48, 0);
  const padded = new Uint8Array(frame.length + 32);
  padded.set(frame, 16);
  const a = await avocet.createEncoder(OPTS);
  const b = await avocet.createEncoder(OPTS);
  assert.deepEqual(a.encode(padded.subarray(16, 16 + frame.length)), b.encode(frame));
  a.free();
  b.free();
});

test("frameLength is the packed size of each layout", async () => {
  for (const [input, len] of [["i420", 4608], ["nv12", 4608], ["rgba", 12288], ["bgra", 12288]]) {
    const enc = await avocet.createEncoder({ ...OPTS, input });
    assert.equal(enc.frameLength, len, input);
    enc.free();
  }
});

test("presetDefaults returns the preset table row", async () => {
  assert.deepEqual(await avocet.presetDefaults("ultrafast"), {
    preset: "ultrafast",
    entropy: "cavlc",
    intra4x4: true,
    deblock: null,
    slices: 1,
    chromaQpOffset: 0,
    keyint: 250,
    scenecut: 0,
    bframes: 1,
    aqStrength: null,
  });
  const medium = await avocet.presetDefaults("medium");
  assert.equal(medium.entropy, "cabac");
  assert.equal(medium.scenecut, 40);
  assert.equal(medium.aqStrength, 1);
  assert.deepEqual(medium.deblock, { alpha: 0, beta: 0 });
  assert.equal(medium.bframes, 0, "design 18: only the measured rows code B pictures");
});

test("a keyint above 1 codes P and B frames after the IDR, late, and flush ends them", async () => {
  for (const keyint of [250, "infinite"]) {
    const enc = await avocet.createEncoder({ ...OPTS, keyint });
    const kinds = [0, 1, 2, 3].map((i) => {
      const out = enc.encode(syntheticI420(64, 48, i));
      return out.length === 0 ? null : enc.lastFrame().type;
    });
    // Frame 1 waits for frame 2 (P); B 1 comes out on the next call; frame 3 waits.
    assert.deepEqual(kinds, ["IDR", null, "P", "B"], `keyint ${keyint}`);
    assert.ok(enc.flush().length > 0, "flush codes frame 3");
    assert.equal(enc.lastFrame().type, "P", "the last frame is an anchor");
    assert.equal(enc.flush().length, 0, "nothing is left");
  }
});

test("qp 0 is lossless: High 4:4:4 Predictive in the SPS", async () => {
  const enc = await avocet.createEncoder({ ...OPTS, rate: { qp: 0 } });
  const out = enc.encode(syntheticI420(64, 48, 0));
  const sps = enc.lastFrame().nals.find((n) => n.type === 7);
  // Annex B: a 4-byte start code, the NAL header, then profile_idc.
  assert.equal(out[sps.offset + 5], 244);
});

test("the optional tunings, omitted or undefined, code the preset's stream", async () => {
  const opts = { ...OPTS, preset: "medium", rate: { crf: 30 }, keyint: 4 };
  const stream = async (o) => {
    const enc = await avocet.createEncoder(o);
    const parts = [0, 1, 2, 3, 4, 5].map((i) => enc.encode(syntheticI420(64, 48, i)));
    parts.push(enc.flush());
    enc.free();
    return Buffer.concat(parts);
  };
  const plain = await stream(opts);
  assert.deepEqual(await stream({ ...opts, tune: undefined, aqMode: undefined, aqStrength: undefined }), plain);
  assert.notDeepEqual(await stream({ ...opts, aqMode: 0 }), plain, "aqMode 0 reaches the encoder");
});
