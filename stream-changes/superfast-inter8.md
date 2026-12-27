presets: superfast
quality-run: 52137055284
measured: 9342ee7611e40da1e731808c0b729e1e1b1b35ab
kind: improvement

superfast chooses the 4x4 or the 8x8 transform for each coded inter macroblock, by comparing the
sums of absolute Hadamard coefficients of its luma residual. Every other preset keeps its streams.

Against avocet before, the bitrate at equal quality falls by 2.5 % on the mean in VMAF and in
PSNR, and no judged clip is worse. An encode at the same bitrate takes 1 to 2 % longer on
x86-64, and speed at equal quality against x264 superfast rises by 2 % on the mean: avocet
superfast stays slower than x264's.
