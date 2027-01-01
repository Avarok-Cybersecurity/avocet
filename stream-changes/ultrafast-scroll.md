presets: ultrafast
quality-run: 53088617807
measured: 111c67337477b6d80e5e7582a22a7cf635cb8f46
kind: trade

ultrafast searches for a scroll as superfast and veryfast do (#115, #117): a picture that moved by
whole rows is predicted from the shifted reference. The distance is read off one column in
sixteen; camera pictures leave the search there, and their streams do not change.

Speed at equal quality against x264, ultrafast, geometric mean of ten clips (runs 53088617807,
53088621227 and 53088623604), before to after:

| runner | 1 thread, aq / psnr | 4 threads, aq / psnr |
|---|---|---|
| ubuntu-24.04 | 0.85 to 1.09 / 0.85 to 1.14 | 0.82 to 1.03 / 0.86 to 1.09 |
| macos-15 | 1.26 to 1.51 / 1.31 to 1.58 | 1.06 to 1.22 / 1.05 to 1.29 |

The gain is wikipedia (0.56 to 2.72 on ubuntu, one thread, aq), screen_share (0.66 to 1.48) and
debugging (0.77 to 1.04). It is a trade: pictures that do not scroll pay for the sample and get
nothing. On ubuntu the eight clips whose streams do not change run 0 to 3 % slower at one thread
(fourpeople 2.0 %, johnny 2.4 %, kristenandsara 1.6 %, pedestrian_area 2.5 %, sintel 2.7 % with
aq) and up to 5 % at four (sintel 5.0 %, fourpeople 3.8 %).
