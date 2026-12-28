presets: ultrafast
quality-run: 52186186689
measured: acd8c2d92dc41287624927627edf0d94a7091133
kind: trade

ultrafast codes CABAC instead of CAVLC, and tries only Intra 16x16 in P and B pictures. x264's
ultrafast codes CAVLC. The profile stays Main. `--no-cabac`, `--profile baseline`,
`--tune fastdecode` and `--tune zerolatency` code CAVLC and keep their streams.

Against avocet before, the bitrate at equal quality falls by 12 % in VMAF and XPSNR and by 10 %
in PSNR on the mean of the standard clips (run 52155341463). Against x264 ultrafast avocet needs
fewer bits on every judged clip and metric.

It costs something too:

- Encoding speed at the same bitrate: 5 to 9 % lower on the mean on x86-64 (parkrun 19 to 27 %
  lower, pedestrian_area 2 to 5 % higher). The pictures are better at that bitrate.
- Decoding: FFmpeg's software decoder needs about 1.6 times the CPU time (1.2 to 2.5 times,
  docs/bench/decode-cost.md).
- Speed at equal quality against x264 falls on some content. parkrun in psnr mode: 13 % in this
  run and 18 % in the one before (52175939538), one thread. fourpeople: level in this run, 4 to
  5 % slower in the one before. johnny about 3 % and screen_share 4 to 7 % (52155341463).
