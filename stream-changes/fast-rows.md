presets: superfast veryfast
quality-run: 53019142923
measured: a3018883ae139844eba8eb435657abd10e10f3ce
kind: improvement

superfast and veryfast look ten frames ahead: macroblocks that later pictures copy get lower
QPs, and a B picture's quantiser step is 1.3 times a P picture's instead of 1.6. Both search for
scrolls and code no B picture across one; elsewhere they keep their one B picture between
anchors without comparing costs.

Both decide by rate and distortion: they code the candidates of one cheap search (diamond,
refined over the cross, no partitions, one reference) and keep the cheapest, each candidate
with the one transform an estimate chose. veryfast also compares a skip with the motion beside
it. veryfast's partition and hexagon searches go: they cost twice the instructions of this for
3 % of the bits. ultrafast, faster, fast and the rows from medium on keep their streams.

Against avocet before, on the mean of the standard clips the bitrate at equal quality falls by
28.5 % in VMAF and 12.8 % in PSNR at superfast, and by 31.2 % and 14.2 % at veryfast; no judged
clip is worse. Speed at equal quality against x264's presets rises by 21 % at superfast on the
mean (x86-64, one and four threads) and doubles at veryfast (2.07).

It costs something too:

- sintel with AQ at superfast: speed at equal quality against x264 falls from 0.67 to 0.45,
  although its bits fall by 26 %. Coding the candidates takes more time there than the bits
  buy back along x264's curve.
- Memory: the frames looked ahead are held. At 1080p a one-thread encode peaks near 110 to
  120 MiB where it was 48 MiB, at 720p near 51 MiB where it was 23 MiB (x264 superfast and
  veryfast: 91 and 134 MiB at 1080p).
- Delay: a frame leaves the encoder ten frames later.
- Until faster and fast follow, they need more bits than veryfast at equal quality (about 10 %
  in PSNR). Their change declares nothing and comes next.
