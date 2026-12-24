#!/usr/bin/env node
// A first H1 measurement (design 5.2), informational: one clip, one build, one runtime, the
// ultrafast preset at a constant QP, single-threaded. One discarded warm-up run, then
// `runs` timed runs; each spans createEncoder through flush, with the frames already in
// memory as Uint8Arrays (design 5.3). Prints one JSON line.
//
// Usage: h1.mjs <node|chromium> <simd128|scalar> <clip.y4m> <frames> <qp> <runs>
//               [--preset <name>] [--keyint <n|infinite>] [--out <stream.264>]
// Without the options the cell is the first H1 cell: ultrafast, I-frames only. `--out`
// writes the warm-up run's stream, so that it can be compared with the native build's.

import { spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import { loadavg } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { readY4m } from "../test/support/media.mjs";
import { tempDir } from "../test/support/cli.mjs";

const PORT = 4792;
const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Runs in Node or in the page: warm-up plus `runs` timed encodes of `frames`. */
async function measure(avocet, build, opts, frames, runs) {
  await avocet.init(build);
  const once = async (keep) => {
    const chunks = [];
    const t0 = performance.now();
    const enc = await avocet.createEncoder(opts);
    let bytes = 0;
    for (const f of frames) {
      const nal = enc.encode(f);
      bytes += nal.length;
      if (keep) chunks.push(nal.slice());
    }
    const last = enc.flush();
    bytes += last.length;
    const ms = performance.now() - t0;
    if (keep) chunks.push(last.slice());
    enc.free();
    return { ms, bytes, chunks };
  };
  const warm = await once(true);
  const stream = new Uint8Array(warm.bytes);
  let at = 0;
  for (const c of warm.chunks) {
    stream.set(c, at);
    at += c.length;
  }
  const out = [];
  for (let i = 0; i < runs; i++) {
    const { ms, bytes } = await once(false);
    out.push({ ms, bytes });
  }
  return { loaded: avocet.loadedBuild(), out, stream: Array.from(stream) };
}

async function inPage(build, opts, frames, runs) {
  const { chromium } = await import("@playwright/test");
  const { dir, remove } = tempDir();
  const server = spawn("node", [join(pkg, "test/browser/serve.mjs"), String(PORT), dir], { stdio: ["ignore", "pipe", "inherit"] });
  try {
    writeFileSync(join(dir, "frames.raw"), Buffer.concat(frames));
    await new Promise((ok) => server.stdout.once("data", ok));
    const browser = await chromium.launch();
    const version = browser.version();
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${PORT}/test/browser/page.html`);
    const result = await page.evaluate(
      async ({ build, opts, count, runs, src }) => {
        const avocet = await import("/dist/browser.js");
        const all = new Uint8Array(await (await fetch("/data/frames.raw")).arrayBuffer());
        const size = all.length / count;
        const frames = Array.from({ length: count }, (_, i) => all.subarray(i * size, (i + 1) * size));
        // The same function as in Node, rebuilt from its source in the page.
        const measure = new Function(`return (${src})`)();
        return measure(avocet, build, opts, frames, runs);
      },
      { build, opts, count: frames.length, runs, src: measure.toString() },
    );
    await browser.close();
    return { ...result, runtime: `chromium ${version}` };
  } finally {
    server.kill();
    remove();
  }
}

const [runtime, build, clipPath, frameArg, qpArg, runsArg, ...rest] = process.argv.slice(2);
const flag = (name, fallback) => {
  const i = rest.indexOf(`--${name}`);
  return i < 0 ? fallback : rest[i + 1];
};
const presetName = flag("preset", "ultrafast");
const keyintArg = flag("keyint", "1");
const outPath = flag("out", null);
if (!["node", "chromium"].includes(runtime) || !clipPath || !runsArg) {
  console.error("usage: h1.mjs <node|chromium> <simd128|scalar> <clip.y4m> <frames> <qp> <runs>");
  process.exit(2);
}
const count = Number(frameArg);
const qp = Number(qpArg);
const runs = Number(runsArg);
const clip = readY4m(clipPath, count);
const opts = {
  width: clip.width,
  height: clip.height,
  fps: clip.fps,
  input: "i420",
  preset: presetName,
  rate: { qp },
  keyint: keyintArg === "infinite" ? "infinite" : Number(keyintArg),
  annexb: true,
};
const load1Before = loadavg()[0];
const result =
  runtime === "node"
    ? { ...(await measure(await import("../dist/node.js"), build, opts, clip.frames, runs)), runtime: `node ${process.version}` }
    : await inPage(build, opts, clip.frames, runs);
if (result.loaded !== build) throw new Error(`loaded ${result.loaded}, asked for ${build}`);
const secs = result.out.map((r) => r.ms / 1000);
const median = [...secs].sort((a, b) => a - b)[Math.floor(secs.length / 2)];
const bytes = result.out[0].bytes;
if (outPath) writeFileSync(outPath, Uint8Array.from(result.stream));
if (result.out.some((r) => r.bytes !== bytes)) throw new Error("runs produced different stream sizes");
const duration = count / (clip.fps[0] / clip.fps[1]);
const line = {
  workload: "H1",
  encoder: "avocet-wasm",
  build,
  runtime: result.runtime,
  clip: basename(clipPath, ".y4m"),
  frames: count,
  preset: presetName,
  rc: { mode: "qp", value: qp },
  frame_types: keyintArg === "1" ? "I only" : `keyint ${keyintArg}`,
  threads: 1,
  wall_s_runs: secs.map((s) => Number(s.toFixed(4))),
  wall_s_median: Number(median.toFixed(4)),
  fps: Number((count / median).toFixed(2)),
  kbps: Number(((bytes * 8) / 1000 / duration).toFixed(1)),
  bytes,
  load1: { before: Number(load1Before.toFixed(2)), after: Number(loadavg()[0].toFixed(2)) },
};
console.log(JSON.stringify(line));
