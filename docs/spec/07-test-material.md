# 07 — Test material

## 1. The fixed clip set (4 clips, 300 frames each, 8-bit 4:2:0 y4m)

All four come from the Xiph.Org "derf" collection, https://media.xiph.org/video/derf/.
Each clip is an exact byte range of the uncompressed y4m published there, re-headed. No
re-encoding or scaling was done, so the frames are bit-identical to Xiph's files.

| id | File | Source URL | Content | Res / fps | Frames used | Licence / terms |
|---|---|---|---|---|---|---|
| A | `pedestrian_area_1080p25_300f.y4m` | https://media.xiph.org/video/derf/y4m/pedestrian_area_1080p25.y4m | Street, static camera, people passing very close to it (natural camera footage, Sony HDW-F900) | 1920x1080, 25p | 0–299 of 375 | Taurus Media Technik (2001), via TU München. Xiph's ReadMe_1080p.txt says "Restrictions of use: No restrictions. Copyright: No Copyright" |
| B | `sintel_trailer_1080p24_f480_300f.y4m` | https://media.xiph.org/video/derf/y4m/sintel_trailer_2k_1080p24.y4m | CGI animation, letterboxed (black bars top and bottom): an alley scene, then a dragon in flight | 1920x1080, 24p | 480–779 of 1253 | Sintel trailer, © Blender Foundation, durian.blender.org, **CC BY 3.0**. Xiph converted it from 8-bit RGB renders. Credit: "Sintel, © copyright Blender Foundation, www.sintel.org" |
| C | `fourpeople_720p60_300f.y4m` | https://media.xiph.org/video/derf/y4m/FourPeople_1280x720_60.y4m | Video-conference scene, four people at a table, static camera (realtime use case) | 1280x720, 60p | 0–299 of 600 | Marked **public domain** on the Xiph derf page (a Vidyo test sequence) |
| D | `parkrun_720p50_300f.y4m` | https://media.xiph.org/video/derf/y4m/720p50_parkrun_ter.y4m | Panning shot of a man running in a snowy park with trees and water. Highly detailed and hard to code | 1280x720, 50p | 4–303 of 504 (the 4 leading mid-grey frames are skipped) | SVT Sveriges Television (2001). Xiph's ReadMe_720p.txt says "Restrictions of use: No restrictions. Copyright: No copyright" |

Sizes: A and B are 933,121,836 and 933,121,845 bytes. C and D are 414,721,859 and
414,721,835 bytes. That is 2.70 GB on disk in total.

### SHA-256 of the exact files

```
0a77d3f5321a0771cc524288a4215a7edd66069982b3dbd0fffde5ca8564e8d2  pedestrian_area_1080p25_300f.y4m
1d19b7d97f594529351e3d2f2981cf0685b01ade1e4a3c70c81d6c270eb57d2e  sintel_trailer_1080p24_f480_300f.y4m
7f441ad76f5abd9d327927184b895c97eb3d31696a7ea3a6bd758a68ffebb0f9  fourpeople_720p60_300f.y4m
fcb5b5278a1939c7fefe0e691c009434e1b5f57dc839ec7dc986a15d1d2c32de  parkrun_720p50_300f.y4m
```

The y4m stream headers are copied verbatim from the source files:

| id | Header line |
|---|---|
| A | `YUV4MPEG2 W1920 H1080 F25:1 Ip A1:1` |
| B | `YUV4MPEG2 C420jpeg W1920 H1080 F24:1 Ip A1:1` |
| C | `YUV4MPEG2 W1280 H720 F60:1 Ip A0:0 C420jpeg XYSCSS=420JPEG` |
| D | `YUV4MPEG2 W1280 H720 F50:1 Ip A1:1` |

Every frame is `FRAME\n` followed by W·H·3/2 bytes. There are no per-frame parameters.

### Regenerate

The script below needs only curl and python3. It fetches the frame range with an HTTP range
request (about 0.9 GB per 1080p clip and 0.4 GB per 720p clip) and checks every frame
marker. Afterwards, compare against the SHA-256 list above.

```python
#!/usr/bin/env python3
# usage: fetch_y4m.py URL WIDTH HEIGHT FIRST_FRAME COUNT OUT.y4m   (8-bit 4:2:0 y4m only)
import os, subprocess, sys
url, w, h, start, n, out = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5]), sys.argv[6]
head = subprocess.run(["curl", "-s", "-r", "0-1023", url], capture_output=True, check=True).stdout
hdr_len = head.index(b"\n") + 1                      # header line incl. newline
frame = 6 + w * h * 3 // 2                           # "FRAME\n" + planes
assert head[hdr_len:hdr_len + 6] == b"FRAME\n"
first = hdr_len + start * frame
with open(out, "wb") as f:
    f.write(head[:hdr_len]); f.flush()
    subprocess.run(["curl", "-s", "--fail", "-r", f"{first}-{first + n * frame - 1}", url], stdout=f, check=True)
assert os.path.getsize(out) == hdr_len + n * frame
with open(out, "rb") as f:
    for k in range(n):
        f.seek(hdr_len + k * frame); assert f.read(6) == b"FRAME\n", k
```

```sh
B=https://media.xiph.org/video/derf/y4m
python3 fetch_y4m.py $B/pedestrian_area_1080p25.y4m   1920 1080   0 300 pedestrian_area_1080p25_300f.y4m
python3 fetch_y4m.py $B/sintel_trailer_2k_1080p24.y4m 1920 1080 480 300 sintel_trailer_1080p24_f480_300f.y4m
python3 fetch_y4m.py $B/FourPeople_1280x720_60.y4m    1280  720   0 300 fourpeople_720p60_300f.y4m
python3 fetch_y4m.py $B/720p50_parkrun_ter.y4m        1280  720   4 300 parkrun_720p50_300f.y4m
shasum -a 256 *.y4m
```

The four y4m files were moved out of the spec author's working directory to a local media directory on the
spec machine (they are video only); elsewhere, regenerate them with the commands above and check
the SHA-256 sums. Do not commit the y4m files; they are 2.7 GB.

### Why these four

The set covers a range of content, two resolutions and a realtime case:
- A: a natural camera with moderate motion.
- B: clean CGI with large flat areas and letterbox bars. The bars sit on MB rows; 1080 is
  not a multiple of 16, so this also exercises cropping.
- C: conferencing, mostly static. It shows skip, P_Skip and low bitrate behaviour.
- D: very high detail with a camera pan. This is the stress case for motion estimation and
  rate control.

All four have clear terms of use. Smaller test vectors (e.g. 64x64, 176x144 or odd sizes)
can be cut from these with ffmpeg (`-vf crop=…`) and documented next to the test that uses
them.

## 2. Conformance resources (these test decoders)

- **Rec. ITU-T H.264.1 (02/2016)**, "Conformance specification for ITU-T H.264 advanced
  video coding": https://www.itu.int/rec/T-REC-H.264.1/en. It lists each bitstream with its
  profile, level and features.
- The bitstreams are on the ITU AV-Arch FTP mirror:
  https://www.itu.int/wftp3/av-arch/jvt-site/draft_conformance/
  - `AVCv1/`: Baseline, Main and Extended streams such as `BA1_Sony_D`, `BA2_Sony_F`,
    `CABA1_SVA_B`, `CABA3_TOSHIBA_E`, `CANL1_TOSHIBA_G`, `CI_MW_D`, `LS_SVA_D`,
    `MIDR_MW_D`, `NRF_MW_E`, `SVA_BA1_B`, `CVSE2_Sony_B`, plus field and MBAFF streams.
    There is a `00readme_H.264.1(2010).html` index.
  - `FRExt/`: High-family streams such as `FRExt1_Panasonic_D`, `HPCA_BRCM_C`,
    `HPCV_BRCM_A`, `freh*`, `HCAFR*_HHI`, and the Hi422 set.
  - `Professional_profiles/`: High 4:4:4 Predictive and Intra streams (`PPH444P*`,
    `PPH444I*`, `PPCV444I*`), and the High 10 and 4:2:2 Intra streams.
  - `MVC/` and `SVC/`: out of scope.
- These streams exercise **decoders**. They tell an encoder project nothing about rate
  control or compression. They are still useful to avocet in two ways. First, if avocet
  grows a reference decoder or bitstream parser for its own tests, it can validate that
  against them. Second, they are known-good syntax samples for the parsers in avocet's test
  harness.

## 3. How avocet's conformance check works (encoder side)

H.264 does not define encoder conformance. Avocet's correctness criterion is therefore:

1. Each avocet output stream is a conforming bitstream: it decodes without error and with
   no concealment warnings.
2. **Bit-exact reconstruction.** Avocet writes its own reconstructed frames (the in-loop,
   deblocked reference pictures, like x264's `--dump-yuv`). Those frames must equal,
   byte for byte, the output of at least two independent decoders:
   - FFmpeg's native `h264` decoder:
     `ffmpeg -i out.264 -f rawvideo -pix_fmt yuv420p dec.yuv`, then compare SHA-256.
   - **OpenH264**'s decoder (Cisco, BSD-2), e.g. its `h264dec` tool.
     https://github.com/cisco/openh264. Note that this machine's Homebrew FFmpeg 9.1 is not
     built with libopenh264, so the OpenH264 tool has to be built or installed separately.
     OpenH264 decodes Constrained Baseline and, since v2.x, many Main/High streams. It does
     not decode High 4:4:4 Predictive, so lossless streams are checked against FFmpeg only.
3. **Lossless mode** (`--qp 0`): the decoded output must equal the source y4m planes
   exactly. Check it the way this spec checked x264 in 06: SHA-256 of
   `ffmpeg -i out.264 -f rawvideo -pix_fmt yuv420p -` against SHA-256 of
   `ffmpeg -i src.y4m -f rawvideo -pix_fmt yuv420p -`.
4. Run on all four clips above and on small cropped variants, at every preset and RC mode
   avocet supports.
