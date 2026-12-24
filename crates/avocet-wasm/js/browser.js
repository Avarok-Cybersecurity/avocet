// Browser (and bundler) entry point: modules are fetched beside this file.

import { AvocetError, makeApi } from "./core.js";

export { AvocetError, BUILDS, SIMD_PROBE, chooseBuild } from "./core.js";

// Literal URLs, so bundlers see and emit both modules.
const URLS = {
  "avocet_simd.wasm": new URL("./avocet_simd.wasm", import.meta.url),
  "avocet.wasm": new URL("./avocet.wasm", import.meta.url),
};

async function readModule(file) {
  const res = await fetch(URLS[file]);
  if (!res.ok) throw new AvocetError("load", `${URLS[file]}: HTTP ${res.status}`);
  return res.arrayBuffer();
}

const api = makeApi(readModule);

export const { init, loadedBuild, createEncoder, presetDefaults, errorCodes } = api;
