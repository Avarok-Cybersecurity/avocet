# avocet's medium, slow and slower against x264's: skips compared with motion, three B pictures, diamond search at medium and slow

Time is measured at equal quality: x264 at the clip's target bitrate, avocet at the CRF that gives the same VMAF (aq) or PSNR (psnr).

## Predictions (written before dispatch)

- medium 0.95x to 1.03x at one thread and 1.00x to 1.08x at four: 11 % more instructions at equal CRF, 8 % fewer bits. It may miss 1.00x at four.
- slow 0.95x to 1.02x / 0.94x to 1.00x: 7 % more instructions, 8 % fewer bits.
- slower as in run 52824558522 (0.887x / 0.913x), its stream is unchanged.

This run adds: several B pictures between anchors only where prediction leaves under 45 % of intra. Pedestrian and sintel change most; the means should stay within 2 % of run 52838845192.

Run 52838845192 measured medium 1.024x / 1.089x and slow 1.035x / 0.988x. This run refines motion beside a skip only where its whole-sample vector costs no more than the skip, at medium and slow (10 % and 8 % fewer instructions, 1.6 % more bits). Prediction: medium 0.93x / 0.99x, slow 0.96x / 0.92x, slower unchanged.

Run 52852591054 measured medium 0.987x / 1.056x, slow 0.979x / 0.971x, slower 0.874x / 0.900x. This run has the same streams, with planning's reading of the frames on the workers instead of the calling thread. Prediction: one thread unchanged within 1 %; four threads 5 to 10 % faster at all three (medium 0.96x to 1.00x).

Run 52862178327 measured medium 0.966x / 1.005x, slow 0.977x / 0.935x, slower 0.862x / 0.866x: medium still misses at four threads. This run has the same streams, a cheaper propagation and eight instead of six pictures in flight at four threads. Prediction: one thread 0 to 2 % faster; four threads 2 to 6 % faster (medium 0.95x to 0.99x).
