// The Node parity suite for one build: every case's stream equals the native CLI's.

import assert from "node:assert/strict";
import { test } from "node:test";
import { createEncoder, init, loadedBuild, presetDefaults } from "../../dist/node.js";
import { encodeAll, keyintOf, nalTableError, optionsOf, parityCases, rateOf, typeOf } from "./cases.mjs";
import { cliStream, firstDifference, toLengthPrefixed } from "./cli.mjs";

export function parity(build) {
  test(`the ${build} module loads`, async () => {
    assert.equal(await init(build), build);
    assert.equal(loadedBuild(), build);
  });

  for (const k of parityCases()) {
    test(`${build}: ${k.name} is byte-identical to the CLI`, async () => {
      await init(build);
      const enc = await createEncoder(optionsOf(k));
      const { stream, parts, infos } = encodeAll(enc, k.frames);
      const bframes = (await presetDefaults(k.preset)).bframes;
      const rest = enc.flush();
      enc.free();
      if (bframes === 0 || keyintOf(k) === 1) assert.deepEqual(rest, new Uint8Array(0), "nothing delayed");
      const all = new Uint8Array(stream.length + rest.length);
      all.set(stream);
      all.set(rest, stream.length);
      const cli = cliStream({ width: k.width, height: k.height, fps: k.fps, csp: k.cliCsp, preset: k.preset, rate: rateOf(k), keyint: keyintOf(k), frames: k.cliFrames });
      const expected = k.annexb ? cli : toLengthPrefixed(cli);
      const at = firstDifference(all, expected);
      assert.equal(at, -1, `streams differ at byte ${at} (module ${all.length} bytes, CLI ${expected.length})`);
      const rate = rateOf(k);
      parts.forEach((p, i) => {
        // Without B pictures frame i comes back from call i; with them, late (design 18):
        // empty while waiting, then in decoding order, the order conformance_b checks.
        if (p.length === 0) return assert.ok(bframes > 0, `frame ${i} came back empty`);
        if (bframes === 0) assert.equal(infos[i].type, typeOf(k, i));
        assert.equal(infos[i].keyframe, infos[i].type === "IDR");
        if (rate.qp !== undefined) {
          // The CQP is the P QP; I pictures are round(6 log2 1.40) = 3 lower, at least 1; B
          // pictures round(6 log2 1.60) = 4 higher, at most 51.
          const want = { P: rate.qp, B: Math.min(rate.qp + 4, 51) }[infos[i].type] ?? Math.max(rate.qp - 3, 1);
          assert.equal(infos[i].qp, want);
        } else {
          assert.ok(infos[i].qp >= 1 && infos[i].qp <= 51, `qp ${infos[i].qp}`);
        }
        assert.equal(nalTableError(infos[i], p, k.annexb), null);
      });
    });
  }
}
