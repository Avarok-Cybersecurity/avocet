# Comparing with the H.264 files YouTube makes

Measures how many bits avocet and x264 (medium, slow, slower) need for the quality of an H.264 file
that YouTube made of the same clip. There are no results here yet.

**Speed is not compared.** How long YouTube's encoder takes cannot be measured from outside: the
wait after an upload includes queues and work on other formats, on unknown machines.

These tools never contact YouTube to fetch anything. A person uploads the clips to their own
channel and downloads their own files with the button in YouTube Studio.

## Steps

1. `cargo build --release` in `bench/drivers/avocet`; FFmpeg (with libvmaf) and x264 on the path.
2. `bench/youtube/prepare.py <dir>` fetches the clips and writes, for 1080p and 720p, the source
   (`.y4m`) and a lossless copy to upload (`.mp4`, H.264 at QP 0, checked frame by frame). If YouTube
   refuses the lossless file, make one at a very high bitrate and say so with the result: YouTube
   then starts from slightly worse frames than we do.
3. Upload the **720p** files as private videos, one per clip, and wait until processing has finished.
4. In YouTube Studio: Content, the video's menu, Download. Studio gives an MP4 "in either 720p or
   360p", depending on the video's size, at most five times a day per video
   ([YouTube Help](https://support.google.com/youtube/answer/56100)). That is why the 720p clips are the
   ones to compare: a 1080p upload would come back scaled by YouTube, and scaling is not encoding.
5. `bench/youtube/compare.py --source <dir>/tractor_720p.y4m --youtube <downloaded.mp4> --out <results>`

The Studio file may not be the exact stream that viewers get. The page below shows what the player
receives, so the two can be held against each other.

## What the comparison does

- Reads the delivered file's bitrate (video only), size, frame rate, profile, picture types and
  key-frame distances. Another codec, size or frame rate is an error.
- Finds the source frame each delivered frame shows. Dropped or repeated frames are an error.
- Encodes the same frames with both encoders at the same bitrate and at six CRFs, with one thread,
  AQ on, and YouTube's longest key-frame distance. YouTube's other settings are unknown.
- Reports VMAF, XPSNR-Y and PSNR-Y at the same bitrate, and the bits each encoder needs for each
  score of YouTube's file, interpolated on its curve. With four or more files of one clip and size
  (`--youtube` repeated) it also prints a BD-rate; Studio normally gives only one.

x264 here is tuned for how pictures look (its default), which costs PSNR. Judge by VMAF and XPSNR.

## One video on a page

    bench/youtube/serve.py <results> --port 8741

Then open `http://localhost:8741/?v=<video id>&clip=tractor_720p`. The page holds YouTube's own
embedded player, fields for the values you read, and our files' size and quality from
`<results>/tractor_720p.json`. It does not fetch, capture or record YouTube's media, and its content
policy lets it reach only this server.

- Right-click the video, "Stats for nerds": codec, resolution, frame rate. **Only `avc1` is H.264.** The
  player often gets VP9 or AV1 instead, and those numbers do not belong in this comparison.
- Browser developer tools, Network, filter `videoplayback`: the amount of data. Audio is separate;
  play the clip once from start to end at one fixed resolution.
- Not tried with a real video yet. A private video may refuse to play in an embedded player. Unlisted
  videos can be seen by anyone with the link; whether to use that is the uploader's decision.

## Clips

The first ten seconds of each, except Sintel (frames 480 to 719 of the trailer) and wikipedia (all 130 frames, 4.3 seconds). Whoever uploads grants
YouTube the licence in its terms, so the first three clips, which carry no conditions, are the simplest.

| clip | why | source | terms | credit |
|---|---|---|---|---|
| pedestrian_area, 1080p25 | street, people close to a still camera | [xiph.org](https://media.xiph.org/video/derf/y4m/pedestrian_area_1080p25.y4m) | "Restrictions of use: No restrictions. Copyright: No Copyright" ([ReadMe_1080p.txt](https://media.xiph.org/video/derf/y4m/ReadMe_1080p.txt)) | not required; Taurus Media Technik, via TU München |
| tractor, 1080p25 | moving camera, fine texture | [xiph.org](https://media.xiph.org/video/derf/y4m/tractor_1080p25.y4m) | the same file and terms | not required; Taurus Media Technik, via TU München |
| wikipedia, 1080p30 | screen content, text | [xiph.org](https://media.xiph.org/video/aomctc/test_set/b2_scc/Wikipedia_1920x1080p30.y4m) | "This material is available under the Creative Commons 0 Universal 1.0 license" ([copyright file](https://media.xiph.org/video/aomctc/test_set/b2_scc/Wikipedia_1920x1080p30_Copyright.txt)) | not required; Thomas Daede |
| sintel_trailer, 1080p24 | animation, dark scenes | [xiph.org](https://media.xiph.org/video/derf/y4m/sintel_trailer_2k_1080p24.y4m) | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/): "you can freely reuse and distribute this content, also commercially, for as long you provide a proper attribution" ([durian.blender.org](https://durian.blender.org/sharing/)) | required, in the video's description: "© copyright Blender Foundation \| www.sintel.org", CC BY 3.0, with a note that it is an excerpt, scaled |
