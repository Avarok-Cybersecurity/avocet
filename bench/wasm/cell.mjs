#!/usr/bin/env node
// One single-threaded wasm encode cell, avocet-wasm (simd128) or ffmpeg.wasm's libx264, in
// Node or in headless Chromium, both encoders in the same runtime build (WP9 round 3).
//
//   cell.mjs <node|chromium> <avocet|x264> <clip.y4m> <frames> <runs> -- <encoder args>
//
// avocet args: <preset> <qpN|crfX> <keyint> [tune=<x264 tunes>] [aq-mode=<n>] [aq-strength=<f>]
//              (keyint a number or "infinite"; the rest as x264's --tune, --aq-mode, --aq-strength)
// x264 args:   ffmpeg arguments with @IN and @OUT (e.g. -i @IN -c:v libx264 -preset ultrafast
//              -crf 27 -threads 1 -f h264 @OUT)
//
// One discarded warm-up encode, then `runs` timed ones in the same process or page (design
// 5.3). avocet: performance.now() around createEncoder..flush over frames already in memory.
// x264: around one core.exec(), the y4m already in MEMFS (its parsing is inside the span).
// FFMPEG_CORE_DIR names the directory holding @ffmpeg/core's dist/umd (never committed);
// AVOCET_WASM_PKG another built crates/avocet-wasm. --out writes the warm-up's stream.
// Prints one JSON line.

import { createReadStream, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { loadavg } from "node:os";
import { dirname, extname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = resolve(process.env.AVOCET_WASM_PKG ?? join(here, "../../crates/avocet-wasm"));
const require = createRequire(join(pkg, "package.json"));
const core = process.env.FFMPEG_CORE_DIR;

const argv = process.argv.slice(2);
const sepAt = argv.indexOf("--");
const [runtime, encoder, clip, frameArg, runsArg] = argv.slice(0, sepAt);
let encArgs = argv.slice(sepAt + 1);
let outPath = null;
const o = encArgs.indexOf("--out");
if (o >= 0) [outPath, encArgs] = [encArgs[o + 1], [...encArgs.slice(0, o), ...encArgs.slice(o + 2)]];
if (sepAt < 0 || !["node", "chromium"].includes(runtime) || !["avocet", "x264"].includes(encoder)) {
  console.error("usage: cell.mjs <node|chromium> <avocet|x264> <clip.y4m> <frames> <runs> -- <args>");
  process.exit(2);
}
const frames = Number(frameArg);
const runs = Number(runsArg);
if (encoder === "x264" && !core) throw new Error("FFMPEG_CORE_DIR is not set");

function y4m(path, count) {
  const buf = readFileSync(path);
  const end = buf.indexOf(0x0a);
  const header = buf.subarray(0, end).toString("latin1").split(" ");
  const tag = (c) => header.find((t) => t[0] === c)?.slice(1);
  const [width, height] = [Number(tag("W")), Number(tag("H"))];
  const fps = tag("F").split(":").map(Number);
  const size = (width * height * 3) / 2;
  const list = [];
  let at = end + 1;
  for (let i = 0; i < count; i++) {
    if (buf.subarray(at, at + 6).toString("latin1") !== "FRAME\n") throw new Error(`frame ${i}: no FRAME marker`);
    list.push(buf.subarray(at + 6, at + 6 + size));
    at += 6 + size;
  }
  return { width, height, fps, frames: list, file: buf };
}

/** Runs in Node or in the page (rebuilt from its source there). */
async function measure(ctx) {
  const out = [];
  let stream = null;
  if (ctx.encoder === "avocet") {
    await ctx.avocet.init("simd128");
    const [preset, rate, keyint, ...tunings] = ctx.args;
    const tuning = {};
    for (const t of tunings) {
      const [name, value] = t.split("=");
      const key = { tune: "tune", "aq-mode": "aqMode", "aq-strength": "aqStrength" }[name];
      if (key === undefined || value === undefined) throw new Error(`unknown avocet argument ${t}`);
      tuning[key] = key === "tune" ? value : Number(value);
    }
    const opts = {
      ...tuning,
      width: ctx.width, height: ctx.height, fps: ctx.fps, input: "i420", preset, annexb: true,
      rate: rate.startsWith("crf") ? { crf: Number(rate.slice(3)) } : { qp: Number(rate.slice(2)) },
      keyint: keyint === "infinite" ? "infinite" : Number(keyint),
    };
    for (let i = 0; i <= ctx.runs; i++) {
      const chunks = [];
      const t0 = performance.now();
      const enc = await ctx.avocet.createEncoder(opts);
      for (const f of ctx.frames) chunks.push(enc.encode(f).slice());
      chunks.push(enc.flush().slice());
      const ms = performance.now() - t0;
      enc.free();
      const bytes = chunks.reduce((n, c) => n + c.length, 0);
      if (i === 0) {
        stream = new Uint8Array(bytes);
        let at = 0;
        for (const c of chunks) (stream.set(c, at), (at += c.length));
      } else out.push({ ms, bytes });
    }
    return { out, stream, loaded: ctx.avocet.loadedBuild() };
  }
  const ff = await ctx.createCore();
  ff.FS.writeFile("/in.y4m", ctx.file);
  const args = ctx.args.map((a) => (a === "@IN" ? "/in.y4m" : a === "@OUT" ? "/out.264" : a));
  for (let i = 0; i <= ctx.runs; i++) {
    if (i > 0) {
      ff.reset();
      ff.FS.unlink("/out.264");
    }
    const t0 = performance.now();
    ff.exec(...args);
    const ms = performance.now() - t0;
    if (ff.ret !== 0) return { error: `ffmpeg exit ${ff.ret}` };
    const s = ff.FS.readFile("/out.264");
    if (i === 0) stream = s.slice();
    else out.push({ ms, bytes: s.length });
  }
  return { out, stream };
}

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".wasm": "application/wasm" };

function serve(dataDir) {
  const roots = { "/pkg/": pkg, "/data/": dataDir, ...(core ? { "/ffcore/": resolve(core) } : {}) };
  const server = createServer((req, res) => {
    const rel = decodeURIComponent(new URL(req.url, "http://x").pathname);
    const headers = { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp",
      "Cross-Origin-Resource-Policy": "same-origin", "cache-control": "no-store" };
    if (rel === "/") return res.writeHead(200, { ...headers, "content-type": "text/html" }).end("<!doctype html><title>cell</title>");
    const prefix = Object.keys(roots).find((p) => rel.startsWith(p));
    const path = prefix && resolve(roots[prefix], `.${sep}${rel.slice(prefix.length)}`);
    if (!path || !path.startsWith(roots[prefix]) || !statSync(path, { throwIfNoEntry: false })?.isFile()) {
      return res.writeHead(404).end();
    }
    res.writeHead(200, { ...headers, "content-type": TYPES[extname(path)] ?? "application/octet-stream" });
    createReadStream(path).pipe(res);
  });
  return new Promise((ok) => server.listen(0, "127.0.0.1", () => ok(server)));
}

async function inPage(clipData) {
  const { chromium } = require("@playwright/test");
  const { mkdtempSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const dir = mkdtempSync(join(tmpdir(), "cell-"));
  try {
    writeFileSync(join(dir, "in.bin"), encoder === "x264" ? clipData.file : Buffer.concat(clipData.frames));
    const server = await serve(dir);
    const browser = await chromium.launch();
    const version = browser.version();
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    const result = await page.evaluate(
      async ({ encoder, args, runs, count, width, height, fps, src }) => {
        const all = new Uint8Array(await (await fetch("/data/in.bin")).arrayBuffer());
        const ctx = { encoder, args, runs, width, height, fps };
        if (encoder === "avocet") {
          ctx.avocet = await import("/pkg/dist/browser.js");
          const size = all.length / count;
          ctx.frames = Array.from({ length: count }, (_, i) => all.subarray(i * size, (i + 1) * size));
        } else {
          await new Promise((ok, no) => {
            const s = document.createElement("script");
            (s.src = "/ffcore/ffmpeg-core.js"), (s.onload = ok), (s.onerror = no);
            document.head.appendChild(s);
          });
          ctx.createCore = () => self.createFFmpegCore();
          ctx.file = all;
        }
        const r = await new Function(`return (${src})`)()(ctx);
        if (!r.stream) return r;
        // Base64 in 32 KiB pieces: a number array of a lossless stream exhausts the heap.
        let bin = "";
        for (let i = 0; i < r.stream.length; i += 32768) bin += String.fromCharCode(...r.stream.subarray(i, i + 32768));
        return { ...r, stream: btoa(bin) };
      },
      { encoder, args: encArgs, runs, count: frames, width: clipData.width, height: clipData.height,
        fps: clipData.fps, src: measure.toString() },
    );
    await browser.close();
    server.close();
    if (result.stream) result.stream = Buffer.from(result.stream, "base64");
    return { ...result, runtime: `chromium ${version}` };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const data = y4m(clip, frames);
const load1Before = loadavg()[0];
let result;
if (runtime === "node") {
  const ctx = { encoder, args: encArgs, runs, width: data.width, height: data.height, fps: data.fps,
    frames: data.frames.map((f) => new Uint8Array(f)), file: new Uint8Array(data.file) };
  if (encoder === "avocet") ctx.avocet = await import(join(pkg, "dist/node.js"));
  else {
    const factory = require(join(resolve(core), "ffmpeg-core.js"));
    ctx.createCore = () => factory();
  }
  result = { ...(await measure(ctx)), runtime: `node ${process.version}` };
} else result = await inPage(data);
if (result.error) throw new Error(result.error);
if (encoder === "avocet" && result.loaded !== "simd128") throw new Error(`loaded ${result.loaded}`);
if (outPath) writeFileSync(outPath, result.stream);
const secs = result.out.map((r) => r.ms / 1000);
const sorted = [...secs].sort((a, b) => a - b);
const median = sorted[Math.floor(sorted.length / 2)];
const duration = frames / (data.fps[0] / data.fps[1]);
console.log(JSON.stringify({
  encoder: encoder === "avocet" ? "avocet-wasm simd128" : "ffmpeg.wasm @ffmpeg/core libx264",
  runtime: result.runtime, frames, args: encArgs,
  wall_s_runs: secs.map((s) => Number(s.toFixed(4))), wall_s_median: Number(median.toFixed(4)),
  fps: Number((frames / median).toFixed(3)), bytes: result.stream.length,
  kbps: Number(((result.stream.length * 8) / 1000 / duration).toFixed(2)),
  load1: { before: Number(load1Before.toFixed(2)), after: Number(loadavg()[0].toFixed(2)) },
}));
