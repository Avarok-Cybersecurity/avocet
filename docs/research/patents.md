# H.264/AVC patents: licensing, expiry and how distributors handle them

Research note for avocet. Status as of 2026-12-23. Not legal advice. Every
statement is followed by a source key; the sources, with retrieval dates, are
listed at the end. Where sources disagree or are silent, this note says so.

## 1. The Via LA AVC/H.264 patent portfolio licence

Via Licensing Alliance ("Via LA") administers the AVC/H.264 pool [S1][S4].
It was formed when "Via Licensing Corp acquired MPEG LA in April 2023"; MPEG
LA had run the pool before [S3].

**Scope.** The licence "provides access to essential patent rights for the
AVC/H.264 (MPEG-4 Part 10) digital video coding standard (including
Multiview Video Coding (MVC) profiles)" used in set-top boxes, PC software,
mobile devices, Blu-ray, game machines, cameras, video services, "free
broadcast television services and other products" [S1]. "The same terms
apply whether one or more profiles is used" [S1].

**Section 1 — codec manufacture and sale (encoders, decoders, end
products).** A "unit" is a decoder, an encoder, or a product with one of
each [S1]. Two categories, with the same schedule: "Products sold to End
Users and OEMs for PCs (except for products that are part of a personal
computer's operating system)" and "Products incorporated into a personal
computer's operating system at the time of sale" [S1].

| Units per year (annual reset) | Fee per unit |
|---|---|
| 1 – 100,000 | $0.00 (available to one legal entity in an affiliated group) |
| 100,001 – 5,000,000 | $0.20 |
| 5,000,001 and more | $0.10 |

Enterprise cap: $9.75M per year from 2017 (earlier: $3.5M 2005–06 rising to
$8.125M in 2016) [S1]. The grant "Includes right to manufacture and sell AVC
encoders and decoders with the right of End Users to use them for personal
and consumer (including internal business) purposes without remuneration but
not for other uses"; coverage is effective from 2002-01-01, back royalties
from 2005-01-01 [S1].

**Section 2 — content and streaming.**

- Title-by-title: titles of 12 minutes or less $0.00; longer titles the lower
  of 2% of the first arm's-length sale price or $0.02 per title [S1].
- Annual streaming fees by category (OTT, FAST, social media, cloud gaming,
  cable/satellite, over-the-air) in tiers: Tier 1 $4.5M (OTT/FAST/social/
  cloud gaming) or $3.75M (cable/satellite/OTA); Tier 2 $3.375M or $2.5M;
  Tier 3 $2.25M or $1.25M; "Small/nascent" $100K. Tier thresholds are by
  subscribers, daily users, monthly active users, customers or households
  (for example OTT Tier 1 is 100M+ subscribers, small/nascent < 5M) [S1].
- Enterprise cap for this section, cumulative across categories: $9.75M per
  year from 2017 [S1].
- Streaming Media (2026-03-17) reports that the tiered schedule "applies only
  to previously unlicensed implementers seeking a license starting in 2026"
  and that licensees with an active licence at the end of 2025 kept their
  earlier terms; Via LA did not issue a press release [S5].

**Internet-broadcast-free provision.** On 2010-08-26 MPEG LA announced that
royalties would not be charged for H.264-encoded internet video that is free
to end users, "for the life of the license" [S4][S5]. The current Via LA
summary page, as retrieved, contains no "Internet Broadcast AVC Video"
category or equivalent statement; its FAST category covers "free,
ad-supported live or linear television channels" and carries a fee [S1].
Streaming Media's article does not say whether the 2010 provision survives
under the 2026 schedule [S5]. Whether it still applies is therefore not
established by the public sources reviewed here.

**Completeness of the pool.** Via LA states that "no assurance is or can be
made that the License includes every essential patent", that participation
is voluntary for patent holders, and that users "may have to negotiate
licenses for essential patents that are not included" [S1]. Patent
litigation over H.264 outside the pool has occurred (e.g. Nokia v. HP and
Amazon, 2023) [S4].

## 2. Expiry timeline by region

Via LA publishes a patent list (Attachment 1, updated 2026-11-01) and an
"Active" list of patents still listed as in force; neither gives expiry
dates [S2][S6]. The dates below come from secondary analyses.

| Region | Latest expiry reported | Source and caveats |
|---|---|---|
| United States | 2031-05-22 (US 8,374,237, Dolby); also US 9,356,620 (Siemens) 2030-11-26 | Meta-Wiki estimate [S7]; Wikipedia says US 9,356,620 lasts "at least until November 2030" [S4]. Both numbers appear on Via LA's 2026-11-01 Active list [S6]. |
| Brazil | 2030-11-10 (BR PI0304568-4) | Meta-Wiki estimate [S7]; on the Active list [S6]. |
| Malaysia | in force, no date given | Meta-Wiki [S7]; the Active list contains about 11 MY entries [S6]. |
| Europe (EP) | 2025-01-26 for the patents Meta-Wiki considers (EP 1709801, EP 2384002) | Meta-Wiki [S7]. The Active list still contains EP validations in about 30 European states (e.g. about 61 DE entries) [S6]. |
| Japan | 2025-08-09 for the patents Meta-Wiki considers | Meta-Wiki [S7]; the Active list still has about 143 JP entries [S6]. |
| China | 2025-08-16 for the patents Meta-Wiki considers | Meta-Wiki [S7]; the Active list still has about 142 CN entries [S6]. |
| Canada | 2024-03-30 | Meta-Wiki [S7]; the Active list has about 22 CA entries [S6]. |
| Korea, India, Mexico, Hong Kong, others | no analysis found | The Active list has entries for these (e.g. about 87 KR, 44 IN, 41 MX) [S6]. |

Counts marked "about" were made by this note's author from a text extraction
of the Active list PDF [S6]. They count listed numbers, including EP
validations, not patent families, and are approximate.

Why the analyses and the Active list differ:

- Meta-Wiki considers only H.264 "Version 3 / High Profiles" and patents
  with a priority date before 2005-03-01, says expiry dates of patents still
  in force are estimates, and says many later US patents are continuations
  whose necessity for those profiles is unknown [S7].
- The 2026-11-01 Active list includes recently granted, high-numbered
  patents, for example US 12,764,288, EP 4,510,587 and CN 122179587, among
  them a family held by B1 Institute of Image Technology [S6]. Their expiry
  dates and the parts of the standard (and later versions of it) they are
  asserted against are not stated on the list; the cross-reference chart
  maps patent families to sections of the standard [S1].
- Streaming Media reports that "many but not all patents have expired", most
  of them in the Baseline and Main profile areas, and quotes counsel that
  maturity "changes the economic context, not the legal framework" [S5].

Summary: as of 2026-12, published analyses place the last expiries of the
original-standard patents around November 2030 (Brazil, US) to May 2031
(US), and the Via LA Active list still lists patents in the US, Europe,
Japan, China, Korea and elsewhere, including later-filed families whose
expiry has not been publicly analysed.

## 3. How existing projects and distributors handle it

**x264 (VideoLAN).** x264 is "released under the terms of the GNU GPL"
(version 2) and "is also available under a commercial license"; enquiries go
to x264licensing@videolan.org [S8]. The page carries no patent statement
[S8]. The commercial licence covers copyright; this note found no public
statement that it includes a patent licence.

**Cisco OpenH264.** Source is under the two-clause BSD licence. When a
project uses the source, "the team is responsible for paying all applicable
license fees"; when it uses "the binary module distributed by Cisco", "Cisco
will cover the MPEG LA licensing fees" [S9]. Cost-free use of the binary
requires that the project "must download it at the time the product or
project is installed"; Cisco "will not be liable for any licensing fees
incurred by other parties" [S9].

**FFmpeg.** On whether FFmpeg is patent-encumbered: "We do not know, we are
not lawyers so we are not qualified to answer this"; it warns that "MPEG LA
is vigilant and diligent about collecting for MPEG-related technologies"
[S10]. FFmpeg is LGPL-2.1-or-later, but enabling GPL parts makes all of it
GPL, and its LGPL checklist says to avoid "GPL libraries (notably libx264)"
[S10].

**Firefox.** "OpenH264 is not packaged with Firefox; it is downloaded and
updated from Cisco's servers automatically"; it has been used since desktop
Firefox 33 for WebRTC [S11]. Mozilla's support article says operating
systems supply H.264 playback, and OpenH264 enables WebRTC calls where they
do not [S12]. As of Firefox 68 the plugin "will no longer be available for
new installations of Firefox on Android" [S13].

**Chrome / Chromium.** The Chromium project lists H.264 under "Proprietary
Video Codecs (Limited to Google Chrome)"; the `proprietary_codecs` build
flag defaults to false [S14]. WebRTC's software H.264 build flag
`rtc_use_h264` defaults to on only for Chrome-branded builds [S15].

**Operating-system codecs.** Windows ships the Media Foundation H.264 video
encoder (`Mfh264enc.dll`, Baseline/Main/High, Windows 7+) [S16]. Apple's
VideoToolbox gives apps "hardware-accelerated video encoding and decoding"
[S17]. In the browser, WebCodecs offers "browser-native interfaces", and
"individual devices and browsers may only support a subset" of codecs [S18].
Using one of these encoders means the encoder was supplied by the OS or
browser vendor, not by the application.

**Linux distributions.**

- Fedora builds OpenH264 in its own infrastructure but has Cisco distribute
  it, through the `fedora-cisco-openh264` repository (enabled by default
  since Fedora 33), so that Cisco's fee coverage applies; FFmpeg
  (`ffmpeg-free`), GStreamer and Firefox use it there [S19]. Fedora lists
  OpenH264 as something it may build but not distribute, because "one of
  the terms of the patent grant is that Cisco must distribute the binaries"
  [S20]. x264 is packaged in the third-party RPM Fusion "free" repository
  [S21].
- Debian ships both `x264` (e.g. 2:0.165.3223 in sid/forky) and `openh264`
  (built from source, 2.7.0+dfsg in sid) in its `main` archive area [S22].

**Independent pure-Rust encoders.** The registry pages of `less-avc`,
`rusty_h264` and `oxideav-h264` were checked; none contains a patent
statement [S23].

## 4. What this means for a source-only library under MIT OR Apache-2.0

- A copyright licence covers the code's copyright. The MIT licence text
  contains no patent grant [S24]. Apache-2.0 §3 grants a patent licence only
  for "patent claims licensable by such Contributor that are necessarily
  infringed by their Contribution(s)" [S25]; it does not license patents
  held by others, such as the H.264 pool's licensors.
- Neither licence therefore gives users a licence to patents essential to
  H.264. Under the Via LA terms, royalties attach to the making and selling
  of encoder/decoder units and to certain content and streaming services
  [S1]; responsibility for any licence lies with whoever makes, distributes
  or uses the product in a jurisdiction where patents are in force. Cisco's
  arrangement shows the same split: fees are covered only for binaries it
  distributes, not for builds from its BSD source [S9].
- A no-cost route under the pool exists below 100,000 units per year per
  legal entity group [S1]; whether a given product needs a licence at all
  depends on the jurisdiction, the profiles used and the patents in force
  there (Section 2).

## 5. Proposed patent notice (for README/NOTICE)

> **Patent notice.** avocet implements the H.264/AVC video coding standard
> (ITU-T H.264 | ISO/IEC 14496-10). Patents essential to that standard are
> held by third parties, some of which remain in force in some countries as
> of 2026. avocet's licence (MIT OR Apache-2.0) covers copyright in the
> source code. It does not grant any licence to patents held by others,
> including patents licensed through the Via LA AVC/H.264 patent pool.
> Anyone who builds, distributes or uses products containing avocet is
> responsible for determining whether a patent licence is needed in their
> jurisdiction and for obtaining it. The avocet authors distribute source
> code only and pay no patent royalties on anyone's behalf. This notice is
> not legal advice.

## Sources (all retrieved 2026-12-23)

| Key | Source |
|---|---|
| S1 | Via LA, AVC/H.264 licensing programme: https://www.via-la.com/licensing-programs/avc-h-264/ |
| S2 | Via LA, AVC Attachment 1 (Nov. 1, 2026): https://www.via-la.com/wp-content/uploads/2026/11/Final-November-1-2026-AVC-Attachment-1.pdf |
| S3 | Wikipedia, MPEG LA: https://en.wikipedia.org/wiki/MPEG_LA |
| S4 | Wikipedia, Advanced Video Coding (Licensing section and its citations, incl. the 2010 MPEG LA release https://web.archive.org/web/20131107135621/http://www.mpegla.com/Lists/MPEG%20LA%20News%20List/Attachments/74/n-10-08-26.pdf): https://en.wikipedia.org/wiki/Advanced_Video_Coding |
| S5 | Streaming Media, "H.264 Streaming Fees: What Changed, Who's Affected and What It Means" (2026-03-17): https://www.streamingmedia.com/Articles/News/Online-Video-News/H.264-Streaming-Fees-What-Changed-Whos-Affected-and-What-It-Means-173935.aspx |
| S6 | Via LA, AVC Active Attachment 1 (Nov. 1, 2026): https://www.via-la.com/wp-content/uploads/2026/11/Final-Nov.-1-2026-AVC-Active-Attachment-1.pdf |
| S7 | Meta-Wiki, "Have the patents for H.264 MPEG-4 AVC expired yet?" (last edited 2026-12-19): https://meta.wikimedia.org/wiki/Have_the_patents_for_H.264_MPEG-4_AVC_expired_yet%3F |
| S8 | VideoLAN, x264: https://www.videolan.org/developers/x264.html |
| S9 | OpenH264 FAQ: https://www.openh264.org/faq.html |
| S10 | FFmpeg, Legal: https://ffmpeg.org/legal.html |
| S11 | Mozilla wiki, Media/openh264 (live page blocks automated clients; read via the Wayback Machine): https://web.archive.org/web/2026/https://wiki.mozilla.org/Media/openh264 |
| S12 | Mozilla Support, OpenH264 plugin article (via Wayback): https://web.archive.org/web/2026/https://support.mozilla.org/en-US/kb/open-h264-plugin-firefox |
| S13 | Mozilla Support, Firefox for Android OpenH264 (marked no longer maintained; via Wayback): https://web.archive.org/web/2026/https://support.mozilla.org/en-US/kb/firefox-android-openh264 |
| S14 | Chromium, Audio/Video: https://www.chromium.org/audio-video/ |
| S15 | WebRTC commit "Add 'is_chrome_branded' guard to the default of 'rtc_use_h264'": https://webrtc.googlesource.com/src//+/d3070f43b19f503246be4ebad425d87568a71ce0 |
| S16 | Microsoft Learn, H.264 Video Encoder: https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder |
| S17 | Apple Developer, Video Toolbox: https://developer.apple.com/documentation/videotoolbox |
| S18 | MDN, WebCodecs API: https://developer.mozilla.org/en-US/docs/Web/API/WebCodecs_API |
| S19 | Fedora wiki, OpenH264: https://fedoraproject.org/wiki/OpenH264 |
| S20 | Fedora wiki, Non-distributable RPMs: https://fedoraproject.org/wiki/Non-distributable-rpms |
| S21 | RPM Fusion package database, free/x264: https://admin.rpmfusion.org/pkgdb/package/free/x264/ |
| S22 | Debian sources API: https://sources.debian.org/api/src/x264/ and https://sources.debian.org/api/src/openh264/ |
| S23 | lib.rs: https://lib.rs/crates/less-avc, https://lib.rs/crates/rusty_h264, https://lib.rs/crates/oxideav-h264 |
| S24 | Open Source Initiative, MIT License: https://opensource.org/license/mit |
| S25 | Apache License 2.0: https://www.apache.org/licenses/LICENSE-2.0.txt |
