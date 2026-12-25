// AvocetError and the option shape checks. Values (ranges, names, sizes) are checked once,
// in the module; this file only makes sure each option has the right JavaScript type,
// because wasm-bindgen would otherwise coerce a wrong one silently.

export class AvocetError extends Error {
  constructor(code, message) {
    super(message);
    this.name = "AvocetError";
    this.code = code;
  }
}

const OPTIONS = ["width", "height", "fps", "input", "preset", "rate", "keyint", "annexb"];
const TUNINGS = ["tune", "aqMode", "aqStrength"];
const RATES = ["crf", "qp", "bitrateKbps"];

function invalid(what, why) {
  return new AvocetError("invalid-option", `${what}: ${why}`);
}

function own(obj, key) {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

function isPlainObject(v) {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function expect(value, type, what) {
  if (typeof value !== type) {
    throw invalid(what, `expected a ${type}, got ${value === null ? "null" : typeof value}`);
  }
  return value;
}

function onlyKeys(obj, allowed, what) {
  for (const key of Object.keys(obj)) {
    if (!allowed.includes(key)) throw invalid(`${what}${key}`, "unknown option");
  }
}

/** The raw constructor's arguments for `opts`, or an AvocetError. */
export function encoderArgs(opts) {
  if (!isPlainObject(opts)) throw invalid("options", "expected an object");
  onlyKeys(opts, [...OPTIONS, ...TUNINGS], "");
  for (const key of OPTIONS) {
    if (!own(opts, key) || opts[key] === undefined) throw invalid(key, "required");
  }
  const { fps, rate, keyint } = opts;
  if (!Array.isArray(fps) || fps.length !== 2) throw invalid("fps", "expected [numerator, denominator]");
  if (!isPlainObject(rate)) throw invalid("rate", "expected { crf } | { qp } | { bitrateKbps, vbvKbit? }");
  onlyKeys(rate, [...RATES, "vbvKbit"], "rate.");
  const kinds = RATES.filter((k) => own(rate, k));
  if (kinds.length !== 1) throw invalid("rate", `exactly one of crf, qp, bitrateKbps (got ${kinds.length})`);
  const kind = kinds[0];
  const vbv = own(rate, "vbvKbit") ? expect(rate.vbvKbit, "number", "rate.vbvKbit") : undefined;
  if (keyint !== "infinite") expect(keyint, "number", "keyint");
  // Optional: absent or undefined keeps the preset's value.
  const [tune, aqMode, aqStrength] = TUNINGS.map((key, i) =>
    opts[key] === undefined ? undefined : expect(opts[key], i === 0 ? "string" : "number", key),
  );
  return [
    expect(opts.width, "number", "width"),
    expect(opts.height, "number", "height"),
    expect(fps[0], "number", "fps[0]"),
    expect(fps[1], "number", "fps[1]"),
    expect(opts.input, "string", "input"),
    expect(opts.preset, "string", "preset"),
    kind === "bitrateKbps" ? "bitrate" : kind,
    expect(rate[kind], "number", `rate.${kind}`),
    vbv,
    keyint === "infinite" ? undefined : keyint,
    expect(opts.annexb, "boolean", "annexb"),
    tune,
    aqMode,
    aqStrength,
  ];
}

/** `frame` as a Uint8Array view, for Uint8Array and Uint8ClampedArray from any realm. */
export function frameBytes(frame) {
  const tag = Object.prototype.toString.call(frame);
  if (tag !== "[object Uint8Array]" && tag !== "[object Uint8ClampedArray]") {
    throw invalid("frame", `expected a Uint8Array or Uint8ClampedArray, got ${tag}`);
  }
  return new Uint8Array(frame.buffer, frame.byteOffset, frame.byteLength);
}
