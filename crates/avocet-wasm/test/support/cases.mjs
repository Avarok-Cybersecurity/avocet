// The parity cases: frames for the module, and the frames and --input-csp that make the
// native CLI write the stream the module must reproduce byte for byte.

import { clip, i420ToNv12, rgbaToBgra, roundingI420, syntheticI420, syntheticRgba } from "./media.mjs";

export const CLIP = "fourpeople_720p60_300f.y4m";
const CLIP_FRAMES = 3;

const synthetic = (render, width, height, count) => Array.from({ length: count }, (_, i) => render(width, height, i));

/** Every case; clip cases are left out when the media are absent and allowed to be. */
export function parityCases() {
  const cases = [];
  const c = clip(CLIP, CLIP_FRAMES);
  if (c !== null) {
    const base = { width: c.width, height: c.height, fps: c.fps, preset: "ultrafast", qp: 26 };
    cases.push({ name: "clip i420", ...base, input: "i420", annexb: true, frames: c.frames, cliCsp: "i420", cliFrames: c.frames });
    const nv12 = c.frames.map((f) => i420ToNv12(f, c.width, c.height));
    cases.push({ name: "clip nv12", ...base, input: "nv12", annexb: true, frames: nv12, cliCsp: "nv12", cliFrames: nv12 });
    cases.push({ name: "clip i420 superfast (CABAC)", ...base, preset: "superfast", input: "i420", annexb: true, frames: c.frames, cliCsp: "i420", cliFrames: c.frames });
    cases.push({ name: "clip i420 length-prefixed", ...base, input: "i420", annexb: false, frames: c.frames, cliCsp: "i420", cliFrames: c.frames });
    const ipp = { ...base, input: "i420", annexb: true, frames: c.frames, cliCsp: "i420", cliFrames: c.frames, keyint: 250 };
    cases.push({ name: "clip i420 P-frames qp 26", ...ipp });
    cases.push({ name: "clip i420 P-frames CRF 23", ...ipp, rate: { crf: 23 } });
    cases.push({ name: "clip i420 P-frames CRF 23 superfast (CABAC)", ...ipp, preset: "superfast", rate: { crf: 23 } });
    const tuned = { ...ipp, preset: "superfast", rate: { crf: 23 } };
    cases.push({ name: "clip CRF 23 superfast tune psnr", ...tuned, tuning: { tune: "psnr" } });
    cases.push({ name: "clip CRF 23 superfast aqMode 0", ...tuned, tuning: { aqMode: 0 } });
    cases.push({ name: "clip CRF 23 superfast aqStrength 1.5", ...tuned, tuning: { aqStrength: 1.5 } });
    cases.push({ name: "clip CRF 23 superfast tune film,fastdecode", ...tuned, tuning: { tune: "film,fastdecode" } });
  }
  const odd = synthetic(syntheticI420, 18, 34, 2);
  cases.push({ name: "18x34 i420 qp 30", width: 18, height: 34, fps: [25, 1], preset: "ultrafast", qp: 30, input: "i420", annexb: true, frames: odd, cliCsp: "i420", cliFrames: odd });
  cases.push({ name: "18x34 i420 qp 30 medium (CABAC)", width: 18, height: 34, fps: [25, 1], preset: "medium", qp: 30, input: "i420", annexb: true, frames: odd, cliCsp: "i420", cliFrames: odd });
  const small = synthetic(syntheticI420, 64, 48, 2);
  for (const [preset, qp] of [["ultrafast", 1], ["ultrafast", 51], ["veryfast", 1], ["veryfast", 51]]) {
    const cabac = preset === "ultrafast" ? "" : ` ${preset} (CABAC)`;
    cases.push({ name: `64x48 i420 qp ${qp}${cabac}`, width: 64, height: 48, fps: [30000, 1001], preset, qp, input: "i420", annexb: true, frames: small, cliCsp: "i420", cliFrames: small });
  }
  const moving = synthetic(syntheticI420, 64, 48, 6);
  const gop = { width: 64, height: 48, fps: [25, 1], input: "i420", annexb: true, frames: moving, cliCsp: "i420", cliFrames: moving, keyint: 4 };
  cases.push({ name: "64x48 keyint 4 ABR 300", ...gop, preset: "ultrafast", rate: { bitrateKbps: 300 } });
  cases.push({ name: "64x48 keyint 4 CRF 30 medium (CABAC)", ...gop, preset: "medium", rate: { crf: 30 } });
  // The lookahead's half-resolution samples reach the stream only through the QP; 40 of them
  // a row, two vector steps and a rest.
  const dither = [roundingI420(80, 48)];
  cases.push({ name: "80x48 half-resolution rounding CRF 23", width: 80, height: 48, fps: [25, 1], preset: "ultrafast", rate: { crf: 23 }, input: "i420", annexb: true, frames: dither, cliCsp: "i420", cliFrames: dither });
  // The optional tunings, against the CLI's --tune, --aq-mode and --aq-strength.
  cases.push({ name: "64x48 keyint 4 CRF 30 medium tune psnr", ...gop, preset: "medium", rate: { crf: 30 }, tuning: { tune: "psnr" } });
  cases.push({ name: "64x48 keyint 4 CRF 30 medium aqMode 0", ...gop, preset: "medium", rate: { crf: 30 }, tuning: { aqMode: 0 } });
  cases.push({ name: "64x48 keyint 4 CRF 30 medium aqMode 1 aqStrength 1.6", ...gop, preset: "medium", rate: { crf: 30 }, tuning: { aqMode: 1, aqStrength: 1.6 } });
  cases.push({ name: "64x48 keyint 4 CRF 30 ultrafast tune ssim (AQ on)", ...gop, preset: "ultrafast", rate: { crf: 30 }, tuning: { tune: "ssim" } });
  const rgba = synthetic(syntheticRgba, 176, 144, 2);
  const bgra = rgba.map(rgbaToBgra);
  const rgb = { width: 176, height: 144, fps: [25, 1], preset: "ultrafast", qp: 26, annexb: true, cliCsp: "bgra", cliFrames: bgra };
  cases.push({ name: "176x144 rgba", ...rgb, input: "rgba", frames: rgba });
  cases.push({ name: "176x144 bgra", ...rgb, input: "bgra", frames: bgra });
  cases.push({ name: "176x144 rgba superfast (CABAC)", ...rgb, preset: "superfast", input: "rgba", frames: rgba });
  return cases;
}

/** A case's rate (CQP at `qp` unless it names one) and keyint (1 unless it names one). */
export const rateOf = (k) => k.rate ?? { qp: k.qp };
export const keyintOf = (k) => k.keyint ?? 1;

/** The type lastFrame() reports for frame `i`: an IDR every keyint frames, P between. */
export const typeOf = (k, i) => (i % keyintOf(k) === 0 ? "IDR" : "P");

/** The createEncoder options of a case. */
export function optionsOf(k) {
  return {
    width: k.width,
    height: k.height,
    fps: k.fps,
    input: k.input,
    preset: k.preset,
    rate: rateOf(k),
    keyint: keyintOf(k),
    annexb: k.annexb,
    ...k.tuning,
  };
}

/** The native CLI's parameters for a case (support/cli.mjs, cliStream). */
export function cliOf(k) {
  return { width: k.width, height: k.height, fps: k.fps, csp: k.cliCsp, preset: k.preset, rate: rateOf(k), keyint: keyintOf(k), tuning: k.tuning ?? {}, frames: k.cliFrames };
}

/** Every frame through one encoder: the concatenated stream and each frame's lastFrame(). */
export function encodeAll(enc, frames) {
  const parts = [];
  const infos = [];
  for (const f of frames) {
    parts.push(enc.encode(f));
    infos.push(enc.lastFrame());
  }
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return { stream: out, parts, infos };
}

/** Why `info` does not describe `bytes` (its NAL units tile it; types match), or null. */
export function nalTableError(info, bytes, annexb) {
  let at = 0;
  for (const n of info.nals) {
    if (n.offset !== at) return `unit at ${n.offset}, expected ${at}`;
    const unit = bytes.subarray(n.offset, n.offset + n.length);
    const header = annexb ? unit.indexOf(1) + 1 : 4;
    if ((unit[header] & 0x1f) !== n.type) return `unit at ${n.offset}: header says ${unit[header] & 0x1f}, table ${n.type}`;
    at += n.length;
  }
  return at === bytes.length ? null : `units cover ${at} of ${bytes.length} bytes`;
}
