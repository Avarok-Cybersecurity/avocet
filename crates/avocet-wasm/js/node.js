// Node entry point: modules are read from the package directory.

import { readFile } from "node:fs/promises";
import { makeApi } from "./core.js";

export { AvocetError, BUILDS, SIMD_PROBE, chooseBuild } from "./core.js";

const api = makeApi((file) => readFile(new URL(file, import.meta.url)));

export const { init, loadedBuild, createEncoder, presetDefaults, errorCodes } = api;
