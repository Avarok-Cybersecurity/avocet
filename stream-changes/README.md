# Declared stream changes

The identity gate (`.github/workflows/identity.yml`) requires a change to give the same stream
as its merge base in every cell, at every thread count and with every kernel table. A change
that alters the streams of some presets on purpose declares it by **adding** one file here,
`stream-changes/<slug>.md`, with these lines:

```
presets: ultrafast superfast
quality-run: <id of the quality-gate run that measured the change>
measured: <the full SHA that run measured>
kind: <trade | improvement>
```

and any explanation below them.

`kind` is the verdict the run held the presets to, its `AB_GATE_KIND`; without the line it is `trade`.

- **trade**: after is no worse than x264 at the same preset, in every clip and metric.
- **improvement**: for a preset still behind x264. On the standard clips, after's BD-rate against
  before improves on the mean in VMAF and in PSNR, no clip is worse in either by more than the noise
  of the BD-rate, and the speed at equal quality against x264 does not fall on the mean by more than
  the timing noise (`WORST` and `SLOWER` in `bench/ci/gate_improvement.py`).

The rules:

- Only files this change adds count (`git diff -M --diff-filter=A` against the merge base).
  Files already on the base branch are history and grant nothing; editing or renaming one
  grants nothing.
- Only ultrafast, superfast and veryfast may be declared: the presets the identity gate covers.
- The named run must be a `bench-ab.yml` run whose `AFTER` is the named SHA, with
  `AB_SAME_STREAMS: "false"` and every declared preset in `AB_GATE_PRESETS`. It must have
  concluded `success`, and so must its `gate-verdict` job: that job is the quality gate. A
  `bench.yml` run, or a bench-ab run from before the gate, proves nothing.
- What the gate ran must be the merge base's: `bench/ci/gate.py`, `bdrate.py`, `common.py`,
  `clips.py`, `clips.json`, `bench/wp9.py`, the bench-setup action and bench-ab.yml's gate jobs,
  byte-equal at the run's commit and at the merge base. If main changes them, measure again. For an
  improvement that includes what times the builds (`IMPROVEMENT_FILES` in `declared-changes.sh` and
  the ab job), and the run's `BEFORE` must hold the codec sources the measured change was built on.
- The head's codec sources (`crates/` and `bench/drivers/`) must be what merging that SHA into the
  merge base gives: the measured change, nothing added and nothing lost. Any other change to them,
  a resolved conflict included, needs a new run and a new SHA in the file. Taking main in needs
  none, unless another stream change was declared there since: main's other changes keep every
  stream, so the merged encoder gives the measured ones.
- The declared presets must still give one stream per cell across 1, 2, 4, 8 and 16 threads
  and every table, and must differ from the base in at least one cell; every other preset must
  equal the base.

`bench/ci/declared-changes.sh` checks the declarations (its controls:
`bench/ci/test-declared-changes.sh`, the identity workflow's declarations job) and `bench/ci/identity-compare.sh`
applies the rules.
