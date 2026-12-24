// Writes each parity case's frames and the CLI's stream into the data directory, and
// returns the teardown that deletes it.

import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { keyintOf, parityCases, rateOf } from "../support/cases.mjs";
import { cliStream, toLengthPrefixed } from "../support/cli.mjs";

export default function setup() {
  const dir = process.env.AVOCET_WASM_TEST_DATA;
  parityCases().forEach((k, i) => {
    const cli = cliStream({ width: k.width, height: k.height, fps: k.fps, csp: k.cliCsp, preset: k.preset, rate: rateOf(k), keyint: keyintOf(k), frames: k.cliFrames });
    writeFileSync(join(dir, `${i}.in`), Buffer.concat(k.frames));
    writeFileSync(join(dir, `${i}.cli`), k.annexb ? cli : toLengthPrefixed(cli));
  });
  return () => rmSync(dir, { recursive: true, force: true });
}
