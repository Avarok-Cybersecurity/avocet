"""What the timing suites (hull-1t time, mt, hull-wasm) time a cell at, and a timed cell's round:
its figures at the target and the record of its streams (bench/ci/bracket.py)."""

import os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bracket  # noqa: E402
import common as c  # noqa: E402


def floor_of(sweep, encoder, clip, preset):
    """The sweep's floor line for a cell that cannot reach the target (bench/ci/bracket.py), or None."""
    return next((p for p in sweep if p.get("kind") == "floor" and p["encoder"] == encoder and p["clip"] == clip
                 and p["preset"] == preset), None)


def timed_cells(sweep, clip):
    """The interleaved cells that have timing points, and those points (floor cells are not timed)."""
    ref = {cell: timing_points(sweep, cell[0], clip, cell[1]) for cell in c.interleaved_cells()}
    return [cell for cell in ref if ref[cell]], {cell: pts for cell, pts in ref.items() if pts}


def timing_points(sweep, encoder, clip, preset):
    """The latest sweep's points a cell is timed at, by rate: its matched point (the CRF within 2 %
    of the target), or the two whose rates bracket the target (bench/ci/bracket.py); None for a floor."""
    if floor_of(sweep, encoder, clip, preset):
        return None
    pts = [p for p in sweep if p.get("kind") == "point" and p["encoder"] == encoder and p["clip"] == clip
           and p["preset"] == preset and (p["matched"] or p.get("bracket"))]
    if not pts:
        sys.exit(f"no sweep point for {encoder} {clip} {preset}")
    if pts[-1]["matched"]:
        return [pts[-1]]
    pair = sorted(pts[-2:], key=lambda p: p["kbps"])
    if [p.get("bracket") for p in pair] != ["below", "above"]:
        sys.exit(f"sweep for {encoder} {clip} {preset}: an unpaired bracket point")
    return pair


def encode_points(encoder, path, preset, points, threads, stream):
    """One encode at each timing point's CRF, each to its own file: [(figures, sha256, bytes, file)]."""
    out = []
    for i, p in enumerate(points):
        file = f"{stream}.{i}"
        figures = c.encode(encoder, path, preset, p["crf"], threads, file)
        out.append((figures, c.sha256(file), os.path.getsize(file), file))
    return out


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
