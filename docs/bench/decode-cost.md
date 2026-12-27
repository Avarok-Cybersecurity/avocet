# What ultrafast's CABAC costs the decoder

avocet's `ultrafast` codes CABAC; x264's `ultrafast` codes CAVLC. CABAC saves bits and takes
the decoder longer. Measured in run 52175936772 (GitHub-hosted, one job, Intel Xeon 6973P-C,
FFmpeg n9.1-7, software decoding on one thread): CPU time per picture, four clips
(pedestrian_area and sintel 1080p, fourpeople and parkrun 720p), CRF 18 to 34.

| new default (CABAC) against | mean | range |
|---|---:|---|
| avocet's old default (CAVLC), equal VMAF | 1.60x | 1.25x to 2.31x |
| avocet's old default (CAVLC), same CRF | 1.59x | 1.17x to 2.54x |
| x264 ultrafast, equal VMAF | - | 1.21x to 2.04x |

The cost grows with the bitrate. For example, pedestrian_area at VMAF 92.5 takes 3.97 ms a
picture instead of 2.53 ms; fourpeople at VMAF 91 takes 0.71 ms instead of 0.52 ms.
Hardware decoders were not measured.

The old and new streams differ in one more way: the new default tries only Intra 16x16 in P and
B pictures. The table is for the two defaults as a whole.

Where decoding time matters more than bits, `--no-cabac` gives the old default's streams.
`--tune fastdecode` and `--tune zerolatency` code CAVLC as before.
