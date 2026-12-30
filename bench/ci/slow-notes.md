# avocet's medium, slow and slower against x264's: skips compared with motion, three B pictures, diamond search at medium and slow

Time is measured at equal quality: x264 at the clip's target bitrate, avocet at the CRF that gives the same VMAF (aq) or PSNR (psnr).

## Predictions (written before dispatch)

- medium 0.95x to 1.03x at one thread and 1.00x to 1.08x at four: 11 % more instructions at equal CRF, 8 % fewer bits. It may miss 1.00x at four.
- slow 0.95x to 1.02x / 0.94x to 1.00x: 7 % more instructions, 8 % fewer bits.
- slower as in run 52824558522 (0.887x / 0.913x), its stream is unchanged.

This run adds: several B pictures between anchors only where prediction leaves under 45 % of intra. Pedestrian and sintel change most; the means should stay within 2 % of run 52838845192.
