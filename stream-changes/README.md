# Declared stream changes

The identity gate (`.github/workflows/identity.yml`) requires a change to give the same stream
as its merge base in every cell, at every thread count and with every kernel table. A change
that alters the streams of some presets on purpose declares it by **adding** one file here,
`stream-changes/<slug>.md`, with these lines:

```
presets: ultrafast superfast
quality-run: <id of the quality-gate run that measured the change>
measured: <the full SHA that run measured>
```

and any explanation below them.

- Only files this change adds count (`git diff -M --diff-filter=A` against the merge base).
  Files already on the base branch are history and grant nothing; editing or renaming one
  grants nothing.
- The named run must be a `bench.yml` run on the named SHA, or a `bench-ab.yml` run whose
  `AFTER` is the named SHA, and must have concluded `success`; and the codec sources
  (`crates/` and `bench/drivers/`) must be the same at that SHA and at the head. A change to
  them after the measurement needs a new run and a new SHA in the file.
- The declared presets must still give one stream per cell across 1, 2, 4, 8 and 16 threads
  and every table, and must differ from the base in at least one cell; every other preset must
  equal the base.

`bench/ci/declared-changes.sh` checks the declarations and `bench/ci/identity-compare.sh`
applies the rules.
