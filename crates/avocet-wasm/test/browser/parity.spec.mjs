// In Chromium and WebKit, for both builds: every parity case's stream equals the native
// CLI's, and errors are AvocetErrors.

import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { optionsOf, parityCases, typeOf } from "../support/cases.mjs";

const CASES = parityCases().map((k, i) => ({
  index: i,
  name: k.name,
  opts: optionsOf(k),
  types: k.frames.map((_, f) => typeOf(k, f)),
}));

/** In the page: loads `build`, encodes /data/<index>.in frame by frame, returns base64. */
async function encodeInPage({ build, index, opts, types }) {
  const avocet = await import("/dist/browser.js");
  await avocet.init(build);
  const input = new Uint8Array(await (await fetch(`/data/${index}.in`)).arrayBuffer());
  const enc = await avocet.createEncoder(opts);
  // With B pictures (design 18) frames come back late, in decoding order: only the types of
  // a row without them follow frame by frame.
  const delays = (await avocet.presetDefaults(opts.preset)).bframes > 0 && opts.keyint !== 1;
  const parts = [];
  for (let at = 0, f = 0; at < input.length; at += enc.frameLength, f++) {
    const part = enc.encode(input.subarray(at, at + enc.frameLength));
    parts.push(part);
    const got = enc.lastFrame();
    if (!delays && got.type !== types[f]) throw new Error(`frame ${f}: ${got.type}, expected ${types[f]}`);
    if (part.length > 0 && got.keyframe !== (got.type === "IDR")) throw new Error(`frame ${f}: keyframe ${got.keyframe}`);
  }
  parts.push(enc.flush());
  enc.free();
  let binary = "";
  for (const p of parts) for (let i = 0; i < p.length; i += 0x8000) binary += String.fromCharCode(...p.subarray(i, i + 0x8000));
  return { loaded: avocet.loadedBuild(), stream: btoa(binary) };
}

for (const build of ["simd128", "scalar"]) {
  for (const k of CASES) {
    test(`${build}: ${k.name} is byte-identical to the CLI`, async ({ page }) => {
      await page.goto("/test/browser/page.html");
      const got = await page.evaluate(encodeInPage, { build, index: k.index, opts: k.opts, types: k.types });
      expect(got.loaded).toBe(build);
      const expected = readFileSync(join(process.env.AVOCET_WASM_TEST_DATA, `${k.index}.cli`));
      const stream = Buffer.from(got.stream, "base64");
      expect(stream.length).toBe(expected.length);
      expect(stream.equals(expected)).toBe(true);
    });
  }
}

test("auto loads the simd128 build", async ({ page }) => {
  await page.goto("/test/browser/page.html");
  const build = await page.evaluate(async () => (await import("/dist/browser.js")).init("auto"));
  expect(build).toBe("simd128");
});

test("errors are AvocetErrors with their codes", async ({ page }) => {
  await page.goto("/test/browser/page.html");
  const results = await page.evaluate(async () => {
    const avocet = await import("/dist/browser.js");
    const good = { width: 64, height: 48, fps: [25, 1], input: "i420", preset: "ultrafast", rate: { qp: 26 }, keyint: 1, annexb: true };
    const attempt = async (fn) => {
      try {
        await fn();
        return "no error";
      } catch (e) {
        return `${e instanceof avocet.AvocetError}:${e.name}:${e.code}`;
      }
    };
    const enc = await avocet.createEncoder(good);
    const out = {
      odd: await attempt(() => avocet.createEncoder({ ...good, width: 63 })),
      preset: await attempt(() => avocet.createEncoder({ ...good, preset: "turbo" })),
      missing: await attempt(() => avocet.createEncoder({ ...good, annexb: undefined })),
      noLevel: await attempt(() => avocet.createEncoder({ ...good, width: 16384, height: 16384 })),
      size: await attempt(() => enc.encode(new Uint8Array(10))),
      clamped: await attempt(() => enc.encode(new Uint8ClampedArray(enc.frameLength))),
    };
    enc.free();
    out.freed = await attempt(() => enc.headers());
    return out;
  });
  expect(results).toEqual({
    odd: "true:AvocetError:odd-dimension",
    preset: "true:AvocetError:unknown-preset",
    missing: "true:AvocetError:invalid-option",
    noLevel: "true:AvocetError:no-level-fits",
    size: "true:AvocetError:frame-size",
    clamped: "no error",
    freed: "true:AvocetError:freed",
  });
});
