# @avarok/avocet

A pure-Rust H.264/AVC encoder compiled to WebAssembly. Frames go in and NAL units come out,
in the browser and in Node.js (>= 20). The package is ESM and typed, and it has no runtime
dependencies. It ships two modules: `avocet_simd.wasm` (simd128) and `avocet.wasm`
(scalar). The loader picks simd128 when the engine validates it. Everything runs on one
thread, so no cross-origin isolation is needed.

```js
import { createEncoder } from "@avarok/avocet";

const enc = await createEncoder({
  width: 1280, height: 720, fps: [30, 1],
  input: "i420",            // "i420" | "nv12" | "rgba" | "bgra"
  preset: "ultrafast",
  rate: { qp: 26 },         // { crf } | { qp } | { bitrateKbps, vbvKbit? }
  keyint: 1,                // frames, or "infinite"
  annexb: true,             // false: 4-byte length prefixes (MP4)
});
const nals = enc.encode(frame);   // Uint8Array, a copy
const avcC = enc.decoderConfig(); // for MP4 muxers
enc.free();
```

Those options are required. x264's tunings are optional, under its option names, and
omitted they keep the preset's values: `tune` (`"psnr"`, `"film,fastdecode"`, ...),
`aqMode` (0 to 3) and `aqStrength`. Errors are thrown as `AvocetError`, whose `code` is listed in
`index.d.ts`. A setting the encoder cannot do yet fails with `code: "unsupported"` and
names the missing piece.

The `ultrafast` preset codes CABAC and its streams are Main profile; x264's ultrafast codes
CAVLC. CABAC saves bits and costs the decoder more: FFmpeg's software decoder took about 1.6
times the CPU time. `tune: "zerolatency"` gives CAVLC without B-frames, as Constrained
Baseline.

The stream is byte-identical to the native `avocet` command line for the same parameters.

Licence: MIT OR Apache-2.0. Site: https://avocet.avarok.net/
