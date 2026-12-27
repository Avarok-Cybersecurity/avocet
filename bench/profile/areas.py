"""The one table that sorts profile entries of both encoders into areas (bench/profile/README.md).

An entry is a chain of frames, innermost first: (function, source file) pairs, from a perf sample
resolved through the binary's inlining records, or from a callgrind cost line (the inlined file,
then the enclosing function). The first frame a rule matches decides the area; frames that say
nothing about the work (the Rust core library, bounds-checked load helpers, dispatch tables) are
skipped so that their cost goes to the code they were inlined into.

Rules match regular expressions against the function name, the file path or the object
(binary or shared library). x264 entries are matched by their symbol names as they appear in
the profile and by the path of the object file the debug records name.
"""

import re

AREAS = [
    "SATD/SAD",
    "integer ME",
    "sub-pel",
    "intra decision",
    "mode decision",
    "transform/quant",
    "deblock",
    "entropy",
    "MC/interpolation",
    "lookahead/rate control",
    "threading sync and idle",
    "frame I/O and plumbing",
    "unclassified",
]

# Frames skipped while looking for the frame that names the work.
NEUTRAL = [
    ("file", r"/library/core/src/"),
    ("file", r"/library/alloc/src/(vec|slice|boxed|raw_vec)"),
    ("file", r"avocet-simd/src/(x86|neon)/load\.rs$"),
    ("file", r"avocet-simd/src/table\.rs$"),
    ("file", r"avocet-core/src/kernels/table\.rs$"),
    ("file", r"/(stdarch|core_arch)/"),
    ("func", r"^(core|alloc)::"),
]

# (area, field, pattern), tried in order; field is "func", "file" or "obj".
RULES = [
    # --- operating system and runtime -------------------------------------------------------
    ("threading sync and idle", "func", r"futex|^__schedule|^schedule$|^schedule_|finish_task_switch|try_to_wake_up|"
                                        r"sched_yield|do_sched_yield|pthread_cond|pthread_mutex|__lll_lock|"
                                        r"lll_lock|pthread_join|nanosleep|cpuidle|native_safe_halt"),
    ("threading sync and idle", "file", r"/library/std/src/(sys/sync|sync|thread|sys/pal/unix/futex|"
                                        r"sys/pal/unix/thread)"),
    ("threading sync and idle", "file", r"avocet/src/pool/(sync|progress|workers|wavefront)\.rs$"),
    ("threading sync and idle", "file", r"avocet/src/frames/(shared|dispatch)\.rs$"),
    ("threading sync and idle", "func", r"threadpool|thread_sync|frame_cond_|cond_wait|cond_broadcast|"
                                        r"x264_8_thread|threadslice|sync_frame_list|lookahead_shift"),
    ("frame I/O and plumbing", "obj", r"kernel|vmlinux"),
    ("frame I/O and plumbing", "func", r"^(__)?mem(cpy|move|set)|_memcpy|_memset|__memcpy|__memset|"
                                       r"clear_page|copy_user|page_fault|do_anonymous_page"),
    # --- avocet, by source file -------------------------------------------------------------
    ("lookahead/rate control", "file", r"avocet-core/src/(kernels/halve|input/summary)\.rs$|avocet-simd/src/halve_rows\.rs$"
                                       r"|avocet-simd/src/(x86|neon)/(halve|lowres|sums)\.rs$"),
    ("deblock", "file", r"avocet-core/src/deblock/|avocet-simd/src/x86/dbk|avocet-simd/src/neon/(deblock|edges)"
                        r"|avocet/src/pool/deblock\.rs$"),
    ("MC/interpolation", "func", r"\b(avg2|chroma_mc|chroma_body|chroma_h|chroma_v)"),
    ("transform/quant", "file", r"avocet-simd/src/x86/(sse41_px|sse41_quant|avx2_quant|avx2_dct8|avx2_idct8|dct8|hadamard8)\.rs$|avocet-simd/src/dct8"
                                r"|avocet-simd/src/neon/(hadamard8|idct|quant|quant16)\.rs$|avocet-core/src/transform/"
                                r"|avocet-core/src/analysis/(block|inter_code|inter8|lossless)\.rs$|avocet-core/src/inter/skip\.rs$"),
    ("SATD/SAD", "file", r"avocet-core/src/kernels/(sad|satd|simd128)\.rs$|avocet-simd/src/x86/(sad_avg|sse41|avx2)\.rs$"
                         r"|avocet-simd/src/neon/(sad|satd)\.rs$"),
    ("MC/interpolation", "file", r"avocet-core/src/kernels/mc\.rs$|avocet-core/src/inter/(interp|chroma_mc|weight|bpred)\.rs$"
                                 r"|avocet-simd/src/(neon/(mc|half)|x86/avx2_half)\.rs$|avocet/src/pool/halfpel\.rs$|avocet-core/src/analysis/bpred\.rs$"),
    ("sub-pel", "file", r"avocet-core/src/inter/refine\.rs$"),
    ("integer ME", "file", r"avocet-core/src/inter/(search|mvpred|direct)\.rs$|avocet-core/src/analysis/motion\.rs$"),
    ("intra decision", "file", r"avocet-core/src/intra/|avocet-core/src/analysis/(luma4|luma8|luma16|decide|chroma)\.rs$"),
    ("mode decision", "file", r"avocet-core/src/analysis/(pmb|bmb|cost|decision)\.rs$"),
    ("entropy", "file", r"avocet-core/src/entropy/|avocet-core/src/bitstream/|avocet/src/pool/entropy\.rs$"),
    ("lookahead/rate control", "file", r"avocet-core/src/ratecontrol/|avocet-core/src/analysis/(aq|weights)\.rs$"
                                       r"|avocet/src/pool/lookahead\.rs$|avocet/src/frames/look\.rs$"),
    ("integer ME", "file", r"avocet-core/src/inter/mod\.rs$"),
    ("SATD/SAD", "file", r"avocet-core/src/kernels/mod\.rs$"),
    # avocet functions by module path, for frames whose file is a library helper.
    ("deblock", "func", r"avocet_(core::deblock|simd::\w+::(dbk|dbk_io|deblock|edges))::"),
    ("MC/interpolation", "func", r"avocet_simd::\w+::(sse41_px::(avg2|chroma)|(avx2_half|half|mc)::)"
                                 r"|avocet_core::(inter::(interp|chroma_mc|weight)|kernels::mc)::"),
    ("transform/quant", "func", r"avocet_(core::transform|simd::(\w+::)?(avx2_quant|avx2_i?dct8|sse41_quant|sse41_px|idct|quant|dct8|hadamard8))"),
    ("SATD/SAD", "func", r"avocet_(simd::\w+::(sse41|avx2|sad|sad_avg|satd)|core::kernels::(sad|satd|simd128))::"),
    ("sub-pel", "func", r"avocet_core::inter::refine::"),
    ("integer ME", "func", r"avocet_core::(inter::(search|mvpred|direct)|analysis::motion)::"),
    ("intra decision", "func", r"avocet_core::(intra|analysis::(luma4|luma8|luma16|decide|chroma))::"),
    ("mode decision", "func", r"avocet_core::analysis::(pmb|bmb|cost|decision)::"),
    ("entropy", "func", r"avocet_core::(entropy|bitstream)::"),
    ("lookahead/rate control", "func", r"avocet_core::(ratecontrol|analysis::(aq|weights)|kernels::halve|input::summary)::"
                                       r"|avocet_simd::(\w+::)?(halve|halve_rows|lowres|sums)::"),
    ("frame I/O and plumbing", "file", r"avocet-(core|simd)/src/|avocet/src/|bench/drivers/avocet/"),
    # --- x264, by symbol name ---------------------------------------------------------------
    ("lookahead/rate control", "func", r"slicetype|lowres|lookahead|ratecontrol|rc_analyse|x264_8_rc_|"
                                       r"adaptive_quant|ac_energy|mbtree|weights_analyse|pixel_var|"
                                       r"frame_init_lowres|update_vbv|rate_estimate|qp2qscale|qscale2"),
    ("deblock", "func", r"deblock"),
    ("entropy", "func", r"cabac|cavlc|bs_write|nal_escape|nal_encode|x264_8_macroblock_write|"
                        r"block_residual_write|bitstream|x264_8_nal|eg_size|ue_size|se_size"),
    ("intra decision", "func", r"predict_(4x4|8x8|16x16|8x8c|8x16c)|intra_(sad|satd|sa8d|mbcmp)|"
                               r"mb_analyse_intra|analyse_intra|intra_rd|predict_lossless"),
    ("sub-pel", "func", r"refine_subpel|me_refine|subpel|qpel"),
    ("integer ME", "func", r"me_search|x264_8_me_|predict_mv|mvpred|pred_mv|mb_predict_mv|direct_"),
    ("SATD/SAD", "func", r"pixel_(sad|satd|sa8d|ssd|hadamard|asd8|ads)|_sad_|_satd_|_sa8d_|hadamard_ac|"
                         r"ssd_nv12|pixel_ssim"),
    ("MC/interpolation", "func", r"mc_luma|mc_chroma|get_ref|pixel_avg|hpel_filter|mc_weight|"
                                 r"x264_8_mb_mc|mb_mc_|weight_cache|offsetadd|offsetsub|mc_copy|avg_weight"),
    ("transform/quant", "func", r"dct|quant|zigzag|decimate|coeff_last|coeff_level|denoise|trellis|"
                                r"macroblock_encode|mb_encode|probe_skip|optimize_chroma|idct|sub4x4|sub8x8|"
                                r"sub16x16|add4x4|add8x8|add16x16|cbp_|nnz"),
    ("mode decision", "func", r"macroblock_analyse|mb_analyse|analyse_|x264_8_analyse|rd_cost|ssd_mb|"
                              r"mb_cache_mv|psy_trellis|lambda"),
    ("frame I/O and plumbing", "func", r"macroblock_cache|cache_load|cache_save|slice_write|slice_init|"
                                       r"frame_expand|expand_border|plane_copy|frame_copy|read_frame|y4m|"
                                       r"x264_8_frame_|encoder_encode|x264_encoder|memcpy_aligned|memzero|"
                                       r"prefetch|macroblock_slice|macroblock_thread|frame_filter|"
                                       r"bipred_init|x264_8_macroblock_|encoder_frame_end|main\b|^encode_frame|"
                                       r"x264_malloc|x264_free|x264_8_encoder|interleave_chroma|deinterleave"),
    # x264 objects named by the debug records' file paths, for anything above missed.
    ("SATD/SAD", "file", r"x264.*/common/(x86/)?(pixel|sad)"),
    ("MC/interpolation", "file", r"x264.*/common/(x86/)?mc"),
    ("transform/quant", "file", r"x264.*/(common/(x86/)?(dct|quant|trellis)|encoder/macroblock)"),
    ("deblock", "file", r"x264.*/common/(x86/)?deblock"),
    ("entropy", "file", r"x264.*/(encoder/(cabac|cavlc|set)|common/(x86/)?(cabac|bitstream))"),
    ("intra decision", "file", r"x264.*/common/(x86/)?predict"),
    ("integer ME", "file", r"x264.*/(encoder/me|common/mvpred)"),
    ("mode decision", "file", r"x264.*/encoder/(analyse|rdo)"),
    ("lookahead/rate control", "file", r"x264.*/encoder/(slicetype|ratecontrol|lookahead)"),
    ("threading sync and idle", "file", r"x264.*/common/threadpool|x264.*/encoder/lookahead"),
    ("frame I/O and plumbing", "file", r"x264.*/(common|encoder|input|output)/|x264\.c$"),
    ("frame I/O and plumbing", "obj", r"ld-linux|libc\.so|libm\.so|libgcc"),
]

_NEUTRAL = [(f, re.compile(p)) for f, p in NEUTRAL]
_RULES = [(a, f, re.compile(p)) for a, f, p in RULES]
assert all(a in AREAS for a, _, _ in RULES), "every rule names an area of AREAS"


def _hit(field, value):
    return any(f == field and value and rx.search(value) for f, rx in _NEUTRAL)


def classify(chain, obj=""):
    """chain: [(function, file path)], innermost first; obj: the binary or library. -> area.
    A frame whose file is a library helper is matched by its function name only, and one whose
    function is a library function by its file only."""
    for fn, fl in chain:
        func, path = fn or "", fl or ""
        use_func, use_file = not _hit("func", func), not _hit("file", path)
        for area, field, rx in _RULES:
            if field == "obj" or (field == "func" and not use_func) or (field == "file" and not use_file):
                continue
            value = func if field == "func" else path
            if value and rx.search(value):
                return area
    for area, field, rx in _RULES:
        if field == "obj" and obj and rx.search(obj):
            return area
    return "unclassified"
