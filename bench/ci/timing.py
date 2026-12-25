"""A timed cell's round, shared by the mt and hull-wasm suites: its figures at the target and the
record of its streams (bench/ci/bracket.py for a target inside a rate jump)."""

import os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bracket  # noqa: E402
import common as c  # noqa: E402


def at_target(done, clip_fps, target, peak=()):
    """done: [(figures, sha256, bytes, file)] per timing point. (figures at the target, weight)."""
    return bracket.at_target([d[0] for d in done], [c.kbps_of(d[2], c.FRAMES, clip_fps) for d in done],
                             target, peak)


def record(encoder, done, points, clip_fps, target, path, tmp):
    """A cell's first round: its streams and rates, whether they are the sweep's, and, for an x264
    stream that is not (frame threads, ffmpeg.wasm's build), its quality, scored here: at the
    stream's own rate for one point (the report moves it to the target along the sweep's slope),
    or interpolated to the target between the two bracketing streams."""
    rates = [c.kbps_of(d[2], c.FRAMES, clip_fps) for d in done]
    one = len(done) == 1
    rec = {"sha256": done[0][1] if one else [d[1] for d in done], "bytes": done[0][2] if one else [d[2] for d in done],
           "kbps": rates[0] if one else target, "same_every_round": True,
           "same_as_sweep": all(d[1] == p["sha256"] for d, p in zip(done, points))}
    if not one:
        rec["stream_kbps"] = rates
    if encoder == "x264" and not rec["same_as_sweep"]:
        scores = [c.score(d[3], path, tmp) for d in done]
        rec["quality"] = scores[0] if one else bracket.quality_at(scores, rates, target)
    return rec


def same(rec, done):
    """Whether this round's streams are the first round's."""
    shas = done[0][1] if len(done) == 1 else [d[1] for d in done]
    return shas == rec["sha256"]
