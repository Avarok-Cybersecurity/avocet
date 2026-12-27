"""The CI benchmark's clip list, bench/ci/clips.json (docs/bench/clips.md): the one place a clip is named."""

import json, os

PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "clips.json")

with open(PATH) as _f:
    _DATA = json.load(_f)

FRAMES = _DATA["frames"]
CLIPS = {c["id"]: c for c in _DATA["clips"]}
GROUPS = list(dict.fromkeys(c["group"] for c in CLIPS.values()))


def target(clip):
    """The hull's target bitrate: the historical one where the clip has it, else the rule's."""
    c = CLIPS[clip]
    value = c["target_kbps"] if c["target_kbps"] is not None else c["rule_kbps"]
    if value is None:
        raise SystemExit(f"{clip} has no target bitrate in {PATH}")
    return value


def in_group(group):
    return [k for k, c in CLIPS.items() if c["group"] == group]


def headline(kind):
    """The profile headline's clips: "standard" (its geometric mean) or "extra" (a row of their own)."""
    return [k for k, c in CLIPS.items() if c["headline"] == kind]


def held_out(clip):
    return CLIPS[clip]["held_out"]


def cut_name(clip, frames=FRAMES):
    return f"{clip}_{frames}.y4m"


def main(argv):
    """The plan job's questions: ids; smoke-ids; standard-ids; headline-ids; headline-smoke-ids; of-branch <ref> <clips>; groups <clips>; wasm-groups <clips> (JSON arrays)."""
    if argv == ["ids"]:
        print(",".join(CLIPS))
    elif argv == ["standard-ids"]:
        print(",".join(headline("standard")))
    elif argv == ["smoke-ids"]:
        print(",".join(k for k, c in CLIPS.items() if c["smoke"]))
    elif argv in (["headline-ids"], ["headline-smoke-ids"]):
        print(json.dumps([k for k in headline("standard") + headline("extra")
                          if argv == ["headline-ids"] or CLIPS[k]["smoke"]]))
    elif len(argv) == 2 and argv[0] in ("groups", "wasm-groups"):
        picked = [CLIPS[k] for k in argv[1].split(",")]
        print(json.dumps([g for g in GROUPS if any(c["group"] == g and (argv[0] == "groups" or c["wasm"])
                                                   for c in picked)]))
    elif len(argv) == 3 and argv[0] == "of-branch":
        group = next((g for g in GROUPS if argv[1].endswith(f"-{g}")), None)
        picked = [k for k in argv[2].split(",") if group is None or CLIPS[k]["group"] == group]
        if not picked:
            raise SystemExit(f"branch {argv[1]} selects group {group}, which has none of {argv[2]}")
        print(",".join(picked))
    elif argv == ["markdown"]:
        print(markdown())
    else:
        raise SystemExit("usage: clips.py ids | smoke-ids | standard-ids | headline-ids | headline-smoke-ids | of-branch <ref> <clips> | "
                         "groups <clips> | wasm-groups <clips> | markdown")


def markdown():
    """docs/bench/clips.md's tables, from clips.json."""
    def kbps(v):
        return "—" if v is None else f"{v:g}"
    rows = ["| clip | group | content | size | frames used | held out | wasm | profile headline | target kbit/s (historical) | "
            "target kbit/s (rule) | SHA-256 of the cut |", "|---|---|---|---|---|---|---|---|---:|---:|---|"]
    lic = ["| clip | source | licence | attribution | licence text |", "|---|---|---|---|---|"]
    for k, c in CLIPS.items():
        first = c["first_frame"]
        rows.append(f"| {k} | {c['group']} | {c['content']} | {c['width']}x{c['height']} | {first}–{first + FRAMES - 1} | "
                    f"{'**yes**' if c['held_out'] else 'no'} | {'yes' if c['wasm'] else 'no'} | {c['headline'] or 'no'} | "
                    f"{kbps(c['target_kbps'])} | {kbps(c['rule_kbps'])} | `{c['sha256']}` |")
        lic.append(f"| {k} | {c['url'] or c['generator']} | {c['licence']} | {c['attribution']} | {c['licence_source']} |")
    return "\n".join(rows + [""] + lic)


if __name__ == "__main__":
    import sys
    main(sys.argv[1:])
