# DCP Wizard

[![CI](https://github.com/PostPerfection/dcpwizard/actions/workflows/ci.yml/badge.svg)](https://github.com/PostPerfection/dcpwizard/actions/workflows/ci.yml)

[Documentation](https://postperfection.github.io/dcpwizard/) · [Manual](https://postperfection.github.io/dcpwizard/manual.html)

Digital Cinema Package (DCP) creator, CLI tool and desktop GUI.

DCP Wizard creates consistent CPL, PKL, and ASSETMAP identities for SMPTE and Interop packages. Grok is the JPEG 2000 encoder.

## Overview

DCP Wizard creates valid DCPs (Digital Cinema Packages) from video sources,
image sequences, and WAV audio, conforming to SMPTE ST 429 (Bv2.1) and Interop standards.

Free and open-source alternative to easyDCP Creator+.

## Features

### DCP Creation & Packaging
- **Original Version (OV) DCP** creation from J2K + WAV
- **Pre-build check** on `create`: every refusal the packager can make is made before the encode starts, from one shared check, so a job that cannot be packaged fails in a second instead of after an hour of J2K. `create --check` runs that check plus the advisory hints and stops, encoding nothing and writing nothing under `--output`
- **SMPTE & Interop** standard support
- **2K and 4K** resolution (2048×1080, 4096×2160)
- **Frame rates** 24, 25, 30 fps (2K/4K); HFR 48, 50, 60 fps (2K only)
- **NTSC source rates**: a 23.976, 29.97, 47.952 or 59.94 fps source is packaged at 24, 30, 48 or 60 fps, every frame once, playing 0.1% faster with the sound pulled up by the same 1000/1001. A 59.94 source at 60 fps is held to the 2K SMPTE limits of any 60 fps package
- **Reel splitting** via `create --reel-length <minutes>` (multi-reel CPL, sample-accurate audio and per-reel subtitle boundaries)
- **Explicit reel splits** via `create --split-at <tc>[,<tc>...]` (HH:MM:SS or HH:MM:SS:FF) or `create --split-chapters` (source chapter marks via ffprobe)
- **Custom picture container** via `create --container <2k-scope|...>` or `create --container-dims WxH` (even, within the 2K/4K bound): the container is the raster the picture is encoded at, so a scope package is 2048x858 frames, the CPL's stored area, active area and aspect all read back from that essence, and the container names the 2K or 4K family without `--twok`/`--fourk`
- **Automatic source fitting**: with nothing named, the source is fitted onto the named container nearest its aspect in the 2K or 4K family its size falls in, the way DCP-o-matic picks one, so a 4096x1716 master builds a 4K scope package and a 1920x1080 one a 2K flat package. The source is scaled into the container preserving its aspect, so a 1920x1080 HD master with `--container 2k-scope` encodes at 2048x858 with letterbox bars only where the aspects differ. `--twok`/`--fourk` with no container fit the source onto the full 2048x1080 or 4096x2160 frame instead of refusing it
- **Source picture processing** on `create`: `--crop-left/--crop-right/--crop-top/--crop-bottom <px>` (source pixels, before any rotation), `--auto-crop` with `--auto-crop-threshold <0..1>` (black borders measured over the content), `--fill-crop` (crop to the container aspect so the picture fills the frame), `--deinterlace`, `--denoise`, `--rotate 90|180|270` (clockwise), `--flip horizontal|vertical|both`, `--picture-scale <percent>` (25 to 400, 100 fits the container, over 100 cuts the edges) and `--picture-offset X,Y` (raster pixels, positive moves right and down)
- **Head/tail padding** via `create --pad-head <dur> --pad-tail <dur>` (`48f`/`2s`), with `--pad-color <RRGGBB>` for a filled pad instead of black
- **Trim** via `create --trim-start <dur> --trim-end <dur>` (same syntax), cutting the source before any padding; picture, sound and subtitles move together
- **Still images** via `create --video <image> --still-length <dur>`. Set `--video-fade-in` and `--video-fade-out` in seconds to fade from and to black within the hold
- **Timelines** via `create --timeline <file>`: clips placed at their own start frames, each cut to its own in and out point with its own sound and subtitle, fitted onto one raster and joined into one package with a reel at each reel start. Clips on higher layers composite over the base layer with their alpha and opacity, and a gap in the base layer is black and silent. See [Timeline file](#timeline-file)
- **Source colour space** via `create --source-colourspace rec709|rec1886|p3|rec2020|xyz|logc`, declaring what the source carries, or read from the source's colour tags when the flag is left out (`rec709` for an untagged source). `rec709` linearises with gamma 2.2 like DCP-o-matic's Rec. 709 preset and `rec1886` with gamma 2.4 like its Rec. 1886 preset. P3, Rec.2020 and ARRI LogC3 are converted to X'Y'Z' during the encode
- **Input decode range** override via `create --input-range full|legal`, correcting wrong or absent source range flags
- **Picture bandwidth** via `--video-bit-rate`, held to the DCI cap of 250 Mbit/s (1,302,083 bytes a frame at 24 fps), 450 Mbit/s with `--hdr-dci`
- **CPL / PKL / ASSETMAP / VOLINDEX** generation
- **Multi-version packages** via `create --versions <file>`: one package with several CPLs sharing the same picture/sound essence, differing by subtitle and/or audio track (multiple language versions over one master)
- **Multi-composition packages** via `create-multi --compositions <manifest>`: one CPL per manifest entry, each with its own picture/sound/subtitle, over one shared PKL/ASSETMAP
- **Assemble** a new OV from one or more existing DCPs via `assemble --input <dcp>... --output --title` (reels in order, essence copied byte-identical by UUID), with library items as reels before and after them (`--head-item`, `--tail-item`) and the first input's ratings carried or replaced (`--rating`). An input with closed captions or an auxiliary data track such as Atmos is refused, since only picture, sound and subtitle tracks are copied
- **Edit** CPL metadata (title/annotation/content-kind/issuer) without re-wrapping essence via `edit --input`
- **Decrypt** an encrypted DCP to cleartext via `decrypt --input --output` with `--kdm --recipient-key` or `--keys`. Every essence round-trips: picture, sound, subtitle, closed caption and Atmos
- **Sign-language video** track via `create --sign-language-video <file> --sign-language-lang <rfc5646>` (ISDCF Doc 13, SLVS on sound channel 15)
- **ISDCF content titles** via `create --isdcf-name`: the title is rebuilt to the ISDCF naming convention from what the package actually carries (content type, container aspect, audio and text languages, channel ladder, territory and rating, resolution, studio, date, facility, standard). `--audio-lang`, `--rating AGENCY=LABEL` (repeatable), `--content-version` (repeatable), `--studio`, `--territory-type`, `--isdcf-date`, `--temp-version`, `--pre-release`, `--red-band`, `--two-d-version-of-three-d` and `--version-file` feed it, and the metadata among them lands in the CPL with or without the naming flag. `--subtitles-burnt-in` says the source picture already carries subtitles in `--subtitle-language`, which the name spells in lower case, as it does for a `--burn-subtitle` burn. `--additional-subtitle-languages "nl de"` names the further languages a bilingual subtitle file carries, which the name spells after the subtitle language, `FR-NL-DE`, and the CPL lists in MainSubtitleLanguageList
- **Ratings and content version in the CPL**: `--rating` fills the `RatingList` and the first `--content-version` is the `ContentVersion` LabelText
- **Bv2.1 CompositionMetadataAsset** (ST 429-16) in the first reel of SMPTE CPLs, with `MainSoundConfiguration` derived from the packaged channel count
- **CPL markers** (ST 429-7 `MainMarkers`) in every created composition: FFOC/LFOC by default, or place any of the ten defined markers with `create --marker LABEL=timecode` (repeatable, frame number or HH:MM:SS:FF from the start of the DCP). With reel splitting each marker is written into the reel it falls in, and a frame on a reel boundary is the first of the later reel. FFOC and LFOC are added where they are not given. The GUI build panel has a Markers group with the same rules
- **Re-ingest packaging** via `ingest-package <dir>`: rebuild ASSETMAP and PKL to cover every asset file present (for exported OV/VF folders whose ASSETMAP/PKL omit hardlinked assets), no re-wrap
- **SHA-1 hashing** for integrity verification

### Encoding & Transcoding
- **JPEG 2000 encoding** via Grok (create, pipeline, and DCP transcode paths)
- **CPU encoding** on all available cores. GPU encoding needs Grok's accelerator plugin, a commercial product sold separately, see [GPU builds](#gpu-builds)
- **Video file import**, QuickTime (.mov), MP4, MXF, AVI, MKV
- **Picture MXF import**: a JPEG 2000 picture MXF is accepted as the video, its codestreams are wrapped unchanged and the frame rate is its edit rate. Encrypted and stereoscopic picture MXFs are refused
- **DCP export** via `export`: a DCP of any number of reels, written in reel order, encrypted with a KDM or KEYS.json or not, to ProRes, H.264, H.265, DNxHR or PNG, or its sound alone to WAV. The JPEG 2000 decodes through grok and the decrypted picture stays in memory. The picture is converted back to the master's Rec.709, at gamma 2.2 for `--colourspace rec709` (the default) or 2.4 for `rec1886`, the inverse of what `create` does with the same `--source-colourspace`
- **DCP export in the GUI**: the Tools view runs the same export with the same KDM, recipient key and KEYS.json options, and shows a progress bar with frames and fps
- **DCP re-encode** via `transcode-dcp`: an existing DCP's picture at another bandwidth, or fitted into another container with `--container` or `--container-dims`, keeping its aspect with black bars. Sound and timed text ship unchanged
- **Video transcoding**, ProRes, H.264, H.265 and DNxHR are decoded by ffmpeg straight into the J2K encode
- **Image sequence input**, DPX, TIFF, EXR, PNG, JPEG, BMP
- **Scale / Crop / Letterbox**, target resolution adaptation
- **Colour conversion** to XYZ (DCI, gamma 2.6)
- **Encode QoL** on `create`: `--start-at` (scheduled wall-clock start), `--resume` (reuse on-disk J2K frames after an interruption, survives restarts), average-fps ETA in progress output, `--shutdown-when-done` (power off after a clean encode)

### Encryption & KDM
- **AES-128 essence encryption** of picture, sound, timed text and Atmos, content keys generated with a CSPRNG, encrypted at wrap time
- **Signed SMPTE KDM** (ST 430-1 / 430-3) carrying the DCP's content keys, one per essence (MDIK, MDAK, MDSK, MDEK)
- **Batch KDM**, generate for multiple screens in one pass
- **DKDM re-wrap**, re-issue KDMs from a Distribution KDM
- **KDM formulation** via `--formulation` on `kdm`/`kdm-batch`/`kdm-rewrap` (the four ISDCF Doc 5 spellings; derived from `--device-cert` when omitted)
- **Forensic marking control** via `-p/--disable-forensic-marking-picture` and `-a/--disable-forensic-marking-audio [CHANNEL]`, for press and festival screenings
- **Recipient identity** in Settings > Certificates: the Recipient Certificate a distributor issues KDMs to and the Recipient Private Key that unwraps them, saved as the paths `recipientCert` and `recipientKey`. *Export certificate…* writes a copy of the certificate to send to the distributor and refuses a file that holds anything but certificates. *Import from DCP-o-matic…* and `dcpwizard preferences import-dcpomatic [--config config.xml]` copy the leaf decryption certificate and its private key out of DCP-o-matic's config.xml into the dcpwizard config directory and set both paths, the key file readable by its owner only. Without a path they read the newest config DCP-o-matic itself would load. `decrypt`, `export`, `transcode-dcp` and `watermark` with `--kdm` and no `--recipient-key` use `recipientKey`, and choosing a KDM in the GUI fills an empty recipient key field from it
- **Certificate generation**, X.509 cert chain (root → intermediate → signer)
- **Certificate inspection**, display subject, issuer, validity, thumbprint, CA status

### Subtitles & Captions
- **SRT → SMPTE / Interop subtitle XML** conversion, anchored near the bottom with configurable `--vposition` (percent from the bottom, default 8%)
- **Subtitle packaging** into a DCP timed-text track (ST 428-7 DCST wrapped as an MXF, registered in the CPL) via `create --subtitle`
- **Input formats** beyond SRT: `create --subtitle` accepts `.ass`/`.ssa` (styling + alignment), `.vtt`/`.webvtt`, `.pac` (Screen Electronics PAC, Latin codepage), `.stl` (EBU STL, Tech 3264, every character code table, timecodes kept as written, or Spruce STL, which counts frames at the job's rate), `.scc` (CEA-608 pop-on captions), `.mks`/`.mkv` (Matroska subtitle stream via ffmpeg), `.fcpxml` (captions/titles) and an Interop `DCSubtitle` XML carrying PNG bitmap subs. Styling (italic/bold/underline/colour/size), including SRT's `<i>`, `<b>`, `<u>` and `<font color>` tags, and per-cue alignment/position are carried into the DCST. Text files in any charset are read. Supplied SMPTE DCST XML is still wrapped unchanged.
- **Placement controls** on `create`: `--subtitle-halign left|center|right`, `--subtitle-valign top|center|bottom` (top-anchored subtitles grow downward), `--subtitle-vposition <pct>`, so SRT is no longer always centred-bottom
- **3D subtitle depth** via `create --subtitle-zposition <v>` (SMPTE ST 428-7 Zposition emitted on every cue). Note: the timed-text descriptor's "Z-Position In Use" flag is not set by the current asdcplib writer.
- **RTL subtitles** (`create --subtitle-rtl auto|on|off`, default auto): Hebrew/Arabic is reshaped and reordered to visual order so servers that skip the bidi algorithm render it correctly
- **Auto line-wrap** via `create --subtitle-wrap <chars>`: long `--subtitle` and `--ccap` lines wrap on whitespace (never mid-word), preserving styling
- **Font embedding + subsetting** via `create --subtitle-font <ttf/otf>`: the font is subset to the used glyphs (SMPTE 640 KB limit, fails loud if exceeded) and embedded in the timed-text MXF, referenced by a `LoadFont`; `--subtitle-no-subset` embeds the whole font. Under reel splitting the font is referenced by one shared asset id in every reel.
- **Timed-text appearance** on `create`: `--subtitle-font-size <points>`, `--subtitle-colour <RRGGBB[AA]>`, `--subtitle-effect none|outline|shadow`, `--subtitle-effect-colour <RRGGBB[AA]>`, `--subtitle-fade-up <ms>` and `--subtitle-fade-down <ms>` write the ST 428-7 `Font` attributes and the per-cue fades. Defaults are the ones the track has always carried: 42 points, white on a black shadow, a twelfth of a second each way. An outline is written as the standard's `border`. They style the `--subtitle` track only, so `--ccap` keeps the default appearance
- **Subtitle editing** on standalone files via `subtitle-edit`: `--list` cues, `--shift-ms` all cues, or `--index N` with `--text` / `--set-start-ms`+`--set-end-ms`, written back as SRT (it edits source files, never subtitles inside a finished DCP)
- **Subtitle extraction** from a DCP or subtitle asset back to `.srt` (timed) or `.txt` (text only) via `subtitle-extract`; reads MXF-wrapped ST 428-7 and loose SMPTE/Interop XML, concatenating reels with their timeline offsets
- **Multilingual subtitles** with RFC 5646 language tags
- **Burn-in during the encode** via `create --burn-subtitle <file>` (+ `--burn-subtitle-font <ttf/otf>`): the cues are drawn into the picture as it encodes, so a burnt festival print costs one generation rather than two. Takes SRT, WebVTT, ASS/SSA, PAC, EBU or Spruce STL, SCC, MKS, FCPXML and Interop DCSubtitle, not a supplied SMPTE DCST, and covers video, image sequences and held stills. Burnt text is part of the image and registers no timed-text track; the same file cannot be both, and burning onto an already-X'Y'Z' source or a J2K directory is refused
- **Burn-in appearance** on `create`: `--burn-font-size <pct of frame height>`, `--burn-colour <RRGGBB[AA]>`, `--burn-effect none|outline|shadow`, `--burn-effect-colour <RRGGBB[AA]>`, `--burn-outline-width <pct of text height>`, `--burn-line-height <multiple of text height>`, `--burn-margin <pct of frame height>`, `--burn-x-scale`, `--burn-y-scale`, `--burn-fade-up <ms>` and `--burn-fade-down <ms>`. Each is laid over postkit's burn defaults, so an unnamed one keeps the value it always had. Any of them without `--burn-subtitle` is refused by name
- **Subtitle burn-in as a standalone pass** via `burnin`, for a review copy rather than a package: it writes a video file, so a DCP burn goes through `create --burn-subtitle` instead of this. It takes SRT, ASS/SSA and WebVTT, and a SMPTE or Interop subtitle XML or MXF, which is written out as SRT before the burn. `--font-size`, `--colour <RRGGBB>` and `--position top|center|bottom` style the cues, and `--video-codec <encoder>` with `--crf <n>` name the output encoder and its quality rather than leaving both to ffmpeg's guess from the output file name: `--video-codec libx264 --crf 0` writes a lossless copy

### Audio
- **PCM audio wrapping** (48 kHz)
- **Loudness measurement** via `loudness`: integrated LUFS (ITU-R BS.1770, as EBU R128 and ATSC A/85 both use), true peak and loudness range
- **Loudness normalization** to a target via `create --loudness-target leqm=<db>|lufs=<v>` (with `--true-peak-ceiling`)
- **Channel mapping matrix** via `create --audio-map <IN:OUT[@GAIN],...>`: any source channel to any DCP lane at any gain in dB, summing where several land on one lane. OUT is a lane name (L, R, C, LFE, Ls, Rs, HI, VI, Lc, Rc, BsL, BsR) or a 1-based number. The lanes are DCP channels 1 to 12 in that order, as in ISDCF Doc 4. The track is widened to the smallest DCP sound layout that has every named lane, and the 5.1, 7.1, HI and VI labels follow the lanes the map fills
- **Packaged channel count** via `create --audio-channels 2|6|8|16`: the sound track is filled with silent channels up to the count, so a stereo source ships in a 16-channel container without an upmix. Without the flag 5.1 and 7.1 sources are widened to 16 and every other source is packaged at its own width. The rear surrounds of 7.1 are DCP channels 11 and 12, so 7.1 with a count of 8 is refused. A source wider than the count is refused, with `--audio-map` to fold channels instead
- **Stereo→5.1 upmix** at create via `create --upmix a|b`
- **Audio delay** via `create --audio-delay <ms>` (positive later, negative earlier), keeping the running time
- **Filename channel auto-routing**: point `create --audio` at a directory of mono `name_L.wav`/`_R`/`_C`/`_Lfe`/`_Ls`/`_Rs`… files. The suffix follows the last `_`, `.`, `-` or space, so `name.L.wav` and `name-L.wav` work too, and a file named only by its channel, such as `FL.wav`, is that channel. In the GUI, mono WAVs with one name and a channel suffix become one channel set on the Sound track when dropped on Assets. A file whose suffix names no lane goes to C, two files on one lane are summed, and `--audio-map` rows are the files in lane order, then by name
- **Crossfade join** of two WAVs via `crossfade --a --b -o --overlap`
- **Mid-side decode** via `mid-side-decode -i -o --mid --side`
- **WAV audio** input

### Quality Control
- **Integrated QC** via dcpdoctor (SMPTE Bv2.1 compliance checking)
- **HTML QC report** generation, with a Sound level section: Leq(m) per ISO 21727 for every sound track, against the content kind's limit (82 dB advertisement, 85 dB trailer). `report --scan-picture` adds a Picture section, decoding each picture track for black and frozen runs; it is off by default because the J2K decode is ffmpeg's software one and a feature takes hours, and a report made without it says the picture was not scanned
- **Black and frozen runs while encoding**, opt in with `--detect-picture-findings` or the GUI's *Report black and frozen runs while encoding*, saved as `detectPictureFindings`. ffmpeg's `blackdetect` and `freezedetect` run on a branch of the decode, and each run of 2 seconds or more is logged as a warning. It is off by default because the branch runs on ffmpeg's single filter thread, which slows a GPU encode. `--no-detect-picture-findings` overrides the saved setting, and the job log prints `Picture findings: on` or `off`
- **DCP verification**, validate structure, hashes, XML schemas
- **Markers**, FFOC, LFOC, FFTC, LFTC, FFOI, LFOI, FFEC, LFEC, FFMC, LFMC; the
  default set is FFOC/LFOC, place any of the others with `--marker LABEL=timecode`
  or from the Markers group in the GUI build panel, with the same rules

### HDR & Dolby Vision
- **HDR detection**, auto-detect SDR, HDR10, HDR10+, Dolby Vision, HLG from source
- **Dolby Vision RPU injection** via dovi_tool
- **HDR10 static metadata** injection (SMPTE ST 2086 + CTA 861.3)
- **HDR format conversion**, HDR10 ↔ HLG ↔ SDR tone mapping
- **HDR source delivery** via `create --hdr-to-dci-lut <lut>` (runs the LUT before J2K encode); `--allow-generic-hdr-tonemap` opts into FFmpeg tone mapping with a warning, and is refused with `--hdr-dci`. `create --hdr-dci` authors a DCI HDR Addendum DCP from an HDR master: the picture MXF is stamped with TransferCharacteristic=ST 2084 (PQ), the CPL carries the ST 429-16 `Image Encoding Parameters` extension with EOTF `ST 2084`, and the ISDCF name takes the `HDR1` content modifier. The master's own colour tags name the grade, or `--hdr-source <hdr10|hdr10plus|hlg|pq-p3d65|dolby-vision>` names it (an HDR10+ master and a Dolby Vision profile 8.1 base layer are both read as their HDR10 grade, and Dolby Vision profile 5 is refused). `--hdr-peak-nits <cd/m²>` is the grade's peak luminance, the level the BT.2390 roll-off brings down to the DCI HDR 299.6 cd/m² peak, and for an HLG master the display peak it is rendered for. It defaults to the master's MaxCLL, then its mastering display maximum, then 1000. An SDR or untagged master is refused. `--hdr-to-dci-lut` and `--hdr-already-pq` are the other two paths to PQ. A `--burn-subtitle` or `--watermark` is refused on any of the three: both draw in display RGB and the frames are no longer that. Not available with 3D or reel splitting

### Timeline Conform
- **Timeline conform** from EDL (CMX 3600) / FCP7 XML (xmeml) / FCPX (fcpxml): parse, or with `--media-dir --output` resolve every reel to media and build a finished multi-reel DCP (per-reel encode + wrap + CPL assembly). The reel/asset plan (`conform_plan.json`) and conform manifest are kept as artifacts

### Export & Playback
- **Export DCP** to ProRes, H.264, H.265, DNxHR, image sequence, or WAV for the sound alone
- **Frame extraction**, extract individual frames as images (thumbnails/preview)
- **Frame-accurate preview**: DCP directories, CPLs, picture MXFs and J2K directories decode in process through Grok. The CPU worker pool sustains 2K playback. Stereoscopic J2K plays through Grok too. MP4, ProRes, image sequences and other sources play through glass2glass's g2g-player. An encrypted package or picture MXF asks for the KDM and the recipient private key, or the KEYS.json, then plays its decrypted picture and sound. The keys are reused for that path until the app closes

### Delivery & Automation
- **Copy to drive** with a free-space precheck and post-copy hash verification (USB/CRU); **format-drive** (ext2/ext3, volume label, mounted-target refusal) and **check-drive** (report fs type + label) for cinema hard-drive delivery
- **Watch folder**: `watch DIR --output OUT` builds a DCP from every video file or frame folder dropped into `DIR` once it stops changing, using the file stem as the title and a same-named `.wav` and `.srt` beside it as sound and subtitle. The job log is written beside the package, the source moves into `done/` or `failed/`, `--webhook-url` posts `dcp.created` or `dcp.failed`, `--interval` sets the poll seconds and any `create` flags after `--` apply to every package
- **Job queue** with progress tracking and cancellation
- **REST API** for headless/batch operation
- **Prometheus metrics endpoint** (`GET /metrics`), job counts, daemon status for monitoring
- **Docker container** for CI/CD pipelines
- **CLI scriptable**: every packaging, KDM, QC and delivery feature is a command, the preview player is in the desktop app only
- **Version dashboard**, OV/VF management, territory tracking, distribution matrix export
- **Webhook notifications**, HTTP callbacks on job completion/failure
- **TMS upload**, push a finished package to a theatre management system over sftp (host key checked against `known_hosts`) or ftp, on its own or straight after a build

### Mastering & Compliance
- **DCDM creation**, Digital Cinema Distribution Master (X'Y'Z' 12-bit in 16-bit TIFF) intermediate
- **Visible watermarking** via `watermark`, a text mark (distributor ID/serial) burnt into an existing DCP's JPEG 2000 picture essence, with `--font-size` as a percent of the frame height, `--colour`, `--position top|center|bottom` and `--font`. The picture is decoded, marked and re-encoded at its own average bandwidth unless `--video-bit-rate` names another; sound and timed text ship unchanged, and `--kdm`/`--recipient-key`/`--keys` mark an encrypted source. `create --watermark TEXT` marks at build time instead
- **Trailer packaging**, ratings cards (MPAA/BBFC/FSK), green/red band, countdown leaders; the packaged mp4 is then encoded and wrapped into a real trailer DCP
- **Content version tracker**, SQLite database of which version delivered where and when
- **Accessibility compliance**, read the closed-caption asset and the HI, VI-N and sign-language channels off a package and check them against CVAA, EAA, AODA or Ofcom. Each list below is dcpwizard's own mapping of the access services an instrument names onto DCP tracks rather than a citation, since the EAA, AODA and Ofcom instruments all name access services for broadcast, on-demand or web delivery and none of them names a cinema deliverable:
  - CVAA requires a closed-caption asset and a VI-N narration channel, and recommends an HI mix channel
  - EAA requires a closed-caption asset and a VI-N narration channel, and recommends sign-language video and an HI mix channel
  - AODA requires a closed-caption asset, and recommends a VI-N narration channel and an HI mix channel
  - Ofcom requires a closed-caption asset and a VI-N narration channel, and recommends sign-language video

## Installation

### Pre-built binaries (recommended)

Download from the [GitHub Releases](https://github.com/PostPerfection/dcpwizard/releases/latest) page:

| Platform | CLI | Desktop GUI |
|----------|-----|-------------|
| **Linux** (x86_64) | `dcpwizard-linux-x86_64.tar.gz` | `.deb`, `.rpm`, `.AppImage` |
| **macOS** (Apple Silicon) | `dcpwizard-macos-aarch64.tar.gz` | `.dmg` |
| **Windows** (x86_64) | `dcpwizard-windows-x86_64.zip` | `.msi` |

The CLI links the Grok JPEG 2000 library (libgrokj2k) and FFmpeg dynamically, and each archive carries them, in `lib/` beside the binary or beside the exe in the Windows zip. Unpack the archive and run the binary from where it sits, `LD_LIBRARY_PATH` does not have to be set. On Linux the bundled FFmpeg loads libdav1d, libva, libdrm and libzimg from the system, on Ubuntu 24.04 `sudo apt install libdav1d7 libva2 libva-drm2 libdrm2 libzimg2`. The macOS archive vendors its non-system libraries under `lib/` and runs without Homebrew, and the Windows zip carries libcrypto and the VC++ runtime.

The desktop packages carry libgrokj2k and FFmpeg themselves, in `/usr/lib/dcpwizard`. The package manager pulls in the rest: the ffmpeg program for sound, stills and probes, xmlsec1 and xmllint for verification, curl for certificate fetching, and the system libraries the bundled ones load.

```bash
sudo apt install ./DCP.Wizard_*_amd64.deb    # Debian, Ubuntu
sudo dnf install ./DCP.Wizard-*.x86_64.rpm   # Fedora
```

On Fedora, enable [RPM Fusion](https://rpmfusion.org/Configuration) first: ffmpeg comes from there. Nothing else has to be installed by hand.

The `.AppImage` runs ffmpeg, xmlsec1 and xmllint from the PATH. The `.dmg` and the Windows installers carry FFmpeg too.

The bundled FFmpeg 9.1 is the LGPL build of the [ffmpeg-mpv-builds v3.0.0](https://github.com/PostPerfection/ffmpeg-mpv-builds/releases/tag/v3.0.0) release, whose `ffmpeg-mpv-sources.tar` has its source, and every package carries its licences as `THIRD-PARTY-LICENSES-ffmpeg-mpv.txt`.

### GPU builds

GPU encoding and preview decode need Grok's accelerator plugin, a commercial product sold separately by Grok Image Compression. The released builds encode on the CPU. This section is for a machine that has the plugin.

**GPU encoding on Fedora.** An rpm with the CUDA plugin is built from the plugin's own build directory, the one with `libgpup.so`:

```bash
./scripts/build-fedora-rpm.sh /path/to/grok-gpu-plugin/build /path/to/ffmpeg-mpv-linux-x86_64
```

The RPM is written under `gui/src-tauri/target/release/bundle/rpm`. The plugin is built for one CUDA compute capability, and the file name carries it in the release field, for example `DCP-Wizard-<version>-1.sm75.x86_64.rpm` for a 2080 Ti. `RPM_RELEASE_NUMBER=2` makes a second build of the same version that dnf upgrades over the first. The script fails if either binary needs an FFmpeg soname the rpm does not ship. Remove an installed test build with `sudo dnf remove dcp-wizard`.

That rpm needs two more things on the target machine: the RPM Fusion NVIDIA driver, and a Grok licence entered under Settings. The CUDA runtime is linked into the plugin, so the CUDA toolkit and the NVIDIA Container Toolkit are not needed:

```bash
sudo dnf install akmod-nvidia xorg-x11-drv-nvidia-cuda
sudo akmods --force
sudo reboot
```

**GPU encoding on Ubuntu.** A deb with the CUDA plugin is built inside an Ubuntu 24.04 or 26.04 container with podman, from a Grok source checkout that has the plugin submodule, for one CUDA compute capability. `GPUP_KERNEL_KEY_FILE` names the hex key file the plugin's encode kernels are encrypted with, and `UBUNTU_VERSION` defaults to 24.04:

```bash
UBUNTU_VERSION=26.04 GPUP_KERNEL_KEY_FILE=/path/to/prod_license_key.hex ./scripts/build-ubuntu-deb.sh /path/to/grok/source 86
```

The deb is written under `gui/src-tauri/target/release/bundle/deb`, for example `DCP-Wizard_<version>-sm86.ubuntu26.04_amd64.deb` for an RTX 30 series card, and the script ends by installing it in a plain `ubuntu:26.04` container. Build caches stay in `~/.cache/postperfection/ubuntu26`. Like the rpm, the target machine needs the NVIDIA driver and a Grok licence entered under Settings.

**GPU encoding on Arch Linux.** A pacman package with the CUDA plugin is built inside an `archlinux:base-devel` container with podman, the same way as the deb:

```bash
./scripts/build-arch-package.sh /path/to/grok/source 86
```

The package is written under `gui/src-tauri/target/release/bundle/arch`, for example `DCP-Wizard-<version>-1-sm86-x86_64.pkg.tar.zst`, and the script ends by installing it in a plain `archlinux:base` container. Build caches stay in `~/.cache/postperfection/arch`. Install it with `sudo pacman -U` and remove it with `sudo pacman -R dcp-wizard`. It depends on `nvidia-utils`, so the target machine needs only an NVIDIA kernel module package and a Grok licence entered under Settings.

**GPU encoding on macOS.** A dmg with the Metal plugin is built on a Mac from a local Grok installation that carries it:

```bash
./scripts/build-macos-dmg.sh /path/to/grok/install /path/to/ffmpeg-mpv-macos-arm64
```

The dmg is written under `gui/src-tauri/target/release/bundle/dmg`, and its name carries `metal`, for example `DCP-Wizard-<version>-metal_aarch64.dmg`. Enter a Grok licence under Settings to encode on the GPU.

### Install from source

Every build, the CLI included, links the FFmpeg 9.1 LGPL libraries from a
[PostPerfection/ffmpeg-mpv-builds](https://github.com/PostPerfection/ffmpeg-mpv-builds/releases/tag/v3.0.0)
release, v3.0.0 in CI. Unpack the archive for your platform, here to
`/path/to/ffmpeg-mpv`. On Linux and macOS put its `lib/pkgconfig` first on
`PKG_CONFIG_PATH`, on Windows set `FFMPEG_DIR` to it. On Ubuntu 24.04 install
the packages its `ubuntu-24.04-runtime-packages.txt` lists. On a machine with a distro FFmpeg
also set `FFMPEG_DIR` to it on Linux and macOS: the crates' build scripts put
`$FFMPEG_DIR/lib` first on the link path, ahead of `/usr/lib64`.

#### Linux (Ubuntu/Debian)

```bash
sudo apt-get install -y build-essential cmake libclang-dev pkg-config libxml2-dev libssl-dev libxerces-c-dev libasound2-dev
# For GUI: also install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf

# Grok (libgrokj2k) must be discoverable by pkg-config at build time and its
# shared lib loadable at runtime. Build it from source or install a release, then:
export PKG_CONFIG_PATH="/path/to/ffmpeg-mpv/lib/pkgconfig:/path/to/grok/lib/pkgconfig:$PKG_CONFIG_PATH"
export LD_LIBRARY_PATH="/path/to/ffmpeg-mpv/lib:/path/to/grok/lib:$LD_LIBRARY_PATH"

cd rust
cargo build --release
# Binary at rust/target/release/dcpwizard
```

#### Fedora

```bash
sudo dnf install gcc-c++ cmake clang-devel pkgconf-pkg-config libxml2-devel openssl-devel xerces-c-devel alsa-lib-devel
# For GUI: also install webkit2gtk4.1-devel libappindicator-gtk3-devel librsvg2-devel patchelf
# ffmpeg comes from RPM Fusion

# Grok as in the Ubuntu section, then:
export FFMPEG_DIR=/path/to/ffmpeg-mpv
export PKG_CONFIG_PATH="/path/to/ffmpeg-mpv/lib/pkgconfig:/path/to/grok/lib64/pkgconfig:$PKG_CONFIG_PATH"
export LD_LIBRARY_PATH="/path/to/ffmpeg-mpv/lib:/path/to/grok/lib64:$LD_LIBRARY_PATH"

cd rust
cargo build --release
# Binary at rust/target/release/dcpwizard
```

#### macOS

```bash
brew install pkg-config libxml2 openssl@3 xerces-c

export OPENSSL_DIR=$(brew --prefix openssl@3)
export PKG_CONFIG_PATH="/path/to/ffmpeg-mpv/lib/pkgconfig:$(brew --prefix openssl@3)/lib/pkgconfig:$(brew --prefix libxml2)/lib/pkgconfig:$(brew --prefix xerces-c)/lib/pkgconfig"
export DYLD_LIBRARY_PATH="/path/to/ffmpeg-mpv/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
```

Grok must be on `PKG_CONFIG_PATH` at build time and its shared library
loadable at runtime. After a local grok install (see
[Grok INSTALL.md](https://github.com/GrokImageCompression/grok/blob/master/INSTALL.md)
GPU plugin section):

```bash
export PKG_CONFIG_PATH="/path/to/grok/install/lib/pkgconfig:$PKG_CONFIG_PATH"
export DYLD_LIBRARY_PATH="/path/to/grok/install/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
```

Homebrew's ffmpeg is **not** the one CI uses. It is built without libzimg, so
the HDR decode chain has no `zscale` filter. Install the same arm64 9.0.1
build as `.github/workflows/ci.yml` and put it first on `PATH`:

```bash
base=https://ffmpeg.martin-riedl.de/download/macos/arm64/1787073674_9.0.1
mkdir -p "$HOME/ffmpeg-bin"
for tool in ffmpeg ffprobe; do
  curl -fsSL --retry 5 --retry-all-errors -o "$tool.zip" "$base/$tool.zip"
  unzip -q -o "$tool.zip" -d "$HOME/ffmpeg-bin"
  chmod +x "$HOME/ffmpeg-bin/$tool"
done
shasum -a 256 -c <<'SUMS'
8287a1b2229e05eb41859f073e18e6c52c60a778f2f5e6881070fe51b79407fe  ffmpeg.zip
102a26b8940a053298d9929bfaae71e4b6ef65ba5f19a99a88c433108560741a  ffprobe.zip
SUMS
export PATH="$HOME/ffmpeg-bin:$PATH"
```

`ffmpeg -version` should print `9.0.1-https://www.martin-riedl.de` and
`ffmpeg -filters` should list `zscale`. Keep this directory ahead of
`/opt/homebrew/bin` (`brew shellenv` prepends Homebrew).

```bash
cd rust
cargo build --release
# Binary at rust/target/release/dcpwizard
```

#### Windows

```powershell
# Using vcpkg (recommended)
vcpkg install libxml2 openssl xerces-c --triplet x64-windows

$env:VCPKG_ROOT = "C:\path\to\vcpkg"   # the vcpkg checkout
$env:FFMPEG_DIR = "C:\path\to\ffmpeg-mpv"
$env:PATH = "C:\path\to\ffmpeg-mpv\bin;$env:PATH"

cd rust
cargo build --release
```

### Optional runtime dependencies

| Dependency | Purpose | Install |
|-----------|---------|---------|
| `ffmpeg` | Video transcoding and import. Needs ffmpeg 8+ with libzimg (`zscale`). | Linux: CI uses [BtbN n9.1 gpl](https://github.com/BtbN/FFmpeg-Builds/releases). macOS: **not Homebrew** — see the macOS install section (martin-riedl 9.0.1 arm64). Windows: BtbN n9.1 win64 gpl. |

### Docker

```bash
docker build -t dcpwizard .
docker run -v /path/to/media:/data dcpwizard create \
    --title "My Film" --video /data/j2k --audio /data/audio.wav --output /data/dcp
```

### Desktop GUI

The GUI uses [Tauri 2](https://tauri.app/) (Rust backend + web frontend) with a single-window layout inspired by professional NLEs.

**GUI features:**
- Drag & drop file import (video, audio, subtitle)
- Timeline: the project view lays the clips on picture rows, one per layer, and sound and subtitle tracks, each clip a video or image sequence cut to an In and an Out point typed as a timecode or taken from the preview's playhead, and builds them into one DCP with a reel at each reel start. A clip drags along its row to a new start, or onto another row to change its layer, and a picture dropped on the empty row at the top starts a new layer. Clips on higher layers composite over the clips under them through their alpha at the Opacity the clip sets, and an empty stretch of the bottom row builds black and silent. Split reel here puts a reel start at the playhead. ▶ Preview plays the asset or clip last clicked, else the DCP the last build wrote, and is off with neither. Ctrl+click on the selected asset or clip clears the choice. A timeline of one clip at the start of the bottom row builds the way a single video does, with the reel fields cutting it. Anything else goes to the build as a timeline, with the bottom row's sound joined in order and each clip fitted onto the container of the first clip on the bottom row
- Keyboard shortcuts: Ctrl+N/O/S/B/P/I, Ctrl+1–9 for the views in sidebar order, Ctrl+Shift+P/A/E/F for Play, Queue, Inspect and Reveal on a finished build, and Space/arrows/,/./Home/F during preview. Every button in a view has an Alt+letter, underlined while Alt is held and named in its tooltip. Alt letters don't work while a text field has focus, Escape leaves the field first. Ctrl+Enter runs the action of the focused section, Alt+Down in a path field opens its file dialog, and Alt+P opens the Project menu, where N, O, S and A run its items and the arrow keys pick a recent project. Ctrl+K opens the shortcut list, where clicking a shortcut rebinds it (Backspace clears, Escape cancels) and the rebindings are saved
- Project menu in the toolbar: New, Open, Save, Save As and the recent projects
- Projects: New (Ctrl+N) picks where the `.dcpwizard` file lives and starts from the default panel named after it. Save (Ctrl+S), Save As (Ctrl+Shift+S) and Open (Ctrl+O) write and read the whole build panel, with the sources, the timeline, markers, ratings, idents and output folder but not Settings. Every build also writes `<title>.dcpwizard` beside the package and saves the open project, the Project menu lists these files, and unsaved changes are kept as a draft in the app data folder that comes back on the next launch. A file saved by an older version is upgraded on open and rewritten on Save, one saved by a newer version is refused
- Select several folders with **+ Image sequence** to import them together. Double-click an asset to preview it. To hear the timeline's sound with its picture, select a picture clip, enable **Play whole timeline**, and press **Preview**.
- Use **Remove** in Assets to remove the asset from the project and every composition that uses it. To remove only a timeline placement, select a picture clip and choose **Remove from timeline**, or click **×** on a Sound or Subtitle span. Source files stay on disk.
- Right-click context menus on assets (Preview, Remove, Show in Files)
- Asset filter / search
- The first imported video fills Frame Rate and Source colour space from its ffprobe tags, names the container Resolution's Auto option resolves to, and shows its size, rate, colour and bit rate under Picture. The fields it set are marked, and it never changes a field you edited or a delivery profile set
- Saved presets: Save as preset… beside Delivery profile keeps every Properties field that is not tied to one film, with the channel map, under a name. Saved presets are listed after the built-in profiles and apply the way a profile does. Export… and Import… move them between machines, an import replacing presets of the same name. `create --preset <name>` reads the same file
- Pre-build hints: a Before you build dialog lists what will package but is likely to be wrong on a cinema screen, with Build anyway or Go back. Turn it off from the dialog or in Settings ("Show hints before building"), and the hints still reach the job log
- Output folder: a build writes the DCP to a new folder inside the chosen one, named after the title, the way DCP-o-matic does. With Use ISDCF name ticked the folder takes the ISDCF name the CPL carries, as DCP-o-matic names it. Copy as title puts that name in Title and unticks the box, so it can be edited. With no folder chosen it goes in the default output folder from Settings, or Documents
- Verify view: Validate runs the strict check and the Bv2.1 profile check, Save report… then saves the findings as HTML, and on Linux Save PDF… prints them to a PDF
- Rebuild DCP view: writes a new OV from an existing DCP with a new title and ratings, library items before or after it, and another container or bit rate if you pick one, as DCP-o-matic's Add DCP to project does. The picture is re-encoded only for a new container or bit rate, and the source DCP is never changed
- Post-build actions: a finished build offers Play (the new DCP in the embedded preview), Inspect (the Verify view, already pointed at the output and running) and Reveal (the new DCP's folder in the file manager), beside the progress bar. Starting another build clears the row
- Per-stage timings in the job log: `[TIMING]` lines next to each stage's own log lines giving preflight, encode, audio, packaging and validation time, plus the total
- Troubleshooting lines in the job log: after `Started:` come `Machine:` (OS, CPU, RAM), `GPU:` (name, driver and memory from nvidia-smi) when the accelerator is requested, `Source:` from the probe and `Settings:` with every panel field as one JSON object, the encode adds the pixel format it decodes to, and the last line is `Finished:` with `done`, `failed: <reason>` or `cancelled`. A panic, or on Linux and macOS a SIGSEGV, SIGBUS, SIGABRT or SIGILL, writes a `[CRASH]` line to the log before the app exits
- Progress in title bar (visible in taskbar during builds)
- Desktop notifications on build complete/fail
- Conditional button enabling (Build disabled until ready)
- Built-in preview player with timeline scrubber (click-to-seek, drag-to-scrub, timecode display). A DCP, a picture MXF, a CPL or a directory of codestreams plays through grok, in process, at 2K real time on the CPU. Everything else, image sequences included, plays through glass2glass's g2g-player. The strip under the picture carries the QC controls: safe area, aspect mask, centre cross, thirds grid, the crop the build will apply, decode resolution and the subtitle and closed-caption tracks
- Multi-CPL composition tabs, switch, add, remove compositions
- SRT → SMPTE subtitle conversion panel
- Subtitle extraction panel (DCP/asset → SRT or text)
- Subtitle burn-in panel
- Target resolution conversion panel (2K/4K scope/flat/full)
- GPU encoding toggle, only useful with the commercial Grok accelerator plugin

```bash
# GUI extras: Node (pnpm). On macOS: brew install node pnpm
cd gui
pnpm install
../scripts/setup-tauri-bin.sh          # copies rust/target/release/dcpwizard next to Tauri
pnpm tauri dev                         # or: pnpm tauri build --no-bundle
```

Release binary: `gui/src-tauri/target/release/dcpwizard-gui`.

`xvfb-run -a --server-args="-screen 0 2560x1920x24" uv run --no-project --with pytest --with python-xlib python tests/manual_screenshots.py` rewrites the manual's five screenshots in `docs/manual/` from the release binary, with the same tools the webdriver suite in `tests/` needs. Shot names such as `sound.png` after the script name retake only those.

**Running with the GPU plugin.** Needs the commercial Grok accelerator plugin, see [GPU builds](#gpu-builds). grok looks for `libgrokj2k_plugin` in the directory `GRK_PLUGIN_PATH` names, then in the working directory, then in the executable's own directory, and never on `LD_LIBRARY_PATH`, `DYLD_LIBRARY_PATH`, or `PATH`. A GUI from a source build, launched without `GRK_PLUGIN_PATH`, finds no plugin, reports `GPU encoding unavailable` with the reason and encodes on the CPU. The GPU rpm and deb set it themselves to `/usr/lib/dcpwizard`. On Metal the same directory must also contain `grok_kernels.metallib`.

```bash
# rebuilds the GUI against that grok and launches it with the plugin on the
# loader path. Linux looks in lib64/ then lib/ for libgrokj2k_plugin.so,
# macOS in lib/ then lib64/ for the dylib plus grok_kernels.metallib, Windows
# in bin/ then lib/ for grokj2k_plugin.dll.
python3 run-gpu-gui.py /path/to/grok/install

# Linux
export LD_LIBRARY_PATH=/path/to/grok/lib64
export GRK_PLUGIN_PATH=/path/to/grok/lib64

# macOS (dylib + metallib live in lib/ after cmake --install)
export DYLD_LIBRARY_PATH=/path/to/grok/install/lib
export GRK_PLUGIN_PATH=/path/to/grok/install/lib
export GRK_DEBUG=3                     # log the plugin load path and Metal/CUDA device

# from the dcpwizard repo root
./gui/src-tauri/target/release/dcpwizard-gui
```

When the saved registration URL is the local development server at
`http://127.0.0.1:8787/api/register`, the script starts that server if needed.
It reads the standard development keys under `~/.config/gpup_license_keys` and
finds the plugin source under the shared `Grok/grok` workspace.

A desktop launcher inherits neither variable, so put both on the `.desktop` Exec line or in `~/.config/environment.d`.

**GPU encode (CLI).** `--gpu` refuses to start if the plugin cannot load. ffmpeg uses `-hwaccel cuda` on Linux/Windows and `-hwaccel videotoolbox` on macOS. The job log confirms the device ran: the header prints `Accelerator: requested, active` and the encode is followed by `[ENCODE] Frames on the device: N of M`. Both `create` and the GUI write it beside the package folder, so `--output /x --title "My Film"` logs to `/x/My Film.log`. The `create` log holds the same lines as the GUI log, from `Started:` and the machine, GPU, source and settings lines to the closing `Finished:` line, with `Settings:` listing every `create` option as given or defaulted. Progress prints `colour_transform_on_device=true` when Rec.709→DCI X'Y'Z' (or planar YUV) ran on the device. `--threads N` sets the encoder threads, and the same count sizes the accelerator plugin's host threads. 0, or no flag and no saved setting, runs one thread per available CPU. The job log prints the count as `Encode threads: N`.

```bash
dcpwizard --gpu create \
  --title "My Film" \
  --video movie.mp4 \
  --output ./dcp \
  --twok --frame-rate 24 --content-type FTR
```

**GPU preview (GUI).** Settings → *Encode on the GPU (grok accelerator plugin)*. The checkbox is stored as `"gpu": true` in `preferences.json` (`~/Library/Application Support/dcpwizard/` on macOS, `~/.config/dcpwizard/` on Linux). The status bar reads `Settings saved`. If the plugin cannot start, a dialog, the status bar and a line under the checkbox give the reason, for example a rejected licence, and every encode runs on the CPU. The checkbox stays on and the plugin is tried again at the next launch or save. Each job log prints the reason as `Accelerator: requested, inactive: <reason>`. The *Encode threads* field below it is stored as `"encodeThreads"` and sets the encoder threads for the GUI and the CLI, and the same count sizes the accelerator plugin's host threads. An empty field saves 0, which runs one thread per available CPU.

Then **Open DCP** (Ctrl+Shift+O) a DCP directory, picture MXF, or CPL, and play. JPEG 2000 plays in-process through grok. A device batch prints on stderr:

```
grok player: device batch open, colour on the device
```

`colour on the cpu` means the plugin decoded but the X'Y'Z'→sRGB (or App 2E display LUT) ran on the host. The preview surface also logs its GL renderer, e.g. `[preview] GL renderer: Apple M5 (4.1 Metal - …)`.

A plugin built with the CMake default `GPUP_ENABLE_AUTH=OFF` does not ask for a licence. With auth on, fill *Grok License* and *Registration URL* in Settings (or `--license` / `--registration-url` on the CLI). See the grok-gpu-plugin README.

## CLI Usage

```bash
# Create a DCP. --output is the parent folder: the package goes in ./dcp/My Feature Film,
# named after the title, as DCP-o-matic does. With --isdcf-name the ISDCF name names it
dcpwizard create --title "My Feature Film" --video ./j2k --audio ./audio.wav --output ./dcp

# Create from video file (full pipeline: decode → J2K encode → MXF wrap → DCP)
dcpwizard create --title "My Film" --video movie.mov --output ./dcp

# Build with a preset saved in the GUI (presets.json beside preferences.json). Its
# values are defaults: a flag given here wins, and a preset field create has no flag
# for is named in a warning. Not together with --profile
dcpwizard create --title "My Film" --video movie.mov --output ./dcp --preset Festival

# Check the job before committing to the encode: every refusal, then every hint.
# Nothing is encoded and nothing is written under --output. Exits 1 on a refusal.
dcpwizard create --title "My Film" --video movie.mov --output ./dcp --check

# Build from a timeline file in place of --video (see Timeline file below)
dcpwizard create --title "Programme" --timeline programme.json --output ./dcp

# Transcode an existing DCP's picture essence to a lower bandwidth (audio and
# subtitle tracks are copied unchanged). Encrypted input needs --kdm with
# --recipient-key, or --keys, and is written out decrypted
dcpwizard transcode-dcp --input "./dcp/My Film" --output ./dcp_light --video-bit-rate 100

# Move a flat DCP into the scope container: the picture is cropped to the active
# area the source CPL declares, scaled to fit with its aspect kept and centred
# with black bars. Without --video-bit-rate each reel keeps its own bandwidth
dcpwizard transcode-dcp --input "./dcp/My Film" --output ./dcp_scope --container 2k-scope

# Create with encryption. Content keys are generated with a CSPRNG and every
# essence is AES-128 encrypted at wrap time: picture, sound, subtitle,
# closed caption and Atmos each get their own key. --key-out is required: it is
# the only place the keys are written (never next to the DCP). That file holds
# the plaintext keys, keep it secret and outside the DCP. Feed it to
# `kdm --keys`, which puts every key in the KDM. --encrypt also needs a signer:
# an encrypted package must carry a signed CPL and PKL.
dcpwizard create --title "My Film" --video ./j2k --audio ./audio.wav --output ./dcp \
    --encrypt --key-out ./secret/my_film.keys.json \
    --signer-cert signer.pem --signer-key signer.key

# Create a signed DCP. The CPL and PKL get an XML-DSig ds:Signature (SMPTE
# ST 429-7/-8), which encrypted packages require and validators such as
# ClairMeta expect. --signer-chain takes the CA certificates above the leaf,
# intermediate(s) then root, and is repeatable. Signing is opt-in: without
# --signer-cert the package is written unsigned as before. The private key is
# read straight from the file by dcpwizard, never passed to another process.
dcpwizard create --title "My Film" --video ./j2k --output ./dcp \
    --signer-cert signer.pem --signer-key signer.key \
    --signer-chain intermediate.pem --signer-chain root.pem

# Create Interop DCP
dcpwizard create --title "My Film" --video ./j2k --output ./dcp --standard interop

# Create with content type and resolution
dcpwizard create --title "My Trailer" --video trailer.mov --output ./dcp \
    --content-type TLR --fourk --video-bit-rate 500

# Encode to a quality target instead of a ratio. --quality-psnr is a PSNR target
# in dB, at least 20 and at most 80. The encoder allocates to that quality rather
# than to a compression ratio, and --video-bit-rate becomes a per-frame byte cap
# no frame may exceed: a frame the quality target pushes over it is encoded again
# by ratio to fit. The DCI cap (or the HDR Addendum's, with --hdr-dci) still
# applies, so the cap is the smaller of the two, and a 3D encode gives each eye
# half of it.
dcpwizard create --title "My Film" --video movie.mov --output ./dcp \
    --video-bit-rate 100 --quality-psnr 45

# Create with frame rate override
dcpwizard create --title "My Film" --video ./j2k --output ./dcp --frame-rate 25

# Split a long feature into ~20-minute reels (multi-reel CPL)
dcpwizard create --title "My Feature" --video ./j2k --audio ./audio.wav \
    --output ./dcp --reel-length 20

# Explicit reel splits at timecodes, or at the source's chapter marks
dcpwizard create --title "My Feature" --video movie.mov --output ./dcp \
    --split-at 00:20:00,00:41:30:12
dcpwizard create --title "My Feature" --video movie.mov --output ./dcp --split-chapters

# Custom container: a named DCI container, or any even dimensions that fit
# inside 2048x1080 (4096x2160 with --fourk)
dcpwizard create --title "My Film" --video ./j2k --output ./dcp --container 2k-flat
dcpwizard create --title "My Film" --video ./j2k --output ./dcp --container-dims 1920x1080

# Fit an HD master into the scope container: 1920x1080 is cropped about the
# centre to the scope aspect at 1920x804, scaled to 2048x856 because the scale
# floors to even pixels, and padded onto the 2048x858 raster the DCP is encoded at
dcpwizard create --title "My Film" --video movie.mov --output ./dcp \
    --container 2k-scope --fill-crop --deinterlace

# Route a stereo source across the DCP lanes: L and R untouched, a -6 dB centre
dcpwizard create --title "My Film" --video movie.mov --audio stereo.wav \
    --output ./dcp --audio-map "1:L,2:R,1:C@-6"

# Head/tail padding with a coloured pad frame (48f or 2s; default black)
dcpwizard create --title "My Film" --video ./j2k --audio ./audio.wav --output ./dcp \
    --pad-head 2s --pad-tail 48f --pad-color 000010

# Force the source decode range (corrects wrong/absent range flags)
dcpwizard create --title "My Film" --video movie.mov --output ./dcp --input-range full

# Name the DCP by the ISDCF convention. --title is the human title the content
# title is built from. The rating and the content version also land in the CPL.
# This one names the package and its folder in ./dcp
#   MyFilm_FTR-1_F_EN-XX_20_2K_ABC_20260816_SMPTE_OV
dcpwizard create --title "My Film" --video movie.mov --audio stereo.wav --output ./dcp \
    --isdcf-name --content-type FTR --audio-lang en --studio ABC \
    --container 2k-flat --isdcf-date 2026-08-16 \
    --rating "http://www.mpaa.org/2003-ratings=PG-13" --content-version "Final Cut"

# Sign-language video track (ISDCF Doc 13, carried on sound channel 15)
dcpwizard create --title "My Film" --video ./j2k --audio ./audio.wav --output ./dcp \
    --sign-language-video signer.mov --sign-language-lang sgn-ase

# HDR source with an HDR-to-DCI 3D LUT (LUT runs before J2K encode)
dcpwizard create --title "My Film" --video hdr.mov --output ./dcp \
    --hdr-to-dci-lut hdr_to_dci.cube

# DCI HDR Addendum package from an HDR10 master graded to 1000 cd/m²
dcpwizard create --title "My Film" --video hdr10.mov --output ./dcp \
    --hdr-dci --hdr-source hdr10 --hdr-peak-nits 1000

# Create with a subtitle track (SRT -> ST 428-7 timed text, wrapped and registered)
dcpwizard create --title "My Film" --video ./j2k --output ./dcp \
    --subtitle subs.srt --subtitle-language en

# Multi-version package: one master, several CPLs differing by subtitle/audio.
# The base flags define the shared picture/sound; each versions.json entry is a CPL.
dcpwizard create --title "My Film" --video ./j2k --audio ./audio.wav \
    --output ./dcp --versions versions.json
# versions.json:
#   [
#     { "title": "My Film (EN)", "subtitle": "en.srt", "subtitle_language": "en" },
#     { "title": "My Film (FR)", "subtitle": "fr.srt", "subtitle_language": "fr" }
#   ]

# Stereoscopic 3D: main input is the left eye, --right-eye is the right eye
# (both encoded at the same settings, wrapped into one ST 429-10 picture MXF)
dcpwizard create --title "My 3D Film" --video left.mov --right-eye right.mov \
    --output ./dcp --frame-rate 24

# Dolby Atmos aux track (ST 429-18). Pass a cinema Atmos (IAB) track file, or a
# directory with one payload file per picture frame. A track file must be
# cleartext, at the DCP's edit rate and as long as the picture. With
# --reel-length or --split-at each reel gets its own Atmos MXF holding that
# reel's frames. Channel 14 of the main sound carries the sync signal the cinema
# processor locks the Atmos track to, so the sound is packaged on 16 channels at
# 48 kHz. Real-essence conformance needs real Atmos material.
# DTS:X: since ST 429-18/-19 it is delivered as a standard IAB track (ST 2098-2,
# "DTS:X for IAB"), which is this same --atmos path. There is no separate DTS:X UL.
dcpwizard create --title "My Film" --video ./j2k --audio ./audio.wav \
    --output ./dcp --atmos ./atmos_frames
dcpwizard create --title "My Film" --video ./j2k --audio ./audio.wav \
    --output ./dcp --atmos ./atmos.mxf --reel-length 20

# Closed captions (ST 429-12): an accessibility track written as a ClosedCaption
# CPL asset, distinct from open --subtitle. Same input formats. Carried through
# every CPL path: single-reel, reel splitting, versions (a `ccap` manifest field),
# and VF (--add-ccap/--replace-ccap REEL=PATH). Written as ST 429-12
# <tt:ClosedCaption>, the element that namespace declares. A caption line can have
# 32 characters and a caption 3 lines, and a file past either is refused before the
# encode. --subtitle-wrap 32 wraps the lines of --ccap too. The caption XML of a reel
# can have 262144 bytes, and captions over it are refused before the encode: split the
# film with --reel-length. A supplied SMPTE XML is packaged unchanged with the fonts and
# images it names: put them beside it as <uuid>.ttf, <uuid>.otf or <uuid>.png. A font
# that is not there is taken from --subtitle-font, or from the system.
dcpwizard create --title "My Film" --video movie.mov \
    --output ./dcp --ccap captions.srt --ccap-language en

# Accessibility channels: which 0-based channels of the WAV are HI and VI-N. They
# are packaged on DCP channels 7 and 8. With --audio-map or a directory of channel
# WAVs, use the HI and VI lanes instead.
dcpwizard create --title "My Film" --video ./j2k --audio ./8ch.wav \
    --output ./dcp --hi-channel 6 --vi-channel 7

# Audio processing at create time: route a directory of mono channel WAVs
# (name_L.wav, name_R.wav, ...), upmix stereo to 5.1, normalize loudness
dcpwizard create --title "My Film" --video movie.mov --output ./dcp \
    --audio ./channels --upmix a --loudness-target leqm=85 --true-peak-ceiling=-1.0

# Standalone audio tools: equal-power crossfade join, mid-side decode
dcpwizard crossfade --a first.wav --b second.wav -o joined.wav --overlap 1.0
dcpwizard mid-side-decode -i ms.wav -o lr.wav --mid 0 --side 1

# Encode QoL: start at a wall-clock time, resume after an interruption,
# power off when the encode finishes
dcpwizard create --title "My Film" --video movie.mov --output ./dcp \
    --start-at 22:00 --resume --shutdown-when-done

# Pipeline: video → J2K → DCP in one command, into ./dcp/My Film, encoding to its j2k folder and removing it once packaged
dcpwizard pipeline -i movie.mov -t "My Film" -o ./dcp --audio mix.wav

# Supplemental Version File (VF): replace reel 1's sound against an existing OV.
# Every OV track not replaced, Atmos, subtitles and closed captions included, is
# referenced by asset id, and only the new MXF ships in the VF. The VF CPL keeps
# the OV's markers and ratings.
# Replacement can be raw essence (WAV/J2K, gets wrapped) or an already-wrapped MXF.
# A replacement must be as long as the reel it replaces, and an 8 or 16-bit WAV
# is widened to 24-bit the way create widens it.
# With no --title the VF goes in ./dcp_vf/<OV title>_VF.
dcpwizard create-vf --ov "./dcp/My Film" --output ./dcp_vf --replace-sound 1=./new_mix.wav
# Validate the VF against its OV (resolves cross-references):
dcpwizard verify "./dcp_vf/My Film_VF" --ov "./dcp/My Film"
# Subtitle VF: add or replace a reel's subtitle (SRT or SMPTE XML). A subtitle-only
# VF references the OV picture/sound by id and ships just the new subtitle MXF.
dcpwizard create-vf --ov "./dcp/My Film" --output ./dcp_vf \
    --add-subtitle 1=./fr.srt --subtitle-language fr
# Over an encrypted OV each referenced OV track keeps its KeyId, the new tracks
# are encrypted with fresh keys (so a replacement must be raw essence, not MXF),
# and the VF must be signed. --key-out writes the keys file `kdm --keys` reads for
# the VF CPL: the new keys plus the OV keys the VF references, taken from the OV's
# keys file (--ov-keys) or from a KDM for the OV and the private key it was made
# for (--ov-kdm with --ov-key). Without either it holds the new keys only, and
# create-vf lists the OV KeyIds a KDM for the VF still needs.
dcpwizard create-vf --ov "./dcp/My Film" --output ./dcp_vf \
    --add-subtitle 1=./fr.srt --subtitle-language fr \
    --ov-keys ./secret/my_film.keys.json --key-out ./secret/my_film_vf.keys.json \
    --signer-cert signer.pem --signer-key signer.key

# Assemble a new OV composition from existing DCPs (reels in program order),
# written to ./assembled/Short + Feature
dcpwizard assemble --input ./short_dcp --input ./feature_dcp \
    --output ./assembled --title "Short + Feature"

# Put a library ident before an existing DCP and change its rating, written as a
# new OV to ./assembled/Feature UK
dcpwizard assemble --input ./feature_dcp --head-item "Studio Ident" \
    --rating "http://www.bbfc.co.uk=12A" --output ./assembled --title "Feature UK"

# Edit a DCP's CPL metadata in place (or into --output); refuses encrypted DCPs
dcpwizard edit --input "./dcp/My Film" --title "My Film (2024 Restoration)" --content-kind FTR

# Multi-composition package: one CPL per manifest entry over a shared PKL/ASSETMAP
dcpwizard create-multi --compositions comps.json --output ./dcp
# comps.json:
#   [
#     { "title": "Ep 1", "j2k_dir": "./ep1/j2k", "audio": "./ep1/mix.wav" },
#     { "title": "Ep 2", "j2k_dir": "./ep2/j2k", "audio": "./ep2/mix.wav" }
#   ]

# Decrypt an encrypted DCP to cleartext (keys from a KDM + recipient key, or KEYS.json)
dcpwizard decrypt --input ./enc_dcp --output ./clear_dcp \
    --kdm kdm.xml --recipient-key recipient.key
dcpwizard decrypt --input ./enc_dcp --output ./clear_dcp --keys ./secret/my_film.keys.json
# --recipient-key defaults to the recipientKey preference, so a KDM alone is enough
dcpwizard preferences set recipientKey ~/keys/recipient.key
# or take the recipient certificate and key DCP-o-matic decrypts with
dcpwizard preferences import-dcpomatic
dcpwizard decrypt --input ./enc_dcp --output ./clear_dcp --kdm kdm.xml

# Encode images to JPEG 2000 codestreams in ./out/j2k
dcpwizard encode --input ./dpx --output ./out --bandwidth 250 --fps 24
# --container fits the frames into a DCI container the way create does
# (2k-scope, 2k-flat, 2k-full, 4k-scope, 4k-flat, 4k-full), unset keeps their size
dcpwizard encode --input ./hd_tiffs --output ./out --container 2k-full

# Transcode video to image sequence (format/bit-depth optional)
dcpwizard transcode --input movie.mov --output ./sequence --format dpx --bit-depth 16

# Export a single-reel DCP, a CPL or a picture MXF to ProRes/H.264/H.265/DNxHR/image-sequence.
# grok decodes the JPEG 2000 and ffmpeg encodes, sound comes from the CPL unless --audio is given
dcpwizard export --input ./enc_dcp --output out.mov --format prores \
    --kdm kdm.xml --recipient-key recipient.key
dcpwizard export --input picture.mxf --output out.mp4 --format h264 --audio sound.mxf

# Create DCDM (Digital Cinema Distribution Master)
dcpwizard dcdm -i ./frames -o ./dcdm --colour-space rec709

# Colour space conversion (rec709/p3/rec2020, or the DCDM transforms xyz and p3-d65)
dcpwizard colour -i ./rec709_frames -o ./p3_frames --source rec709 --target p3
dcpwizard colour -i ./rec709_frames -o ./p3d65_frames --source rec709 --target p3-d65

# Verify an existing DCP
dcpwizard verify ./my_dcp

# Verify with options (skip slow hash check, output report)
dcpwizard verify ./my_dcp --no-hash-check --output report.html

# Strict SMPTE Bv2.1 verification
dcpwizard verify ./my_dcp --strict --quiet

# Inspect DCP metadata
dcpwizard info ./my_dcp

# Generate KDM
dcpwizard kdm --cpl-id <uuid> --content-title "My Film" --cert recipient.pem \
    --signer-cert signer.pem --signer-key signer.key \
    --keys ./secret/my_film.keys.json --output kdm.xml

# KDM with validity period (--valid-to accepts a relative duration)
dcpwizard kdm --cpl-id <uuid> --content-title "My Film" --cert recipient.pem \
    --signer-cert signer.pem --signer-key signer.key --keys ./secret/my_film.keys.json \
    --output kdm.xml --valid-from now --valid-to "2 weeks"

# KDM with specific dates
dcpwizard kdm --cpl-id <uuid> --content-title "My Film" --cert recipient.pem \
    --signer-cert signer.pem --signer-key signer.key --keys ./secret/my_film.keys.json \
    --output kdm.xml --valid-from 2024-06-01T00:00:00+00:00 \
    --valid-to 2024-06-30T23:59:59+00:00

# KDM with a custom AnnotationText (default: "<title> KDM for <recipient>")
dcpwizard kdm --cpl-id <uuid> --content-title "My Film" --cert recipient.pem \
    --signer-cert signer.pem --signer-key signer.key --keys ./secret/my_film.keys.json \
    --output kdm.xml --annotation "My Film - Screen 1 - June run"

# Copy to cinema drive
dcpwizard copy --src ./my_dcp --dst /mnt/cru_drive

# Format a delivery drive ext2/ext3 (refuses any mounted target; needs --yes)
dcpwizard format-drive /dev/sdb --fs ext3 --label MY_FILM --yes
# Check an existing drive's filesystem and label without touching it
dcpwizard check-drive /dev/sdb

# Measure audio loudness
dcpwizard loudness audio.wav

# Generate QC report
dcpwizard report --dcp ./my_dcp --output report.html

# ...and decode the picture too, listing black and frozen runs per reel (slow)
dcpwizard report --dcp ./my_dcp --output report.html --scan-picture

# Start REST API server
dcpwizard serve --bind 127.0.0.1:8080

# Build a DCP from every master dropped into ./incoming. feature.mp4 with
# feature.wav and feature.srt beside it becomes ./packages/feature, its log is
# ./packages/feature.log and the three sources move into ./incoming/done.
dcpwizard watch ./incoming --output ./packages

# Poll every 30 s, notify a service, and build every package as Interop scope
dcpwizard watch ./incoming --output ./packages --interval 30 \
  --webhook-url https://example.com/hooks/dcp \
  -- --standard interop --container 2k-scope

# Job queue daemon. $DCPWIZARD_DAEMON_ADDR sets the address it listens on
# (default 127.0.0.1:9457). The queue is written to
# ~/.local/share/dcpwizard/jobs.jsonl, one JSON line per job on submit and on
# every state change, and read back on start, so a crash or a reboot does not
# lose queued jobs. A jobs.jsonl written by an older daemon cannot be read and
# its lines are skipped on the first start. $DCPWIZARD_JOBS_FILE points a second
# daemon at another file.
#
# The desktop GUI runs a queue of its own, written to
# ~/.local/share/dcpwizard/gui-jobs.jsonl in the same record shape as the
# daemon's file, and listed in the Jobs panel beside the daemon's.
# $DCPWIZARD_GUI_JOBS_FILE points a second GUI at another file. The two variables
# name different files: DCPWIZARD_JOBS_FILE is the daemon's jobs.jsonl,
# DCPWIZARD_GUI_JOBS_FILE the GUI's gui-jobs.jsonl.
dcpwizard daemon

# Manage job queue. A create-dcp job writes to <output_dir>/<title>, here ./dcp/My Film
dcpwizard batch list
dcpwizard batch add -T create-dcp -p '{"title":"My Film","standard":"Smpte","resolution":"TwoK","content_type":"Feature","frame_rate_num":24,"frame_rate_den":1,"max_bitrate_mbps":250,"encrypt":false,"stereo_3d":false,"container_width":0,"container_height":0,"output_dir":"./dcp","j2k_dir":"./j2k","audio_path":"./audio.wav","audio_input_order":"Canonical51","subtitle_language":"en","reel_length_minutes":0}'
dcpwizard batch cancel <job-id>
dcpwizard batch move <job-id>  # run it next
dcpwizard batch move <job-id> --before <job-id>

# Shell completion
dcpwizard completion bash >> ~/.bashrc
dcpwizard completion zsh >> ~/.zshrc
dcpwizard completion fish > ~/.config/fish/completions/dcpwizard.fish

# Convert a subtitle file to SMPTE DCP XML, cues keep their own positions unless --vposition is given
dcpwizard subtitle-convert --input subs.srt --output subs.xml --language en

# Subtitle track with placement, wrap, RTL and an embedded subset font.
# --subtitle accepts .srt/.vtt/.ass/.pac/.stl/.scc/.mks/.mkv/.fcpxml/Interop-PNG or SMPTE DCST XML.
dcpwizard create --title "My Film" --video ./j2k --output ./dcp \
    --subtitle subs.ass --subtitle-language ar \
    --subtitle-halign center --subtitle-valign bottom --subtitle-vposition 8 \
    --subtitle-rtl auto --subtitle-wrap 42 --subtitle-font NotoSansArabic.ttf

# How the packaged track looks: 50-point yellow text with no effect and a
# 200 ms fade each way, rounded to whole frames (5 frames, 208 ms, at 24 fps).
# --ccap keeps the default appearance.
dcpwizard create --title "My Film" --video ./j2k --output ./dcp \
    --subtitle subs.srt --subtitle-font-size 50 --subtitle-colour FFFF00 \
    --subtitle-effect none --subtitle-fade-up 200 --subtitle-fade-down 200

# How burnt-in text looks: yellow, outlined, 8% of the frame height tall
dcpwizard create --title "My Film" --video master.mov --output ./dcp \
    --burn-subtitle subs.srt --burn-colour FFFF00 --burn-effect outline \
    --burn-font-size 8 --burn-outline-width 6

# Edit a standalone SRT, WebVTT, ASS, PAC, STL, SCC, MKS, FCPXML or Interop PNG XML file, written
# back as SRT. SMPTE DCST XML is wrapped unchanged and is not one of them, nor is
# Interop XML without images
dcpwizard subtitle-edit --input subs.srt --list
dcpwizard subtitle-edit --input subs.srt --shift-ms -500 --output shifted.srt
dcpwizard subtitle-edit --input subs.srt --index 3 --text "Fixed line" \
    --set-start-ms 12000 --set-end-ms 14000 --output subs.srt

# Extract timed text from a DCP back to SRT (or .txt for text only)
dcpwizard subtitle-extract --input ./my_dcp --output subs.srt

# Burn subtitles into a video file, for review rather than for a package
dcpwizard burn-in --input movie.mov --subtitles subs.srt --output movie_burned.mov \
    --colour FFFF00 --position bottom --video-codec libx264 --crf 0

# Scale/crop video to DCI target resolution
dcpwizard convert --input movie.mov --output movie_2k_scope.mov --target 2k-scope
# Targets: 2k-scope (2048×858), 2k-flat (1998×1080), 2k-full (2048×1080),
#          4k-scope (4096×1716), 4k-flat (3996×2160), 4k-full (4096×2160)

# Conform an EDL/FCP7-XML timeline. Parse-only, or with --media-dir/--output
# resolve reels to media and build a finished multi-reel DCP (conform_plan.json
# and the conform manifest are kept as artifacts).
dcpwizard conform -i timeline.edl --json
dcpwizard conform -i timeline.edl --media-dir ./reels --output ./conform_out

# Extract a single frame from MXF/video
dcpwizard frame-extract -i video.mxf -f 100 -o frame100.png

# Inject Dolby Vision RPU into HEVC
dcpwizard dv-inject -i input.hevc -r metadata.bin -o output.hevc

# Inject HDR10 static metadata
dcpwizard hdr10-inject -i input.mov -o output.mov --max-cll 1000 --max-fall 400

# Burn a visible watermark into an existing DCP's picture essence
dcpwizard watermark -i ./MyFilm_DCP -o ./MyFilm_DCP_marked -p "DIST-001-SERIAL" \
    --font-size 6 --colour FFFF00 --position top

# Or mark at build time
dcpwizard create --title "My Film" --video movie.mov --output ./out \
    --watermark "DIST-001-SERIAL"

# Batch KDM: one KDM per recipient certificate in a single pass.
# List certs with repeated --cert, or point --cert-dir at a directory
# of cinema certs (every *.pem/*.crt/*.cer gets a KDM).
dcpwizard kdm-batch --cpl-id <uuid> --content-title "My Film" \
    --cert-dir ./cinema-certs \
    --signer-cert signer.pem --signer-key signer.key \
    --signer-chain intermediate.pem --signer-chain root.pem \
    --keys ./secret/my_film.keys.json --output-dir ./kdms

# ── KDM distribution ────────────────────────────────────────────────────────
# Cinema/screen database (default: ~/.local/share/dcpwizard/cinemas.json,
# override with --db). Screens hold a recipient cert; serial + thumbprint are
# cached for search. No private keys are ever stored.
dcpwizard cinema add --name "Odeon" --email ops@odeon.test --notes "priority"
dcpwizard cinema add-screen --cinema Odeon --name "Screen 1" --cert screen1.pem
dcpwizard cinema add-screen --cinema Odeon --name "Screen 2" --cert screen2.pem --inline
dcpwizard cinema list
# the thumbprint is the base64 ST 430-2 value a KDM carries, not a hex digest
dcpwizard cinema search YGxSeoFg          # by name, or cert serial/thumbprint
dcpwizard cinema import-flm facility.xml  # import an FLM-x (SMPTE 430-7) file

# Named validity templates (default: ~/.local/share/dcpwizard/kdm-templates.json)
dcpwizard kdm-template add --name preshow --duration "1 week" --tz-offset "+02:00"
dcpwizard kdm-template add --name movie --start-offset "0 days" --duration "180 days"
dcpwizard kdm-template list
# use a template for the validity window (explicit --valid-from/--valid-to override)
dcpwizard kdm --cpl-id <uuid> --content-title "My Film" --cert screen1.pem \
    --signer-cert signer.pem --signer-key signer.key --template preshow --output kdm.xml

# Batch to whole cinemas / single screens from the db (--cert/--cert-dir still work)
dcpwizard kdm-batch --cpl-id <uuid> --content-title "My Film" \
    --cinema Odeon --screen "Rex/Screen 1" \
    --signer-cert signer.pem --signer-key signer.key --output-dir ./kdms

# Email the KDMs (one zipped email per cinema, dom#2516) using an SMTP config
# (see "KDM email config" below). --email-only-additional ignores cinema contacts.
dcpwizard kdm-batch --cpl-id <uuid> --content-title "My Film" --cinema Odeon \
    --signer-cert signer.pem --signer-key signer.key --output-dir ./kdms \
    --smtp-config ~/.config/dcpwizard/smtp.toml --email-to distributor@studio.test

# KDM generation history (default: ~/.local/share/dcpwizard/kdm-history.jsonl).
# Every successful kdm/kdm-batch appends a metadata record (never key material).
dcpwizard kdm-history --title "My Film" --since 2026-07

# Download a projector/server recipient cert by vendor + serial. Anonymous
# endpoints: dolby/doremi and qube. christie/gdc/barco need a vendor account
# (--user, with the password in the first line of --password-file or in
# DCPWIZARD_VENDOR_PASSWORD, never on the command line). Requires the `curl` binary.
dcpwizard cert-fetch --vendor dolby --serial 218281828 -o screen.pem
dcpwizard cert-fetch --vendor qube --type QXPD --serial 54 -o screen.pem
dcpwizard cert-fetch --vendor christie --serial 218281 --user me --password-file ~/.config/dcpwizard/vendor-password -o screen.pem
dcpwizard cert-fetch --vendor barco --serial 1234567890 --user me --password-file ~/.config/dcpwizard/vendor-password -o screen.pem

# Package a trailer (ratings card + countdown leader + content), the DCP in ./trailer_pkg/My Film
dcpwizard trailer -c trailer.mov -o ./trailer_pkg --title "My Film" \
    --rating "PG-13" --rating-system mpaa --band green --countdown 8

# Generate DCP markers for a composition
dcpwizard markers --frames 172800        # FFOC/LFOC list
dcpwizard markers --frames 172800 --xml  # XML MarkerList
# place any of the ten markers (frame number or HH:MM:SS:FF; validated < length)
dcpwizard markers --frames 172800 --marker FFEC=01:59:00:00 --marker LFEC=02:00:00:00 --xml
# the same markers written into a real CPL MainMarkers asset at create time
dcpwizard create --title "My Film" --video movie.mov --output ./dcp \
    --marker FFEC=01:59:00:00 --marker LFEC=02:00:00:00

# Check accessibility compliance
dcpwizard accessibility ./my_dcp --standard cvaa   # cvaa|eaa|aoda|ofcom

# Send a webhook notification
dcpwizard webhook --url https://example.com/hook --event job.completed \
    --job-id 42 --payload '{"status":"ok"}'

# Upload a finished package to a theatre management system
dcpwizard tms /path/to/MyFilm_FTR_F_EN-XX_OV --tms-config ~/.config/dcpwizard/tms.toml

# Or upload straight after a build
dcpwizard create --title "My Film" --video film.mp4 --audio film.wav \
    -o /out/MyFilm_OV --upload-to-tms

# Content version / delivery tracking (SQLite)
dcpwizard version record --db deliveries.db --package-uuid <uuid> \
    --title "My Film" --version OV --destination "AMC" --method hard_drive --verified
dcpwizard version list --db deliveries.db
dcpwizard version export --db deliveries.db --output deliveries.csv

# OV/VF version dashboard
dcpwizard dashboard register --uuid <uuid> --title "My Film" \
    --version-type OV --territory US --status released
dcpwizard dashboard list
dcpwizard dashboard matrix --output distribution.csv
dcpwizard dashboard serve --port 9090
```

### Timeline file

`create --timeline` reads a JSON file of clips, postkit's version 2 timeline.
`conform --media-dir` writes one as `timeline.json` beside `conform_plan.json`, a
clip per picture event laid end to end on layer 0 with a reel start at each reel.

```json
{
  "version": 2,
  "fps": { "numerator": 24, "denominator": 1 },
  "clips": [
    {
      "picture": "/media/feature.mov",
      "start": 0,
      "in_frame": 192,
      "out_frame": 151200,
      "sound": "Embedded",
      "subtitle": "/media/feature.srt"
    },
    {
      "picture": "/media/logo_png",
      "start": 240,
      "layer": 1,
      "opacity": 0.8,
      "in_frame": 0,
      "out_frame": 120,
      "sound": "None",
      "subtitle": null
    },
    {
      "picture": "/media/trailer.mov",
      "start": 151032,
      "in_frame": 0,
      "out_frame": 2880,
      "sound": { "File": "/media/trailer.wav" },
      "subtitle": null
    }
  ],
  "sound": "PerClip",
  "subtitle": null,
  "reel_starts": [151008]
}
```

Frames count from the source's first frame and `out_frame` is exclusive. `start`
is the timeline frame the clip's `in_frame` lands on. `layer` is 0 when left out,
and `opacity`, 0 to 1, is 1. Clips on one layer cannot overlap. Layer 0 is the
picture and its sound, and a stretch of it with no clip is black and silent, as
the 24 frames before the trailer above are. Higher layers composite over it
bottom to top, through each picture's alpha at the clip's `opacity`, so a PNG
sequence or a video with alpha keys over the clips under it. A layer 0 clip with
alpha composites over black. A clip above layer 0 carries no sound, and one that
is already JPEG 2000 or lies over a JPEG 2000 clip is refused by name, as is a
clip whose source colour differs from the clip under it. The timeline runs to the
furthest clip end on any layer. Every
clip has to run at `fps`, and a clip at another rate is refused by name. A clip's
`sound` is `"Embedded"` (the audio in its picture file), `{ "File": "<wav>" }` (a
48 kHz WAV cut at the clip's frames) or `"None"` (silence for its length), and the
clips with sound have to share a channel count. The timeline's `sound` is
`"PerClip"`, the layer 0 clips' sound joined in order, or `{ "Override": "<wav>" }`, one WAV
for the whole timeline. A clip's `subtitle` is an SRT timed against its own source,
shifted to the clip's place and cut to its range. The timeline's `subtitle` is timed
against the timeline. One file cannot carry both. `reel_starts` are timeline frames,
never 0. On a timeline of more than one clip, a clip may also carry `source_colour`
and `picture_processing` in postkit's shapes, which replace the create flags for
that clip. A one-clip timeline refuses them.

Each clip is fitted onto one raster: the container `--container`, `--twok` or
`--fourk` names, else the one the first layer 0 clip fits onto, which also names
the package and gives the probed source. A timeline with no layer 0 clip is
refused. The picture flags and
`--auto-crop` resolve per clip from its own size. `--timeline` is refused beside
`--video`, `--audio`, `--trim-start`, `--trim-end`, `--still-length`, `--split-at`,
`--split-chapters` and `--reel-length`, and beside `--subtitle` when the file
carries a subtitle. A timeline of more than one clip also refuses
`--burn-subtitle`, `--resume`, `--right-eye`, `--hdr-dci`,
`--allow-generic-hdr-tonemap`, `--input-range`, `--watermark`, `--video-fade-in`
and `--video-fade-out`. `--check` runs the picture checks a `--video` gets on every
clip.

A timeline of one clip at frame 0 of layer 0 at full opacity builds as `--video` does, with `--trim-start` and
`--trim-end` taken from its in and out points, `--audio` from its WAV and
`--split-at` from its reel starts, so fades, burn-in and the other create flags work.
Its subtitle stays timed against the source when the clip carries it.

### KDM email config

`kdm`/`kdm-batch` `--smtp-config` points at a TOML file. It holds the SMTP
password, so keep it outside the repo (e.g. `~/.config/dcpwizard/smtp.toml`,
mode 600). The password is never logged or echoed in errors.

| key | required | notes |
|-----|----------|-------|
| `host` | yes | SMTP server hostname |
| `port` | yes | e.g. 465 (tls) or 587 (starttls) |
| `security` | no | `tls` (default), `starttls`, or `none` |
| `username` | no | SMTP auth user |
| `password` | no | SMTP auth password |
| `from` | yes | sender address |
| `subject_template` | no | supports `{title}` and `{cinema}` |
| `body_template` | no | supports `{title}` and `{cinema}` |

```toml
host = "smtp.example.com"
port = 587
security = "starttls"
username = "keys@studio.example"
password = "..."
from = "Studio Keys <keys@studio.example>"
subject_template = "KDMs for {title} — {cinema}"
```

With `--cinema`, one email per cinema is sent to its stored contact emails (plus
any `--email-to`), each with that cinema's KDMs zipped. `--email-only-additional`
sends only to `--email-to`.

### TMS upload config

`tms` and `create --upload-to-tms` read a TOML file, by default
`~/.config/dcpwizard/tms.toml` (`--tms-config` points elsewhere). It holds the TMS
password or the key passphrase, so keep it outside the repo, mode 600. Neither is
ever logged, echoed in errors or passed as a command-line argument.

| key | required | notes |
|-----|----------|-------|
| `protocol` | yes | `sftp` or `ftp` |
| `host` | yes | TMS hostname or IP |
| `port` | no | defaults to 22 for sftp, 21 for ftp |
| `path` | yes | remote directory the package directory is created under |
| `user` | yes | login user |
| `password` | unless `private_key` is set | login password |
| `private_key` | no | sftp only, path to an ssh private key, the password is not sent when it is set |
| `private_key_passphrase` | no | only for an encrypted `private_key` |

```toml
protocol = "sftp"
host = "tms.cinema.example"
path = "/mnt/dcp"
user = "projectionist"
password = "..."
```

Every file of the package is uploaded into `<path>/<package directory name>/`.
An sftp host must be in `~/.ssh/known_hosts`: an unknown or changed host key is
refused rather than handed the password, and the error prints the fingerprint and
the `ssh-keyscan` line that records it once the cinema has confirmed it. Plain
`ftp` sends the login and the package unencrypted, so prefer `sftp` wherever the
TMS offers it, and an ftp config that names a `private_key` is refused.

## REST API

Start the server:
```bash
dcpwizard serve --bind 0.0.0.0:8080 --api-key <key>
```

Or via Docker:
```bash
docker run -p 8080:8080 -v /path/to/media:/data dcpwizard serve --bind 0.0.0.0:8080 --api-key <key>
```

`--api-key <key>` requires that key in `X-Api-Key` or `Authorization: Bearer` on
every request but `GET /health`, and answers 401 without it. Without the flag the
API is open to anyone who can reach the bind address, so bind to `127.0.0.1` or
put it behind something that authenticates. The key is compared without stopping
at the first differing byte, and a key on the command line is visible to anything
that can read the process list:
```bash
dcpwizard serve --bind 0.0.0.0:8080 --api-key "$(cat /run/secrets/dcpwizard-api-key)"
```

Every job route (`GET /jobs`, `POST /create`, `POST /verify`, `GET /metrics`)
proxies to the job daemon, and answers 503 naming `dcpwizard daemon` when it is
not running.

## Comparison with easyDCP Creator+

| Feature | DCP Wizard | easyDCP Creator+ |
|---------|-----------|------------------|
| SMPTE & Interop | ✅ | ✅ |
| Version Files (VF) | ✅ | ✅ |
| Multi-CPL timeline | ✅ (`create --versions`) | ✅ |
| CLI scriptable | ✅ | ✅ |
| Up to 4K | ✅ | ✅ |
| Stereoscopic 3D | ✅ | ✅ |
| Frame rates 24–60 fps | ✅ | ✅ |
| High bitrate | ✅ (up to the DCI 250 Mbit/s cap, 450 Mbit/s for a DCI HDR package) | ✅ |
| DPX/TIFF/EXR/PNG/JPEG/BMP/QuickTime input | ✅ | ✅ |
| Scale/Crop/Letterbox | ✅ | ✅ |
| J2K Transcoder | ✅ | ✅ |
| Audio (PCM 5.1) | ✅ | ✅ |
| Immersive audio (Dolby Atmos) | ✅ | ✅ |
| MCA channel labeling (2.0/5.1/7.1 + HI/VI) | ✅ | ✅ |
| SRT→SMPTE subtitles | ✅ | ✅ |
| Subtitle packaging into DCP | ✅ | ✅ |
| Subtitle burn-in | ✅ | ✅ |
| Integrated QC | ✅ (dcpdoctor) | ✅ (Fraunhofer) |
| KDM (SMPTE, also for Interop DCPs) | ✅ | ✅ |
| AES-128 essence encryption | ✅ | ✅ |
| DKDM re-wrap | ✅ | ✅ |
| Desktop GUI | ✅ (Tauri) | ✅ (native) |
| REST API / Docker | ✅ | ❌ |
| Watch folder automation | ✅ | ❌ |
| Visible watermarking | ✅ | ❌ |
| DCDM intermediate format | ✅ | ❌ |
| Trailer packaging (ratings/leaders) | ✅ | ❌ |
| Content version tracking | ✅ | ❌ |
| Accessibility compliance (CVAA/EAA) | ✅ | ❌ |
| Dolby Vision / HDR10 / HLG | ✅ | ❌ |
| Timeline conform (EDL/FCP7 XML) | ✅ | ❌ |
| Version dashboard & distribution matrix | ✅ | ❌ |
| Open source | ✅ (AGPL-3.0) | ❌ |
| **Price** | **Free** | **Commercial** |

## Architecture

```
dcpwizard/
├── rust/                # Rust workspace
│   ├── crates/
│   │   ├── dcpwizard-core/  # Core library, 87 modules, DCP creation, encoding, encryption, KDM, QC
│   │   └── dcpwizard-cli/   # CLI binary (dcpwizard)
│   └── Cargo.toml
├── gui/                 # Tauri 2 desktop application
│   ├── src/             # Frontend (Vite + vanilla JS)
│   └── src-tauri/       # Rust backend: the build queue, which encodes and packages through dcpwizard-core, and the guikit preview
└── docs/                # GitHub Pages site
```

DCP Wizard shares common functionality with [IMF Wizard](https://github.com/PostPerfection/imfwizard)
via the [postkit](https://github.com/PostPerfection/postkit) library (encoding, hashing, job queue,
preferences, REST API, the watch folder loop, the cancellable ffmpeg transcode runner, and more).
The DCP build each watched master starts stays in DCP Wizard, as does the frame extraction
`transcode` runs through the shared ffmpeg runner.

## License

AGPL-3.0-or-later. Copyright (C) 2026 Grok Image Compression Inc. See [LICENSE](LICENSE).
