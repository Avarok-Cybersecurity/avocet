# Ultrafast levers h and i: a smaller search range (existing switch, no code)

| cfg | options |
|---|---|
| a | (none; range 32) |
| h | --merange 8 |
| i | --merange 16 |

Why: 52081289799 (120 frames, aq). On pedestrian 19 % of searches take over 10 diamond steps and make 64 % of
all steps; sintel is alike. The window is centred on the best start candidate and a step moves one
sample, so range r allows at most 2r steps away from the start. Steps past the 8th are 42 % of all steps,
past the 16th 21 %, past the 24th 10 %.

## Predictions (written before dispatch; guessed from those shares)

| against a | h | i |
|---|---:|---:|
| diamond steps, pedestrian and sintel | -21 to -42 % | -5 to -21 % |
| time at 1 thread, pedestrian and sintel, aq | -1 to -4 % | 0 to -2 % |
| time at 1 thread, fourpeople and johnny | within 1 % | within 1 % |
| pedestrian aq VMAF, points | +0.5 to +3 | 0 to +1 |
| sintel aq VMAF, points | 0 to +3 | 0 to +1 |

## Refuted if
- h saves under 1 % time on both pedestrian and sintel at 1 thread, aq (then long descents are not worth chasing);
- h costs over 3 points of VMAF on either.
Pedestrian aq VMAF is -0.98 % against x264 ultrafast, so h passes the gate only if it costs under about 1 point.
