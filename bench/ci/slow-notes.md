# avocet's medium, slow and slower against x264's

Encoder: main at b8e8e77. One job per clip and mode. avocet's medium, slow and slower code no B
pictures and have no macroblock tree, no trellis and no rate-distortion mode decision; x264's have all of them.

## Predictions (written before dispatch; all guesses)

- BD-rate of avocet against x264's same preset, mean of the standard clips: medium +35 to +60 % (VMAF),
  slow and slower 5 to 15 points worse than medium's.
- x264 medium loses most, in this order, without: B pictures (15 to 25 %), the macroblock tree (10 to 25 %,
  most on the static clips), rate-distortion mode decision (5 to 10 %), trellis (4 to 8 %).
- One B picture lowers avocet medium's rate by 5 to 12 %; three give more than one on the static clips only.
- Time: avocet medium at one thread takes 0.7x to 1.1x x264's.

Tool losses do not add up: each is measured with all the others on.
