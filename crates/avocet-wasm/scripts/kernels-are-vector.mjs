#!/usr/bin/env node
// The kernels-are-vector gate (design 3.3 M1, 6.2 WP6). In the simd128 build every named
// kernel must exist as a function and contain vector arithmetic (loads and stores alone,
// which memcpy also produces, do not count). The scalar build must contain no vector
// instruction at all, so it validates on engines without simd128.
//
// Usage: kernels-are-vector.mjs <simd128|scalar> <module.wasm>   (needs wasm-tools)

import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

/** Kernels by the function that holds them; an inlined kernel is named by its caller. */
export const KERNELS = [
  { kernel: "SATD, hand-written simd128 (WP9 round 3)", fn: "avocet_core::kernels::simd128::satd" },
  { kernel: "SAD 16-wide, hand-written simd128 (WP9 round 3)", fn: "avocet_core::kernels::simd128::sad16" },
  { kernel: "inverse 4x4 transform", fn: "avocet_core::transform::dct4::inverse4x4" },
  { kernel: "forward 4x4 transform + quantiser (inlined)", fn: "avocet_core::analysis::luma4::encode" },
  { kernel: "the nine Intra_4x4 modes' SATDs in one call", fn: "avocet_core::intra::pred4x4::satd_all" },
  { kernel: "macroblock luma transform + quantiser", fn: "avocet_core::transform::quant16::quant_luma" },
  { kernel: "macroblock chroma transform + quantiser", fn: "avocet_core::transform::quant16::quant_chroma" },
  { kernel: "luma DC scaling", fn: "avocet_core::transform::scale::luma_dc" },
  { kernel: "a row of the half-sample planes (autovectorised)", fn: "avocet_core::kernels::mc::half_row" },
  { kernel: "a macroblock's source sums (autovectorised)", fn: "avocet_core::input::summary::mb_sums" },
  { kernel: "2x2 box average of the lookahead, hand-written simd128", fn: "avocet_core::kernels::simd128::halve" },
];

const SHAPES = "(?:v128|i8x16|i16x8|i32x4|i64x2|f32x4|f64x2)";
const ANY_VECTOR = new RegExp(`\\b${SHAPES}\\.[a-z0-9_]+`, "g");
const ARITH = new RegExp(
  "\\b(?:i8x16|i16x8|i32x4|i64x2)\\.(?:add|sub|mul|neg|abs|shl|shr_[su]|min_[su]|max_[su]|avgr_u|" +
    "dot_i16x8_s|extadd_pairwise_\\w+|extmul_\\w+|add_sat_[su]|sub_sat_[su]|q15mulr_sat_s)\\b",
  "g",
);

/** Function bodies of a demangled module's text, by name with crate hashes removed. */
export function functions(wat) {
  const out = new Map();
  let name = null;
  for (const line of wat.split("\n")) {
    const head = line.match(/^ {2}\(func \$(?:"([^"]+)"|(\S+))/);
    if (head) {
      name = (head[1] ?? head[2]).replace(/\[[0-9a-f]+\]/g, "");
      out.set(name, "");
    } else if (/^ {2}\(/.test(line)) {
      name = null;
    }
    if (name !== null) out.set(name, out.get(name) + line + "\n");
  }
  return out;
}

const count = (text, re) => (text.match(re) ?? []).length;

/** { ok, lines } for the module text `wat` of `build`. */
export function check(build, wat) {
  const fns = functions(wat);
  if (fns.size === 0) return { ok: false, lines: ["no functions found: is this the module's text form?"] };
  if (build === "scalar") {
    const n = count(wat, ANY_VECTOR);
    return { ok: n === 0, lines: [`scalar: ${n} vector instructions (must be 0)`] };
  }
  if (build !== "simd128") throw new Error(`build ${build}: expected simd128 or scalar`);
  const lines = [];
  let ok = true;
  for (const { kernel, fn } of KERNELS) {
    const body = fns.get(fn);
    if (body === undefined) {
      ok = false;
      lines.push(`MISSING ${fn} (${kernel}): inlined or renamed; update KERNELS`);
      continue;
    }
    const n = count(body, ARITH);
    ok &&= n > 0;
    lines.push(`${n > 0 ? "vector " : "SCALAR "} ${fn} (${kernel}): ${n} vector arithmetic ops`);
  }
  return { ok, lines };
}

/** The demangled text of `file`, via wasm-tools. */
export function moduleText(file) {
  const demangled = execFileSync("wasm-tools", ["demangle", file]);
  return execFileSync("wasm-tools", ["print"], { input: demangled, maxBuffer: 1 << 28 }).toString();
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [build, file] = process.argv.slice(2);
  if (!build || !file) {
    console.error("usage: kernels-are-vector.mjs <simd128|scalar> <module.wasm>");
    process.exit(2);
  }
  const { ok, lines } = check(build, moduleText(file));
  for (const l of lines) console.log(l);
  console.log(ok ? `kernels-are-vector: ${build} passes` : `kernels-are-vector: ${build} FAILS`);
  process.exit(ok ? 0 : 1);
}
