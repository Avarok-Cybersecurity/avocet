// Test content: frames read from spec 07's clips, and deterministic synthetic frames.
//
// AVOCET_MEDIA_DIR names the clips' directory, as for the Rust tests. Unset fails the
// tests unless AVOCET_ALLOW_NO_MEDIA=1, which runs the synthetic cases only.

import { closeSync, openSync, readSync, statSync } from "node:fs";
import { join } from "node:path";

function flag(name) {
  const v = process.env[name];
  if (v === undefined) return false;
  if (v === "1") return true;
  throw new Error(`${name}=${JSON.stringify(v)}: set it to 1 or leave it unset`);
}

/** The clips' directory, or null when they are absent and allowed to be. */
export function mediaDir() {
  const dir = process.env.AVOCET_MEDIA_DIR;
  if (dir !== undefined && statSync(dir, { throwIfNoEntry: false })?.isDirectory()) return dir;
  if (flag("AVOCET_ALLOW_NO_MEDIA")) return null;
  throw new Error(
    dir === undefined
      ? "AVOCET_MEDIA_DIR is not set (set AVOCET_ALLOW_NO_MEDIA=1 to run without clips)"
      : `AVOCET_MEDIA_DIR=${dir} is not a directory (set AVOCET_ALLOW_NO_MEDIA=1 to run without clips)`,
  );
}

/** The first `count` I420 frames of a 4:2:0 y4m file, reading only those bytes. */
export function readY4m(path, count) {
  const fd = openSync(path, "r");
  try {
    const head = Buffer.alloc(512);
    readSync(fd, head, 0, head.length, 0);
    const end = head.indexOf(0x0a);
    if (end < 0) throw new Error(`${path}: no y4m header line`);
    const header = head.subarray(0, end).toString("latin1").split(" ");
    if (header[0] !== "YUV4MPEG2") throw new Error(`${path}: not a y4m file`);
    const tag = (c) => header.find((t) => t[0] === c)?.slice(1);
    const width = Number(tag("W"));
    const height = Number(tag("H"));
    const [fpsNum, fpsDen] = tag("F").split(":").map(Number);
    if (!(tag("C") ?? "420").startsWith("420")) throw new Error(`${path}: not 4:2:0`);
    const size = (width * height * 3) / 2;
    const frames = [];
    let at = end + 1;
    for (let i = 0; i < count; i++) {
      const marker = Buffer.alloc(6);
      readSync(fd, marker, 0, 6, at);
      if (marker.toString("latin1") !== "FRAME\n") throw new Error(`${path}: frame ${i}: no plain FRAME marker`);
      const frame = new Uint8Array(size);
      if (readSync(fd, frame, 0, size, at + 6) !== size) throw new Error(`${path}: frame ${i} is short`);
      frames.push(frame);
      at += 6 + size;
    }
    return { width, height, fps: [fpsNum, fpsDen], frames };
  } finally {
    closeSync(fd);
  }
}

/** `count` frames of a clip, or null when the clips are absent and allowed to be. */
export function clip(name, count) {
  const dir = mediaDir();
  return dir === null ? null : readY4m(join(dir, name), count);
}

/** A deterministic I420 frame: gradients, edges and LCG noise, different per index. */
export function syntheticI420(width, height, index) {
  const out = new Uint8Array((width * height * 3) / 2);
  let seed = (index + 1) * 2654435761;
  const noise = () => {
    seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
    return seed >>> 27;
  };
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const edge = ((x >> 3) + (y >> 3) + index) & 1 ? 40 : 0;
      out[y * width + x] = (x * 3 + y * 2 + index * 5 + edge + noise()) & 255;
    }
  }
  const cw = width / 2;
  const ch = height / 2;
  for (let p = 0; p < 2; p++) {
    const base = width * height + p * cw * ch;
    for (let y = 0; y < ch; y++) {
      for (let x = 0; x < cw; x++) out[base + y * cw + x] = (128 + (p ? x - y : y - x) + index) & 255;
    }
  }
  return out;
}

/**
 * An I420 frame whose half-resolution luma is a dither of 100 and 101 only when each 2x2
 * block, summing to 400 or 402, is averaged as (s + 2) >> 2: with any smaller rounding term
 * it is flat, its intra cost 0, and the CRF model gives the picture another QP.
 */
export function roundingI420(width, height) {
  const out = new Uint8Array((width * height * 3) / 2).fill(128);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const raised = ((x >> 1) & 3) === 3 !== (((y >> 1) & 3) === 3);
      out[y * width + x] = raised && (x & 1) === 0 ? 101 : 100;
    }
  }
  return out;
}

/** The same picture as NV12 (interleaved Cb, Cr). */
export function i420ToNv12(frame, width, height) {
  const out = new Uint8Array(frame.length);
  const luma = width * height;
  const quarter = luma / 4;
  out.set(frame.subarray(0, luma));
  for (let i = 0; i < quarter; i++) {
    out[luma + 2 * i] = frame[luma + i];
    out[luma + 2 * i + 1] = frame[luma + quarter + i];
  }
  return out;
}

/** A deterministic RGBA frame (alpha varies too: the encoder must ignore it). */
export function syntheticRgba(width, height, index) {
  const out = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = 4 * (y * width + x);
      out[at] = (x * 4 + index * 9) & 255;
      out[at + 1] = (y * 3 + ((x ^ y) & 31)) & 255;
      out[at + 2] = (255 - x * 2 + y + index) & 255;
      out[at + 3] = (x + y) & 255;
    }
  }
  return out;
}

/** RGBA bytes reordered to BGRA. */
export function rgbaToBgra(frame) {
  const out = new Uint8Array(frame.length);
  for (let i = 0; i < frame.length; i += 4) {
    out[i] = frame[i + 2];
    out[i + 1] = frame[i + 1];
    out[i + 2] = frame[i];
    out[i + 3] = frame[i + 3];
  }
  return out;
}
