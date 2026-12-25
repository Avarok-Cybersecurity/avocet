"""Bytes of an Annex B H.264 stream by NAL unit type (ITU-T H.264 7.3.1, 7.4.1): where a stream's
bits go at the coarsest level, without help from the encoder. Pure: takes the stream's bytes."""

import re

KINDS = {1: "non-IDR slices", 5: "IDR slices", 6: "SEI", 7: "SPS", 8: "PPS", 9: "AUD"}


def split(data):
    """{kind: bytes, start code included} for each NAL unit type present."""
    heads = [m.end() for m in re.finditer(b"\\x00\\x00\\x01", data)]
    # a unit starts at its start code, three bytes or four (a zero byte first)
    begins = [h - 4 if h >= 4 and data[h - 4] == 0 else h - 3 for h in heads]
    out = {}
    for i, h in enumerate(heads):
        end = begins[i + 1] if i + 1 < len(heads) else len(data)
        if end > h:
            kind = KINDS.get(data[h] & 0x1F, f"type {data[h] & 0x1F}")
            out[kind] = out.get(kind, 0) + end - begins[i]
    return out
