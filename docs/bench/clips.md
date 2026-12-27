# Benchmark clips

The clips the CI benchmark (docs/design/22-ci-bench.md) runs, in the style of spec 07. The list
itself is `bench/ci/clips.json`: one entry adds a clip, and the tables below are printed from it
by `python3 bench/ci/clips.py markdown` (regenerate them rather than edit them). The clips are
never committed: CI fetches each 120-frame cut by an HTTP range request (spec 07 section 1's
method) or writes it with the clip's generator script, checks its SHA-256 and caches it.

## Rules

- **Licence.** Every clip's terms allow benchmarking and publishing the results. Terms that limit
  use to research or to the development of standards are not accepted for now: SVT's crowd_run
  (real film grain, real 4K), NTIA's RushFieldCuts (field sport) and Noise_Soccer (synthetic
  grain over game footage) wait on that decision, and each is one entry in `clips.json` if it is
  accepted. Netflix's 8-bit 4K set is CC BY-NC-ND (non-commercial) and is not used.
- **Format.** 8-bit 4:2:0 y4m; the cut is the source's header line and frames `first_frame` to
  `first_frame + 119`.
- **Target bitrate.** The four spec 07 clips keep their historical hull targets (design 14, 16).
  Every clip also has a rule target: the bitrate of `x264 --preset veryfast --crf 23 --threads 1`
  on the cut, measured once on the pinned x264 (Ubuntu 24.04's x86_64 package, 0.164.3108, on the
  hosted runners) and pinned here. The architecture matters: the arm64 package of the same version
  gave rates up to 1 % away. Between two x86_64 CPU models the rates differed by at most 0.005 %.
  The hull runs at the historical target where there is one, otherwise at the rule's. The
  ubuntu-24.04 jobs re-measure the rule (`bench/ci/targets.py check`) and fail if it moved.
- **Held out.** Clips marked held out are never used for tuning, PGO or any other decision; the
  report shows them in their own table. parkrun cannot be held out: it has chosen preset rows
  since earlier rounds.
- **Groups.** Each group is its own set of jobs, so no job runs long: spec07 (the original four),
  wide (screen content, talking heads, POV sport), 4k and screen (the
  generated clip).
- **Profile headline.** The headline ratio (`bench/profile/headline.py`) is the geometric mean over
  the clips marked standard. Clips marked extra are run too and shown by themselves.
- **Generated.** screen_share is written by `bench/ci/gen_screen.py`, integer arithmetic only, so the
  same bytes come out on every machine. It is synthetic: it stands in for a shared screen, it is
  not a recording of one.
- **wasm.** The generated clip is not run in the wasm suites. Nor is the 4K cut: their
  harness (`bench/wasm/cell.mjs`) holds the whole 1.5 GB cut in the runtime's memory.
- **Labels.** MountainBike is POV sport (a ride, not a field sport). Shaky_Baseball is 4K by
  resolution but soft and upscaled-looking: it tests 4K frame size, not 4K detail.

## Clips

| clip | group | content | size | frames used | held out | wasm | profile headline | target kbit/s (historical) | target kbit/s (rule) | SHA-256 of the cut |
|---|---|---|---|---|---|---|---|---:|---:|---|
| pedestrian_area_1080p25_300f | spec07 | street, static camera, people close to it | 1920x1080 | 0–119 | no | yes | standard | 4983 | 4196.7 | `5a0eda149662e8bc479f3cdacdc248fafd8d16fa58d6be5319ffbdfcde2221b1` |
| sintel_trailer_1080p24_f480_300f | spec07 | CGI animation, letterboxed | 1920x1080 | 480–599 | no | yes | standard | 4213 | 2764.4 | `0520591f702e7ef4135d56a1076d30b29355272faa50918408bfa355382b364c` |
| fourpeople_720p60_300f | spec07 | video conference, four people, static camera | 1280x720 | 0–119 | no | yes | standard | 1744 | 918.4 | `ebe066fecf224ae016bea74c0b614b624a15bdfa4a3219b3aea7d19cf47f6895` |
| parkrun_720p50_300f | spec07 | pan, runner in a snowy park, high detail | 1280x720 | 4–123 | no | yes | no | 33103 | 12354.3 | `30421639ce84369892c849b3696b8f173c1bcff7c93beb1ffb61c91c1f06f2f4` |
| wikipedia_1080p30 | wide | screen content: desktop and web browser | 1920x1080 | 0–119 | no | yes | no | — | 1532.7 | `0822f0bbc4a1758745ef44e4be166ae11ac71e270624ef180e4348d8e46f5c07` |
| debugging_1080p30 | wide | screen content: code editor and debugger | 1920x1080 | 0–119 | **yes** | yes | no | — | 1219 | `d94ca780191bb4bfb66d4376d4ac9ff1058e21e0262ce105b941e9c3443532b0` |
| johnny_720p60 | wide | talking head, static camera | 1280x720 | 0–119 | no | yes | extra | — | 682.5 | `862c65ed27f03ceff0095dfcf8a12a09b14d27d6305b2531563c26df28524997` |
| kristenandsara_720p60 | wide | talking heads (two), static camera | 1280x720 | 0–119 | **yes** | yes | no | — | 834.1 | `e6f5fc08a021278511b367e1d8d57a887e1a148bc01f1eae5c4e7aa67226b843` |
| mountainbike_1080p30 | wide | POV sport: fast mountain-bike ride, text overlay | 1920x1080 | 0–119 | **yes** | yes | no | — | 33764.5 | `cc16abd11944d0fd9ca34e55a44af24a22b231280b11c67d473c70b2a20120f9` |
| shaky_baseball_2160p60 | 4k | 4K, handheld at a ballpark; soft, upscaled-looking (not a test of 4K detail) | 3840x2160 | 0–119 | no | no | no | — | 18860.6 | `c02ada1a051dee65261f80786842a73e10acdb02457c2fbf2f4c7065fd3bf2ad` |
| screen_share_720p30 | screen | generated screen share: scrolling and typed text, a moving dialog, a pointer | 1280x720 | 0–119 | no | no | extra | — | 355.5 | `6acf186d832ac3eb02378127efad87a36a8d1efc5abaf7d4af0938b657d3ef0f` |

## Sources and licences

Attribution lines are quoted from each clip's licence text (the four spec 07 lines from spec 07). CC BY and CC BY-SA clips are credited here and in any published result that uses them.

| clip | source | licence | attribution | licence text |
|---|---|---|---|---|
| pedestrian_area_1080p25_300f | https://media.xiph.org/video/derf/y4m/pedestrian_area_1080p25.y4m | no restrictions, no copyright | Taurus Media Technik (2001), via TU München | https://media.xiph.org/video/derf/y4m/ftp.ldv.e-technik.tu-muenchen.de/pub/test_sequences/1080p/ReadMe_1080p.txt |
| sintel_trailer_1080p24_f480_300f | https://media.xiph.org/video/derf/y4m/sintel_trailer_2k_1080p24.y4m | CC BY 3.0 | Sintel, © copyright Blender Foundation, www.sintel.org | https://durian.blender.org/ |
| fourpeople_720p60_300f | https://media.xiph.org/video/derf/y4m/FourPeople_1280x720_60.y4m | public domain | Vidyo | https://media.xiph.org/video/derf/ |
| parkrun_720p50_300f | https://media.xiph.org/video/derf/y4m/720p50_parkrun_ter.y4m | no restrictions, no copyright | SVT Sveriges Television (2001), via TU München | https://media.xiph.org/video/derf/y4m/ftp.ldv.e-technik.tu-muenchen.de/pub/test_sequences/720p/ReadMe_720p.txt |
| wikipedia_1080p30 | https://media.xiph.org/video/aomctc/test_set/b2_scc/Wikipedia_1920x1080p30.y4m | CC0 1.0 | Digital Video Sequence "Wikipedia" Author: Thomas Daede | https://media.xiph.org/video/aomctc/test_set/b2_scc/Wikipedia_1920x1080p30_Copyright.txt |
| debugging_1080p30 | https://media.xiph.org/video/aomctc/test_set/b2_scc/Debugging_1920x1080_30fps_8bit_420.y4m | CC BY 4.0 | Digital Video Sequence "Debugging" Copyright (C)  NETFLIX INC.  2021 | https://media.xiph.org/video/aomctc/test_set/b2_scc/Debugging_1920x1080_30fps_8bit_420_Copyright.txt |
| johnny_720p60 | https://media.xiph.org/video/aomctc/test_set/a3_720p/Johnny_1280x720_60.y4m | public domain | This sequence is in the public domain. Author: Vidyo | https://media.xiph.org/video/aomctc/test_set/a3_720p/Johnny_1280x720_60_Copyright.txt |
| kristenandsara_720p60 | https://media.xiph.org/video/aomctc/test_set/a3_720p/KristenAndSara_1280x720_60.y4m | public domain | This sequence is in the public domain. Author: Vidyo | https://media.xiph.org/video/aomctc/test_set/a3_720p/KristenAndSara_1280x720_60_Copyright.txt |
| mountainbike_1080p30 | https://media.xiph.org/video/aomctc/test_set/a2_2k/MountainBike_1920x1080_30fps_8bit.y4m | CC BY-SA 4.0 | Digital Video Sequence "Mountain Bike" Content is subject to CC BY-SA 4.0 license, Copyright (C) Neil Birkbeck | https://media.xiph.org/video/aomctc/test_set/a2_2k/MountainBike_1920x1080_30fps_8bit_Copyright.txt |
| shaky_baseball_2160p60 | https://media.xiph.org/video/aomctc/test_set/e_nonpristine/Shaky_Baseball_3840x2160_5994fps.y4m | CC BY-SA 4.0 | Digital Video Sequence "Shaky_Baseball_3840x2160_5994fps" Content is an excerpt from '「We Love Marines」超絶カワイイッ♥M☆Splash!!MIWA 千葉ロッテマリーンズ', and is subject to CC BY-SA 4.0 license, Copyright (C) 'hirune5656' | https://media.xiph.org/video/aomctc/test_set/e_nonpristine/Shaky_Baseball_3840x2160_5994fps_Copyright.txt |
| screen_share_720p30 | bench/ci/gen_screen.py | MIT OR Apache-2.0 | generated by this repository's script | LICENSE-MIT, LICENSE-APACHE |
