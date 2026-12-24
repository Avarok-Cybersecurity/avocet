// The package's API (design 1.4), shared by the Node and browser entry points, which differ
// only in how they read a module's bytes.

import initGlue, { RawEncoder, RawFailure, errorCodes as rawErrorCodes, presetRow } from "./glue.js";
import { AvocetError, encoderArgs, frameBytes } from "./errors.js";

export { AvocetError };

/** The module files, by build. */
export const BUILDS = { simd128: "avocet_simd.wasm", scalar: "avocet.wasm" };

/** A minimal module whose only function returns a v128 constant: valid iff simd128 is. */
export const SIMD_PROBE = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic, version 1
  0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7b, // type section: () -> v128
  0x03, 0x02, 0x01, 0x00, // function section: one function of type 0
  0x0a, 0x16, 0x01, 0x14, 0x00, 0xfd, 0x0c, // code: no locals, v128.const
  ...new Array(16).fill(0), 0x0b, // 16 zero bytes, end
]);

/** The first build `validate` accepts: simd128, else scalar. */
export function chooseBuild(validate) {
  return validate(SIMD_PROBE) ? "simd128" : "scalar";
}

function rethrow(e) {
  if (e instanceof RawFailure) {
    const err = new AvocetError(e.code, e.message);
    e.free();
    throw err;
  }
  throw e;
}

function call(fn) {
  try {
    return fn();
  } catch (e) {
    rethrow(e);
  }
}

class Encoder {
  #raw;

  constructor(raw) {
    this.#raw = raw;
    /** Bytes of one frame in the input layout, planes tightly packed in order. */
    this.frameLength = raw.frameLength();
  }

  #live() {
    if (this.#raw === null) throw new AvocetError("freed", "the encoder was freed");
    return this.#raw;
  }

  headers() {
    return this.#live().headers();
  }

  encode(frame) {
    const raw = this.#live();
    const bytes = frameBytes(frame);
    return call(() => raw.encode(bytes));
  }

  lastFrame() {
    const raw = this.#live();
    if (!raw.hasLastFrame()) return null;
    const flat = raw.lastNals();
    const nals = [];
    for (let i = 0; i < flat.length; i += 3) {
      nals.push({ type: flat[i], offset: flat[i + 1], length: flat[i + 2] });
    }
    return { keyframe: raw.lastKeyframe(), type: raw.lastType(), qp: raw.lastQp(), nals };
  }

  /** The frames still delayed by B pictures, coded (empty without them). */
  flush() {
    return this.#live().flush();
  }

  decoderConfig() {
    return this.#live().decoderConfig();
  }

  free() {
    this.#live().free();
    this.#raw = null;
  }
}

/** The API for one way of reading module bytes: `readModule(fileName)` → BufferSource. */
export function makeApi(readModule) {
  let loading = null;
  let loadedBuild = null;

  async function init(build) {
    if (build !== "auto" && !Object.hasOwn(BUILDS, build)) {
      throw new AvocetError("invalid-option", `build: expected "auto", "simd128" or "scalar", got ${String(build)}`);
    }
    const want = build === "auto" ? chooseBuild((b) => WebAssembly.validate(b)) : build;
    if (loading === null) {
      loading = (async () => {
        const module = await WebAssembly.compile(await readModule(BUILDS[want]));
        await initGlue({ module_or_path: module });
        loadedBuild = want;
        return want;
      })();
    }
    const got = await loading;
    if (got !== want) {
      throw new AvocetError("invalid-option", `build: the ${got} module is already loaded, not ${want}`);
    }
    return got;
  }

  async function ensure() {
    if (loading === null) await init("auto");
    else await loading;
  }

  return {
    /** Loads one build ("auto", "simd128" or "scalar") before the first encoder; optional. */
    init,
    loadedBuild: () => loadedBuild,
    async createEncoder(opts) {
      const args = encoderArgs(opts);
      await ensure();
      return new Encoder(call(() => new RawEncoder(...args)));
    },
    async presetDefaults(name) {
      if (typeof name !== "string") throw new AvocetError("invalid-option", "preset: expected a string");
      await ensure();
      const row = call(() => presetRow(name));
      const out = {
        preset: name,
        entropy: row.cabac ? "cabac" : "cavlc",
        intra4x4: row.intra4x4,
        deblock: row.deblock ? { alpha: row.deblock_alpha, beta: row.deblock_beta } : null,
        slices: row.slices,
        chromaQpOffset: row.chroma_qp_offset,
        keyint: row.keyint === 0 ? "infinite" : row.keyint,
        scenecut: row.scenecut,
        bframes: row.bframes,
        aqStrength: row.aq_strength_x100 === 0 ? null : row.aq_strength_x100 / 100,
      };
      row.free();
      return out;
    },
    async errorCodes() {
      await ensure();
      return rawErrorCodes();
    },
  };
}
