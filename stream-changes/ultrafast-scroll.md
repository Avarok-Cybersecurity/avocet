presets: ultrafast
quality-run: 53063588801
measured: 6c91f2f27994cbd2f6a0706149c73b34a1c46de2
kind: trade

ultrafast searches for a scroll as superfast and veryfast do (#115, #117): a picture that moved by
whole rows is predicted from the shifted reference. Camera pictures leave the search after a
quarter of their columns, and their streams do not change.

Speed at equal quality against x264, ultrafast, geometric mean of ten clips (runs 53063588801,
53063594352 and 53063597838; shaky_baseball was not timed), before to after:

| runner | 1 thread, aq / psnr | 4 threads, aq / psnr |
|---|---|---|
| ubuntu-24.04 | 0.81 to 1.01 / 0.85 to 1.08 | 0.80 to 1.01 / 0.84 to 1.04 |
| macos-15 | 1.27 to 1.48 / 1.35 to 1.54 | 1.04 to 1.25 / 1.01 to 1.22 |

The gain is wikipedia (0.55 to 2.50 on ubuntu), screen_share (0.65 to 1.41) and debugging (0.76 to
0.99). It is a trade: pictures that do not scroll pay for the search and get nothing, 3 to 4 % on
the standard clips and up to 9 % on a talking head (fourpeople 0.99 to 0.90, kristenandsara 1.04
to 0.96 on ubuntu, one thread, aq).
