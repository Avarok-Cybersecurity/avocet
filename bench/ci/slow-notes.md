# avocet's medium, slow and slower against x264's, with scroll search, B pictures by content and inter 8x8

Encoder: main at 4e587f1 plus the branches b-by-content and inter-8x8. One job per clip and mode. Time
is measured at equal quality: x264 at the clip's target bitrate, avocet at the CRF that gives the same
VMAF (aq) or PSNR (psnr).

## Predictions (written before dispatch)

- BD-rate against x264's same preset, medium, from the 120-frame runs: standard clips +45 to +65 % (VMAF),
  wikipedia -5 to +10 %, screen_share +15 to +30 %.
- slow and slower no better than medium against their own x264 presets: 5 to 15 points worse.
- Choosing B pictures costs medium 10 to 25 % of its time at one thread (a guess): 0.8x to 1.4x x264 medium.
