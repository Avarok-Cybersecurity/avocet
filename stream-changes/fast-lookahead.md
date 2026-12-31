presets: superfast veryfast
quality-run: 53008522344
measured: ed69a88f5456be01b10b43f59aa8696d76130d9d
kind: improvement

superfast and veryfast look ten frames ahead: macroblocks that later pictures copy get lower
QPs, and a B picture's quantiser step is 1.3 times a P picture's instead of 1.6. Both search for
scrolls and code no B picture across one; elsewhere they keep their one B picture between
anchors without comparing costs. veryfast chooses the 4x4 or the 8x8 transform for inter
macroblocks as superfast does. faster and fast, which the identity gate does not cover, look
ten frames ahead too. ultrafast and the rows from medium on keep their streams.

Against avocet before, on the mean of the standard clips the bitrate at equal quality falls by
11.9 % in VMAF and 3.1 % in PSNR at superfast, and by 13.6 % and 5.2 % at veryfast; no judged
clip is worse. Speed at equal quality against x264's presets rises by 14 % at superfast and by
26 % at veryfast on the mean (x86-64, one and four threads). Both stay behind x264.

It costs something too:

- Memory: the frames looked ahead are held. At 1080p a one-thread encode peaks near 110 MiB
  where it was 48 MiB, at 720p near 51 MiB where it was 23 MiB (x264 superfast and veryfast:
  91 and 134 MiB at 1080p).
- Delay: a frame leaves the encoder ten frames later.
- Time on content that gains nothing: the lookahead's half-resolution searches run on every
  frame. sintel with AQ: speed at equal quality against x264 falls by 11 to 20 %, although
  its bits fall by 8 to 9 %. pedestrian_area without AQ: 3 to 6 % lower.

Scrolling text gains most (measured locally: 80 % fewer bits on a scrolled web page), as it
already did in the rows from faster on.
