// Types of @avarok/avocet (design 1.4).

/** Every `AvocetError.code`; the module's `errorCodes()` returns the same list. */
export type AvocetErrorCode =
  | "invalid-option"
  | "load"
  | "unknown-preset"
  | "unknown-input"
  | "frame-size"
  | "freed"
  | "zero-dimension"
  | "odd-dimension"
  | "zero-fps"
  | "qp-out-of-range"
  | "unsupported"
  | "deblock-out-of-range"
  | "chroma-qp-offset-out-of-range"
  | "too-many-slices"
  | "no-level-fits"
  | "out-of-range"
  | "unsupported-input"
  | "config";

export class AvocetError extends Error {
  readonly name: "AvocetError";
  readonly code: AvocetErrorCode;
  constructor(code: AvocetErrorCode, message: string);
}

export type PresetName =
  | "ultrafast"
  | "superfast"
  | "veryfast"
  | "faster"
  | "fast"
  | "medium"
  | "slow"
  | "slower"
  | "veryslow"
  | "placebo";

/** Frame layouts: planar I420, NV12, or packed 8-bit RGBA / BGRA (canvas, VideoFrame). */
export type InputLayout = "i420" | "nv12" | "rgba" | "bgra";

export type Rate = { crf: number } | { qp: number } | { bitrateKbps: number; vbvKbit?: number };

/** Every option is required: there are no hidden defaults. */
export interface EncoderOptions {
  /** Even, > 0. */
  width: number;
  height: number;
  /** [numerator, denominator]. */
  fps: [number, number];
  input: InputLayout;
  preset: PresetName;
  rate: Rate;
  /** Frames between IDR pictures, or a single IDR picture. */
  keyint: number | "infinite";
  /** false: each NAL unit is prefixed by its size, 4 bytes big-endian (MP4). */
  annexb: boolean;
}

export interface NalInfo {
  /** nal_unit_type (H.264 Table 7-1). */
  type: number;
  /** Byte offset of the unit's start code or length prefix in `encode`'s result. */
  offset: number;
  length: number;
}

export interface FrameInfo {
  keyframe: boolean;
  type: "IDR" | "I" | "P" | "B";
  /** The slice QP rate control chose for this frame (macroblocks vary around it with AQ). */
  qp: number;
  nals: NalInfo[];
}

export interface Encoder {
  /** Bytes of one frame in the input layout, planes tightly packed in order. */
  readonly frameLength: number;
  /** SPS, PPS and avocet's SEI. */
  headers(): Uint8Array;
  /**
   * The NAL units of the next frame in decoding order; a copy, valid after later calls.
   * With B pictures (presetDefaults().bframes > 0 and keyint above 1) frames come out
   * late: empty while a frame waits for the anchor after it.
   */
  encode(frame: Uint8Array | Uint8ClampedArray): Uint8Array;
  /** The last frame encode or flush returned, or null before the first. */
  lastFrame(): FrameInfo | null;
  /** Frames delayed by B pictures, coded now; empty without them. */
  flush(): Uint8Array;
  /** The AVCDecoderConfigurationRecord (avcC) for MP4 muxers. */
  decoderConfig(): Uint8Array;
  /** Releases the encoder's wasm memory; any later call throws `freed`. */
  free(): void;
}

export interface PresetRow {
  preset: PresetName;
  entropy: "cavlc" | "cabac";
  intra4x4: boolean;
  deblock: { alpha: number; beta: number } | null;
  slices: number;
  chromaQpOffset: number;
  keyint: number | "infinite";
  /** Scene-cut sensitivity, 0 (off) to 100. */
  scenecut: number;
  /** Non-reference B pictures between anchors (frames are then returned late; see flush). */
  bframes: number;
  /** Variance AQ strength, or null when AQ is off. */
  aqStrength: number | null;
}

export type Build = "simd128" | "scalar";

/** Module file names by build. */
export const BUILDS: Readonly<Record<Build, string>>;
/** A module that is valid exactly when the engine supports simd128. */
export const SIMD_PROBE: Uint8Array;
/** The first build `validate` accepts. */
export function chooseBuild(validate: (bytes: Uint8Array) => boolean): Build;

/** Loads one build before the first encoder (optional; "auto" otherwise). */
export function init(build: Build | "auto"): Promise<Build>;
/** The loaded build, or null before loading. */
export function loadedBuild(): Build | null;
export function createEncoder(opts: EncoderOptions): Promise<Encoder>;
/** The preset table row behind `name`. */
export function presetDefaults(name: PresetName): Promise<PresetRow>;
export function errorCodes(): Promise<AvocetErrorCode[]>;
