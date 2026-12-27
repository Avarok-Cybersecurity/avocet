# Ultrafast levers: one counted run on main after #74 (and after #79's timing)

Measured tree: main at 657048f for every configuration (after #74, #84-#86, #88, #32 and the revert of #79). The predictions below were written before those landed and are unchanged.

Preset ultrafast; all options are bench-driver switches over the preset row. "main" has #74
(ultrafast decides and refines by SAD). Gate cells as bench-ab: 4 clips x (aq VMAF/XPSNR, psnr PSNR),
against x264 ultrafast, plus each config against config a. Report quality and speed at equal quality.

| cfg | options | meaning |
|---|---|---|
| a | (none) | main |
| b | --decision-metric satd --subpel-metric satd | main without #74 (SATD decisions) |
| c | --decision-metric satd --subpel-metric satd --intra-nxn-inter 0 | SATD decisions, no Intra NxN in P/B |
| d | --cabac --intra-nxn-inter 0 | CABAC + SAD + no Intra NxN in P/B |
| e | --cabac --intra-nxn-inter 0 --subme 0 | d + full-sample vectors |
| f | --cabac --intra-nxn-inter 0 --subme 0 --weightp 0 | e + no weighted P |

## Predictions (written before dispatch)

Sources: gate runs 51985428460, 51990914798, 52032551406; ablation 51997452752 (older main, times
likely smaller today). "calc" = sum of measured single-switch costs (additivity checked once: 7.0
predicted, 6.5 measured); "guess" otherwise.

pedestrian aq VMAF against x264 ultrafast (the tight cell), and time at 1 thread against a:

| cfg | ped VMAF | sintel VMAF | mean PSNR vs a | time vs a, 1t | basis |
|---|---|---|---|---|---|
| a | -1.0 % | -32.2 % | 0 | 0 | measured (52032551406) |
| b | -4.3 % | -30.9 % | -3.8 pts | +4 to +8 % | measured quality; time calc |
| c | -0.6 % | -28.6 % | -1 to -2 pts | -4 to +4 % | config 2 of 51985428460; time guess |
| d | -9 to -13 % | -45 to -49 % | -9 to -12 pts | -7 to +2 % | calc |
| e | -4 to -8 % | -35 to -40 % | +2 to +5 pts | -15 to -6 % | calc |
| f | -4 to -8 % | -14 to -20 % | +8 to +12 pts | -22 to -13 % | calc |

Speed at equal quality against x264 (aq, 1t): a about 2.4x slower today; f 1.75x to 2.05x (guess).

## Refuted if
- d: CABAC buys fewer than 10 points of pedestrian VMAF on top of SAD + no Intra NxN (additivity
  of CABAC with the cuts fails).
- e or f: pedestrian VMAF is above -2 % (the cuts cost more together than apart by > 2 points).
- f: time against a is not at least 10 % lower at 1 thread.
- c against b: c saves less than 3 % time at 1 thread (then Intra NxN in P/B is not the larger lever).

CABAC at ultrafast (d-f) is measured only; adopting it is the owner's decision (decode cost,
preset meaning).

## Second question: which configuration cuts SAD/SATD calls per macroblock, and by how much?

Why: on pedestrian ultrafast aq, SAD/SATD is the largest gap to x264 (661 against 217 ns/MB, profile
52040987396). The static screen (52059362042) found no faster 16x16 SATD on Zen 4 or Sapphire Rapids.
Whether the gap comes from the number of calls or from the cost per call is NOT known: x264's
ultrafast call counts have not been read.

Report, from callgrind at 1 thread (pedestrian and sintel, aq, first 30 frames), for a-f:
- calls/MB into each SAD and SATD entry (satd16_body, sse41 satd_body, intra4x4_satd, satd4x4,
  sad16_body, sad16_x4_body, sad8_body, the 4x4 SAD), split by width; and self instructions per call.
- the same two numbers for x264 ultrafast's SAD/SATD functions: names, calls and instructions per call
  from its callgrind profile only.
- ns/MB of the SATD/SAD area, if the run has perf samples for these configurations.

Only superfast's counts are known (8b23927, pedestrian, aq, SATD calls/MB): sub-sample refinement 11.4,
Intra_8x8 8.4, lookahead 3.9, Intra_4x4 3.7 (one call scores every mode of a block), chroma 1.9,
Intra_16x16 1.8, B 0.3. Ultrafast has no Intra_8x8 and a smaller refinement ring.

Predictions for pedestrian (all guessed from those counts):

| step | calls/MB that change |
|---|---|
| b -> a (#74) | SATD falls to the lookahead's ~4; the rest become SAD, and one Intra_4x4 call becomes one SAD call per mode, so TOTAL calls rise by 15-35 |
| b -> c | SATD falls by 3-4 |
| a -> d | SAD falls by 15-35 (the per-mode Intra_4x4 calls); CABAC changes none |
| d -> e | falls by 6-12 (all refinement calls): the largest cut in 16-wide calls |
| e -> f | within 0.5 |

Refuted if e is not the configuration with the fewest 16-wide calls (with f level with it), or if
b -> a does not raise the total. If the b -> a rise is confirmed, a batched 4x4 SAD kernel is the next
candidate for #74's path. If x264's calls/MB are within 20 % of a's, the "we call it too often"
reading is wrong and the gap is cost per call.
