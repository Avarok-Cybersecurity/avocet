# Ultrafast lever g: no Intra NxN in P and B pictures, by SAD, without CABAC

| cfg | options |
|---|---|
| a | (none) |
| g | --intra-nxn-inter 0 |
| d | --cabac --intra-nxn-inter 0 (repeat, so g and d are timed in one job) |

What it answers. c against b already measured dropping Intra NxN alone, under SATD decisions: -9.6 % (aq)
and -7.8 % (psnr) time at 1 thread. g shows whether that carries over to SAD decisions; d against g is
CABAC alone.

## Predictions (written before dispatch; run 52076987221 is the source)

calc = a plus the measured difference c - b.

| | a, measured | g, predicted | basis |
|---|---:|---:|---|
| pedestrian aq VMAF against x264 ultrafast | -0.98 % | +1.8 to +3.8 % | calc +2.8 |
| sintel aq VMAF | -32.19 % | -31 to -29 % | calc -29.9 |
| mean PSNR against x264, points above a | 0 | +1.5 to +3.5 | calc +2.5 |
| time against a, 1 thread, aq | 0 | -4 to -9 % | c - b is -9.6 %; SAD scores an NxN mode cheaper than SATD, so less is saved |
| time against a, 1 thread, psnr | 0 | -3 to -8 % | as above, from -7.8 % |
| time against x264 at equal quality, 1 thread, aq | 1.42x | 1.36x to 1.42x | calc 1.39 |
| the same, psnr | 1.30x | 1.23x to 1.30x | calc 1.25 |

d against g: -14 to -20 points of pedestrian VMAF.

So g is expected to fail the quality gate on pedestrian (above 0), and to be usable only with something
that buys quality back.

## Refuted if
- pedestrian aq VMAF of g is at or below 0: g then passes that cell without CABAC and is a candidate.
- g saves less than 3 % time at 1 thread in aq: Intra NxN is then no lever once decisions use SAD.
- d against g is less than 10 points of pedestrian VMAF (this is the d line that 52076987221 could not test).
