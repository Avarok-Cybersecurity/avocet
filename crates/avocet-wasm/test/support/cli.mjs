// The native CLI as the oracle: the stream it writes for the same frames and parameters.

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

/** The release CLI that `npm test`'s pretest step builds (Cargo's target directory). */
export function cliPath() {
  const target = process.env.CARGO_TARGET_DIR ?? join(repo, "target");
  const bin = join(target, "release", "avocet");
  if (!statSync(bin, { throwIfNoEntry: false })?.isFile()) {
    throw new Error(`${bin} is missing: run cargo build --release -p avocet-cli (npm test does)`);
  }
  return bin;
}

/** A fresh temporary directory, removed by the returned function. */
export function tempDir() {
  const dir = mkdtempSync(join(tmpdir(), "avocet-wasm-"));
  return { dir, remove: () => rmSync(dir, { recursive: true, force: true }) };
}

/** The CLI options of a createEncoder rate: { qp }, { crf } or { bitrateKbps }. */
function rateArgs(rate) {
  if (rate.qp !== undefined) return ["--qp", String(rate.qp)];
  if (rate.crf !== undefined) return ["--crf", String(rate.crf)];
  return ["--bitrate", String(rate.bitrateKbps)];
}

/** The CLI options of createEncoder's optional tunings. */
function tuningArgs({ tune, aqMode, aqStrength }) {
  const args = [];
  if (tune !== undefined) args.push("--tune", tune);
  if (aqMode !== undefined) args.push("--aq-mode", String(aqMode));
  if (aqStrength !== undefined) args.push("--aq-strength", String(aqStrength));
  return args;
}

/** The CLI's Annex B stream for raw `frames` of `csp` (an x264 --input-csp name). */
export function cliStream({ width, height, fps, csp, preset, rate, keyint, tuning, frames }) {
  const { dir, remove } = tempDir();
  try {
    const input = join(dir, "in.raw");
    const output = join(dir, "out.264");
    writeFileSync(input, Buffer.concat(frames.map((f) => Buffer.from(f.buffer, f.byteOffset, f.byteLength))));
    const args = ["--preset", preset, ...rateArgs(rate), "--keyint", String(keyint), ...tuningArgs(tuning)];
    args.push("--input-res", `${width}x${height}`, "--fps", `${fps[0]}/${fps[1]}`, "--input-csp", csp);
    args.push("--demuxer", "raw", "--quiet", "-o", output, input);
    execFileSync(cliPath(), args, { stdio: ["ignore", "ignore", "pipe"] });
    return new Uint8Array(readFileSync(output));
  } finally {
    remove();
  }
}

/** An Annex B stream with each start code replaced by a 4-byte big-endian length. */
export function toLengthPrefixed(stream) {
  const starts = [];
  for (let i = 0; i + 2 < stream.length; i++) {
    if (stream[i] === 0 && stream[i + 1] === 0 && stream[i + 2] === 1) {
      starts.push(i + 3);
      i += 2;
    }
  }
  const parts = starts.map((s, k) => {
    let end = k + 1 < starts.length ? starts[k + 1] - 3 : stream.length;
    if (k + 1 < starts.length && stream[end - 1] === 0) end -= 1; // the next unit's zero_byte
    const nal = stream.subarray(s, end);
    const len = Buffer.alloc(4);
    len.writeUInt32BE(nal.length);
    return Buffer.concat([len, nal]);
  });
  return new Uint8Array(Buffer.concat(parts));
}

/** The first differing byte of two arrays, or -1 when they are equal. */
export function firstDifference(a, b) {
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i++) if (a[i] !== b[i]) return i;
  return a.length === b.length ? -1 : n;
}
