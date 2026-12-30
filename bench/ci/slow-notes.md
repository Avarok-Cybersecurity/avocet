# avocet's medium, slow and slower against x264's: skips compared with motion and vectors refined at slower

Time is measured at equal quality: x264 at the clip's target bitrate, avocet at the CRF that gives the same VMAF (aq) or PSNR (psnr).

## Predictions (written before dispatch)

- medium and slow as in run 52378801363 (0.926x / 0.983x, 0.976x / 0.934x): their streams are unchanged.
- slower 0.82x to 0.94x at one thread and 0.85x to 0.98x at four (it was 0.768x / 0.792x): 22 % more instructions at equal CRF, 8 % fewer bits, up to three B pictures.
- fourpeople loses most time, parkrun least.
