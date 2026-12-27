# CABAC at ultrafast, with and without Intra NxN in P and B pictures

Encoder: main at 6d00a30. One job per clip and mode; each job times every configuration and x264's presets.

| cfg | options |
|---|---|
| a | (none: CAVLC, Intra NxN on; the preset today) |
| b | --cabac |
| d | --cabac --intra-nxn-inter 0 |

Clips: the three standard ones, johnny, and two not yet measured with CABAC: parkrun (high bitrate, so the
most bins per macroblock) and screen_share. x264's ultrafast stays as it is, with CAVLC.

## Predictions (written before dispatch)

Source: 52081811360 at 657048f, before the merges that made ultrafast about 5 % faster (#90, #91, #93).
Standard clips, 1 thread; "calc" combines measured differences, "guess" the rest.

| | a | b | d | basis |
|---|---:|---:|---:|---|
| BD-rate against a, VMAF, aq | 0 | -13 to -17 % | -11 to -13 % | d measured -12.2 %; b calc (NxN is worth 2 to 3 points) |
| time against a at the target bitrate, aq | 0 | +8 to +14 % | -1 to +4 % | d measured about +1 %; b calc (NxN is 9 % of time) |
| the same, 4 threads | 0 | +8 to +15 % | 0 to +6 % | guess: frame threads wait for rows, not for the entropy coder |
| time against x264 at equal quality, aq | 1.34x to 1.42x | 1.17x to 1.27x | 1.13x to 1.21x | calc |
| the same, psnr | 1.23x to 1.31x | 1.16x to 1.26x | 1.15x to 1.23x | calc |
| parkrun: time against a | 0 | +12 to +25 % | +4 to +15 % | guess, from its bins per macroblock |
| screen_share: BD-rate of d against a | | | worse than b's by 5 points or more | guess: Intra 4x4 matters most there |

## Decision rule

A configuration becomes the default if (1) its BD-rate against x264 ultrafast is at most 0 in every clip and
metric of both modes, on all six clips (or, on parkrun and screen_share, no worse than a where a itself is
above 0); and (2) its time against x264 at equal quality is lower than a's on the mean of the standard clips
at 1 and at 4 threads in both modes, and no clip is worse than a by more than 3 % there. If both pass, the
one with the lower mean time at equal quality over the four mode and thread pairs wins; within 1 % of each
other, b wins because it changes one thing.

## Refuted if
- neither b nor d lowers the mean time at equal quality by 5 % or more at 1 thread in aq, or
- either raises it at 4 threads.
