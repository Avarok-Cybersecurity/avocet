Decisions with fewer instructions (trellis, refinement, partition order, references).

# avocet's medium, slow and slower against x264's, with cheaper decisions

Time is measured at equal quality: x264 at the clip's target bitrate, avocet at the CRF that gives the same VMAF (aq) or PSNR (psnr).

## Predictions (written before dispatch)

- 20 to 30 % less time than main at one thread at each preset; fourpeople at slow under 1.15x, wikipedia at slower under 1.35x.
