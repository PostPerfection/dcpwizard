//! Advisory findings gathered before the encode.
//!
//! A hint is not a refusal: everything here builds and packages. It says the
//! result is likely to be wrong on a cinema screen, so the front ends print it
//! and let the build go on.
//!
//! The rules that hold whatever the package is are postkit's. What is left here
//! is what a DCP has of its own.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use dcpdoctor_core::server_compatibility;
use postkit::hints::{
    AudioLevel, CueRule, Hint, HintCue, MOST_CUE_LINES, SubtitleCues, audio_language_hint,
    audio_level_hint, first_offence, subtitle_hints,
};
use postkit::subtitle_formats::{StyledCue, VAlign};

use crate::declared_colourspace::{
    DeclaredColourspace, declared_colourspace, tagged_spelling_contradicting,
};
use crate::preflight::{CreatePlan, PictureKind};
use crate::{ContentType, Standard};

// the value --subtitle-valign takes for top
const TOP_VALIGN_OVERRIDE: &str = "top";
// a TrueType signature is the first four bytes
const FONT_SIGNATURE_BYTES: u64 = 4;

/// A sound track packaged with fewer channels than this can trouble a projector.
const FEWEST_PACKAGED_CHANNELS: u32 = 6;
/// The widest count --audio-channels takes.
const MOST_PACKAGED_CHANNELS: u32 = 16;
const STEREO_CHANNELS: u32 = 2;

/// The two container ratios every projector masks to.
const FLAT_RATIO: f64 = 1.85;
const SCOPE_RATIO: f64 = 2.39;
/// Content narrower than this inside a Scope container is pillar-boxed.
const NARROWEST_SCOPE_CONTENT_RATIO: f64 = 1.90;
/// The ratios content is matched against when deciding what shape it is.
const NAMED_RATIOS: [f64; 6] = [1.33, 1.66, 1.78, FLAT_RATIO, 1.90, SCOPE_RATIO];
/// How close an aspect has to sit to a named ratio to count as that ratio.
const RATIO_TOLERANCE: f64 = 0.005;

/// A few projectors stumble on a track at or above this.
const HIGH_VIDEO_BIT_RATE_MBPS: u32 = 245;
/// How far the sound's pitch may move before it is audible, as the ratio
/// between the DCP's frame rate and the source's.
const LARGEST_SOUND_SPEED_CHANGE: f64 = 25.5 / 24.0;

/// A caption line is held to the narrower limit a caption reader draws.
const MOST_CAPTION_LINE_CHARACTERS: usize = 32;

/// What the hints are decided from. Kept apart from the probing so the rules can
/// be driven directly.
#[derive(Debug, Clone, Default)]
pub struct HintFacts {
    pub standard: Standard,
    pub content_type: ContentType,
    pub fps: u32,
    /// The frame rate the source runs at, when the picture is a video.
    pub source_fps: Option<f64>,
    /// Whether the job conforms the source by playing it faster with the sound
    /// pulled up to match, which is what an N*1000/1001 source at N fps gets.
    pub conforms_with_pull_up: bool,
    pub stereo_3d: bool,
    pub video_bit_rate_mbps: u32,
    /// The active area a container declares, when one was named.
    pub container: Option<(u32, u32)>,
    /// The size the picture itself lands at inside the encode raster.
    pub content: Option<(u32, u32)>,
    pub stored_raster: Option<(u32, u32)>,
    /// Channels the sound track is packaged with, after any map, upmix and the
    /// wrap's own padding.
    pub packaged_channels: Option<u32>,
    pub content_channels: Option<u32>,
    pub upmix: bool,
    /// Whether the composition carries sound at all, measured or not.
    pub has_audio: bool,
    pub audio_language: Option<String>,
    /// The measured level of each sound file the loudness pass could read.
    pub audio: Vec<AudioLevel>,
    pub marker_labels: Vec<String>,
    /// Subtitles the audience reads on screen, packaged or burnt in.
    pub subtitles: Vec<SubtitleCues>,
    pub captions: Vec<SubtitleCues>,
    pub top_aligned_subtitles: Vec<SubtitleCues>,
    pub reel_frames: Vec<u64>,
    pub output_folder_name: Option<String>,
    pub packaged_subtitle_font: Option<PathBuf>,
    pub colour_tags: Option<ColourTags>,
}

#[derive(Debug, Clone)]
pub struct ColourTags {
    pub declared: DeclaredColourspace,
    pub converted_as: postkit::colour::ColourSpace,
}

/// Every hint the job raises, probing the source for the numbers it needs.
pub fn gather_hints(plan: &CreatePlan) -> Vec<Hint> {
    hints_from(&probe_hint_facts(plan))
}

fn hints_from(facts: &HintFacts) -> Vec<Hint> {
    let mut hints = Vec::new();
    hints.extend(interop_hint(facts));
    hints.extend(sound_channel_hints(facts));
    hints.extend(stereo_content_hint(facts));
    hints.extend(upmix_hint(facts));
    hints.extend(container_hints(facts));
    hints.extend(video_bit_rate_hint(facts));
    hints.extend(frame_rate_hint(facts));
    hints.extend(four_k_stereo_hint(facts));
    hints.extend(flat_at_25_fps_hint(facts));
    hints.extend(short_reel_hint(facts));
    hints.extend(output_folder_name_hint(facts));
    hints.extend(subtitle_font_hint(facts));
    hints.extend(source_rate_hint(facts));
    hints.extend(pull_up_hint(facts));
    hints.extend(colour_tag_hint(facts));
    hints.extend(audio_level_hint(&facts.audio));
    hints.extend(audio_language_hint(
        facts.has_audio,
        facts.audio_language.as_deref(),
    ));
    hints.extend(marker_hints(facts));
    hints.extend(subtitle_hints(&facts.subtitles, f64::from(facts.fps)));
    hints.extend(caption_hints(facts));
    hints.extend(top_aligned_subtitle_hint(facts));
    hints
}

fn interop_hint(facts: &HintFacts) -> Option<Hint> {
    (facts.standard == Standard::Interop).then(|| Hint {
        text: "This is an Interop DCP. Build a SMPTE one unless something in the chain \
               needs Interop."
            .to_string(),
    })
}

fn sound_channel_hints(facts: &HintFacts) -> Vec<Hint> {
    let Some(channels) = facts.packaged_channels else {
        return Vec::new();
    };
    let mut hints = Vec::new();
    if channels < FEWEST_PACKAGED_CHANNELS {
        hints.push(Hint {
            text: format!(
                "The sound track is packaged with {channels} channels. Fewer than \
                 {FEWEST_PACKAGED_CHANNELS} can trouble a projector, and the channels the \
                 content does not fill cost only silence. Pass --audio-channels \
                 {FEWEST_PACKAGED_CHANNELS} (or {MOST_PACKAGED_CHANNELS}) to fill the rest \
                 with silence."
            ),
        });
    }
    hints.extend(
        server_compatibility::unexpected_sound_channel_count(channels)
            .map(server_compatibility_hint),
    );
    hints
}

fn stereo_content_hint(facts: &HintFacts) -> Option<Hint> {
    (facts.content_channels == Some(STEREO_CHANNELS)).then(|| Hint {
        text: "The sound is stereo, so only Left and Right carry it and the centre speaker \
               stays silent. A cinema plays dialogue from the centre. --upmix spreads the \
               stereo over 5.1, and --audio-map 1:L,2:R,1:C@-6,2:C@-6 feeds both \
               channels into the centre as well."
            .to_string(),
    })
}

fn upmix_hint(facts: &HintFacts) -> Option<Hint> {
    facts.upmix.then(|| Hint {
        text: "The stereo-to-5.1 upmix is in use. It is experimental, so listen to the \
               finished DCP in a cinema before it goes out."
            .to_string(),
    })
}

fn container_hints(facts: &HintFacts) -> Vec<Hint> {
    let Some(container) = facts.container else {
        return Vec::new();
    };
    let container_ratio = aspect_of(container);
    let mut hints = Vec::new();
    if let Some(content_ratio) = facts.content.map(aspect_of) {
        if is_ratio(container_ratio, FLAT_RATIO) && nearest_ratio(content_ratio) == SCOPE_RATIO {
            hints.push(Hint {
                text: format!(
                    "The picture is Scope ({SCOPE_RATIO}:1) inside a Flat ({FLAT_RATIO}:1) \
                     container, so it will be letter-boxed. A Scope container fits it."
                ),
            });
        }
        if is_ratio(container_ratio, SCOPE_RATIO) && content_ratio < NARROWEST_SCOPE_CONTENT_RATIO {
            hints.push(Hint {
                text: format!(
                    "The picture is narrower than {NARROWEST_SCOPE_CONTENT_RATIO:.2}:1 inside a \
                     Scope ({SCOPE_RATIO}:1) container, so it will be pillar-boxed. Give the \
                     container the ratio the picture has."
                ),
            });
        }
    }
    if !is_ratio(container_ratio, FLAT_RATIO) && !is_ratio(container_ratio, SCOPE_RATIO) {
        hints.push(Hint {
            text: format!(
                "The container is {container_ratio:.2}:1, which is neither Flat \
                 ({FLAT_RATIO}:1) nor Scope ({SCOPE_RATIO}:1). An unusual ratio can trouble \
                 a projector."
            ),
        });
    }
    hints
}

fn video_bit_rate_hint(facts: &HintFacts) -> Option<Hint> {
    (facts.video_bit_rate_mbps >= HIGH_VIDEO_BIT_RATE_MBPS).then(|| Hint {
        text: format!(
            "The video bit rate is {} Mbps. A few projectors stumble on a very high rate, \
             and around 200 Mbps looks the same.",
            facts.video_bit_rate_mbps
        ),
    })
}

fn frame_rate_hint(facts: &HintFacts) -> Option<Hint> {
    let interop = facts.standard == Standard::Interop;
    server_compatibility::frame_rate_not_widely_played(facts.fps, interop)
        .map(server_compatibility_hint)
}

fn four_k_stereo_hint(facts: &HintFacts) -> Option<Hint> {
    let (stored_width, _) = facts.stored_raster?;
    server_compatibility::four_k_stereoscopic(stored_width, facts.stereo_3d)
        .map(server_compatibility_hint)
}

// the shared rules leave off the full stop the other hints end with
fn server_compatibility_hint(message: String) -> Hint {
    Hint {
        text: format!("{message}."),
    }
}

fn flat_at_25_fps_hint(facts: &HintFacts) -> Option<Hint> {
    let (width, height) = facts.stored_raster?;
    server_compatibility::flat_at_25_fps(width, height, facts.fps).map(server_compatibility_hint)
}

fn short_reel_hint(facts: &HintFacts) -> Option<Hint> {
    facts
        .reel_frames
        .iter()
        .enumerate()
        .find_map(|(index, frames)| {
            server_compatibility::short_reel(index + 1, *frames as f64 / f64::from(facts.fps))
        })
        .map(server_compatibility_hint)
}

fn output_folder_name_hint(facts: &HintFacts) -> Option<Hint> {
    let name = facts.output_folder_name.as_deref()?;
    server_compatibility::unportable_dcp_folder_name(name).map(server_compatibility_hint)
}

// a font that cannot be read is the build's error to report
fn subtitle_font_hint(facts: &HintFacts) -> Option<Hint> {
    let path = facts.packaged_subtitle_font.as_deref()?;
    let mut signature = Vec::new();
    File::open(path)
        .ok()?
        .take(FONT_SIGNATURE_BYTES)
        .read_to_end(&mut signature)
        .ok()?;
    server_compatibility::font_not_true_type(&short_name(path), &signature)
        .map(server_compatibility_hint)
}

fn source_rate_hint(facts: &HintFacts) -> Option<Hint> {
    let source_fps = facts.source_fps.filter(|fps| *fps > 0.0)?;
    let dcp_fps = f64::from(facts.fps);
    let change = (dcp_fps / source_fps).max(source_fps / dcp_fps);
    (change > LARGEST_SOUND_SPEED_CHANGE).then(|| Hint {
        text: format!(
            "The source runs at {source_fps:.3} fps and the DCP at {} fps, so the sound plays \
             back at a noticeably wrong pitch. Pick a DCP rate closer to the source.",
            facts.fps
        ),
    })
}

fn colour_tag_hint(facts: &HintFacts) -> Option<Hint> {
    let tags = facts.colour_tags.as_ref()?;
    let spelling = tagged_spelling_contradicting(&tags.declared, tags.converted_as)?;
    Some(Hint {
        text: format!(
            "The source's colour tags ({}) name {spelling}, but the picture is converted as \
             another colour space. If the tags are right, set Source colour space to {spelling} \
             or pass --source-colourspace {spelling}.",
            tags.declared.label
        ),
    })
}

fn pull_up_hint(facts: &HintFacts) -> Option<Hint> {
    let source_fps = facts.source_fps.filter(|_| facts.conforms_with_pull_up)?;
    Some(Hint {
        text: pull_up_text(source_fps, facts.fps),
    })
}

pub fn pull_up_text(source_fps: f64, dcp_fps: u32) -> String {
    format!(
        "The {source_fps:.3} fps source will play at {dcp_fps} fps, 0.1% faster, and the sound is \
         pulled up by the same amount to stay in sync. No frame is duplicated or dropped."
    )
}

fn marker_hints(facts: &HintFacts) -> Vec<Hint> {
    let mut hints = Vec::new();
    let placed = |label: &str| facts.marker_labels.iter().any(|placed| placed == label);
    if facts.standard == Standard::Smpte
        && facts.content_type == ContentType::Feature
        && !(placed("FFEC") && placed("FFMC"))
    {
        hints.push(Hint {
            text: "This is a SMPTE feature carrying no FFEC and FFMC markers. Distributors \
                   expect the first frame of end credits and the first frame of moving \
                   credits."
                .to_string(),
        });
    }
    hints
}

const CAPTION_RULES: [CueRule; 2] = [
    CueRule {
        offends: |context| {
            context
                .cue
                .lines
                .iter()
                .any(|line| line.chars().count() > MOST_CAPTION_LINE_CHARACTERS)
        },
        say: |file, at| {
            format!(
                "A caption line in {file} at {at} is longer than {MOST_CAPTION_LINE_CHARACTERS} characters. Keep caption lines to {MOST_CAPTION_LINE_CHARACTERS} at most."
            )
        },
    },
    CueRule {
        offends: |context| context.cue.lines.len() > MOST_CUE_LINES,
        say: |file, at| {
            format!(
                "A caption in {file} at {at} has more than {MOST_CUE_LINES} lines, so it will be truncated."
            )
        },
    },
];

/// SMPTE draws overlapping captions and Interop does not, so this rule is read
/// only when the package is Interop.
const OVERLAPPING_CAPTIONS: CueRule = CueRule {
    offends: |context| {
        context
            .previous_end_ms
            .is_some_and(|previous_end_ms| context.cue.start_ms < previous_end_ms)
    },
    say: |file, at| {
        format!(
            "Captions in {file} overlap at {at}, which an Interop DCP does not allow. Use the SMPTE standard."
        )
    },
};

fn caption_hints(facts: &HintFacts) -> Vec<Hint> {
    let interop = (facts.standard == Standard::Interop).then_some(&OVERLAPPING_CAPTIONS);
    CAPTION_RULES
        .iter()
        .chain(interop)
        .filter_map(|rule| first_offence(&facts.captions, f64::from(facts.fps), rule))
        .collect()
}

// the files carry only their top-aligned cues
const TOP_ALIGNED_SUBTITLE: CueRule = CueRule {
    offends: |_| true,
    say: |_, at| format!("{}.", server_compatibility::top_aligned_subtitle(at)),
};

fn top_aligned_subtitle_hint(facts: &HintFacts) -> Option<Hint> {
    first_offence(
        &facts.top_aligned_subtitles,
        f64::from(facts.fps),
        &TOP_ALIGNED_SUBTITLE,
    )
}

/// The ratio nearest `aspect` among the shapes content is described by.
fn nearest_ratio(aspect: f64) -> f64 {
    NAMED_RATIOS
        .into_iter()
        .min_by(|left, right| (left - aspect).abs().total_cmp(&(right - aspect).abs()))
        .unwrap_or(aspect)
}

fn is_ratio(aspect: f64, ratio: f64) -> bool {
    (aspect - ratio).abs() <= RATIO_TOLERANCE
}

fn aspect_of((width, height): (u32, u32)) -> f64 {
    f64::from(width) / f64::from(height.max(1))
}
fn probe_hint_facts(plan: &CreatePlan) -> HintFacts {
    let planned = crate::preflight::plan_picture(plan).ok().flatten();
    let source = plan.source.as_ref();
    let audio = plan
        .packaged_wav()
        .into_iter()
        .filter_map(|path| {
            // a WAV the true peak pass cannot read is the encode's problem to report
            crate::loudness::measure_true_peak_dbtp(path)
                .ok()
                .map(|true_peak_dbtp| AudioLevel {
                    file: short_name(path),
                    true_peak_dbtp,
                })
        })
        .collect();

    HintFacts {
        standard: plan.standard,
        content_type: plan.content_type,
        fps: plan.fps,
        source_fps: (plan.picture_kind == PictureKind::Video)
            .then_some(source)
            .flatten()
            .map(|info| f64::from(info.fps_num) / f64::from(info.fps_den.max(1))),
        conforms_with_pull_up: (plan.picture_kind == PictureKind::Video)
            .then_some(source)
            .flatten()
            .is_some_and(|info| {
                crate::hfr::conform_source_to_dcp(info.fps_num, info.fps_den, plan.fps)
                    .audio_pull_up
            }),
        stereo_3d: plan.right_eye.is_some(),
        video_bit_rate_mbps: plan.video_bit_rate_mbps,
        container: plan.geometry.container,
        content: planned.map(|picture| picture.content),
        // a sequence nothing here can measure is encoded at the forced raster
        stored_raster: planned
            .map(|picture| picture.raster)
            .or(plan.geometry.forced_raster),
        packaged_channels: packaged_channels(plan),
        content_channels: crate::preflight::content_channels(plan),
        upmix: plan.upmix,
        has_audio: plan.audio.is_some()
            || !plan.channel_files.is_empty()
            || source.is_some_and(|info| info.has_audio),
        audio_language: plan.audio_language.clone(),
        audio,
        marker_labels: placed_marker_labels(plan),
        subtitles: read_cue_files(
            [plan.subtitle.as_deref(), plan.burn_subtitle.as_deref()],
            |_| true,
            plan.fps,
        ),
        captions: read_cue_files([plan.ccap.as_deref(), None], |_| true, plan.fps),
        // a burnt-in subtitle is drawn here rather than by the server
        top_aligned_subtitles: read_cue_files(
            [plan.subtitle.as_deref(), None],
            top_aligned_cue_filter(plan.subtitle_valign.as_deref()),
            plan.fps,
        ),
        reel_frames: planned_reel_frames(plan),
        output_folder_name: plan
            .output
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
        packaged_subtitle_font: plan.subtitle_font.clone(),
        // an HDR option decides the conversion from the grade, not from these tags
        colour_tags: source
            .filter(|_| {
                !plan.hdr_dci
                    && !plan.allow_generic_hdr_tonemap
                    && plan.source_colour.decode_lut().is_none()
            })
            .map(|info| ColourTags {
                declared: declared_colourspace(
                    &info.color_primaries,
                    &info.color_space,
                    &info.color_transfer,
                ),
                converted_as: plan.source_colourspace,
            }),
    }
}

// the packager's alignment override replaces every cue's own alignment
fn top_aligned_cue_filter(valign_override: Option<&str>) -> fn(&StyledCue) -> bool {
    match valign_override {
        None => is_top_aligned_text,
        Some(TOP_VALIGN_OVERRIDE) => is_text,
        Some(_) => |_| false,
    }
}

fn is_text(cue: &StyledCue) -> bool {
    cue.image.is_none()
}

fn is_top_aligned_text(cue: &StyledCue) -> bool {
    is_text(cue) && cue.valign == Some(VAlign::Top)
}

fn planned_reel_frames(plan: &CreatePlan) -> Vec<u64> {
    let Some(total_frames) = crate::preflight::planned_picture_frames(plan) else {
        return Vec::new();
    };
    let ranges = if plan.reel_split_frames.is_empty() {
        crate::reel::plan_reel_ranges(total_frames, plan.fps, plan.reel_length_minutes)
    } else {
        // a split the packager refuses is reported by the build
        crate::reel::plan_reel_ranges_explicit(total_frames, plan.fps, &plan.reel_split_frames)
            .unwrap_or_default()
    };
    ranges.iter().map(crate::reel::ReelRange::frames).collect()
}

/// How many channels the sound track lands with: what the map or the upmix
/// leaves, filled to the count the job asked for, or widened by the wrap's own
/// 5.1 padding when it asked for none.
fn packaged_channels(plan: &CreatePlan) -> Option<u32> {
    let channels = crate::preflight::content_channels(plan)?;
    Some(
        match crate::atmos_track::packaged_sound_channels(
            plan.audio_channels,
            plan.atmos.as_deref(),
        ) {
            Some(count) => count,
            // the wrap widens a 5.1 source to the 16-channel DCP layout on its own
            None if channels == crate::mxf_wrap::CANONICAL_51_CHANNELS => {
                crate::mxf_wrap::DEFAULT_PACKAGED_51_CHANNELS
            }
            None => channels,
        },
    )
}

/// The markers the job places, dropping any spec that does not parse: the
/// packager reports those itself.
fn placed_marker_labels(plan: &CreatePlan) -> Vec<String> {
    plan.markers
        .iter()
        .filter_map(|spec| {
            let (label, offset) = spec.split_once('=')?;
            let marker = crate::markers::Marker::from_label(label)?;
            crate::markers::parse_frame_offset(offset, plan.fps).ok()?;
            Some(marker.label().to_string())
        })
        .collect()
}

/// Read every cue file the audience sees. A file that does not parse is the
/// preflight's refusal to report, so it is skipped here.
fn read_cue_files(
    paths: [Option<&Path>; 2],
    keep: fn(&StyledCue) -> bool,
    fps: u32,
) -> Vec<SubtitleCues> {
    paths
        .into_iter()
        .flatten()
        .filter_map(|path| {
            let cues = postkit::subtitle_formats::load::load_styled_cues(path, f64::from(fps))
                .ok()?
                .cues;
            Some(SubtitleCues {
                file: short_name(path),
                cues: cues
                    .into_iter()
                    .filter(keep)
                    .map(|cue| HintCue {
                        start_ms: cue.start_ms,
                        end_ms: cue.end_ms,
                        lines: cue
                            .plain_text()
                            .lines()
                            .map(|line| line.trim().to_string())
                            .filter(|line| !line.is_empty())
                            .collect(),
                    })
                    .collect(),
            })
        })
        .collect()
}

fn short_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS: u32 = 24;

    fn cue(start_ms: u64, end_ms: u64, lines: &[&str]) -> HintCue {
        HintCue {
            start_ms,
            end_ms,
            lines: lines.iter().map(|line| line.to_string()).collect(),
        }
    }

    /// A job with nothing to say about it, so a test names only what it sets.
    /// The content type is a short: a feature carries its own marker hint.
    fn facts() -> HintFacts {
        HintFacts {
            fps: FPS,
            content_type: ContentType::Short,
            ..Default::default()
        }
    }

    fn texts(facts: &HintFacts) -> Vec<String> {
        hints_from(facts)
            .into_iter()
            .map(|hint| hint.text)
            .collect()
    }

    fn mentions(facts: &HintFacts, needle: &str) -> bool {
        texts(facts).iter().any(|text| text.contains(needle))
    }

    #[test]
    fn a_conversion_the_colour_tags_contradict_is_hinted() {
        let tagged = |converted_as| HintFacts {
            colour_tags: Some(ColourTags {
                declared: declared_colourspace("bt2020", "bt2020nc", "bt2020-10"),
                converted_as,
            }),
            ..facts()
        };
        let contradicted = tagged(postkit::colour::ColourSpace::Rec709);
        assert!(
            mentions(&contradicted, "--source-colourspace rec2020"),
            "{:?}",
            texts(&contradicted)
        );
        assert!(!mentions(
            &tagged(postkit::colour::ColourSpace::Rec2020),
            "colour tags"
        ));
    }

    #[test]
    fn an_interop_package_is_hinted_and_a_smpte_one_is_not() {
        let interop = HintFacts {
            standard: Standard::Interop,
            ..facts()
        };
        assert!(mentions(&interop, "Interop DCP"), "{:?}", texts(&interop));
        assert!(!mentions(&facts(), "Interop DCP"));
    }

    /// A 6-channel package raises the QC-count hint and nothing else, and both
    /// channel hints fire together on a stereo one.
    #[test]
    fn both_channel_hints_can_fire_and_a_16_channel_track_raises_neither() {
        let stereo = HintFacts {
            packaged_channels: Some(2),
            ..facts()
        };
        assert!(mentions(&stereo, "Fewer than 6"), "{:?}", texts(&stereo));
        // the hint names the flag that fixes it
        assert!(
            mentions(&stereo, "--audio-channels 6 (or 16)"),
            "{:?}",
            texts(&stereo)
        );
        assert!(
            raises(
                &stereo,
                server_compatibility::unexpected_sound_channel_count(2)
            ),
            "{:?}",
            texts(&stereo)
        );

        let six = HintFacts {
            packaged_channels: Some(6),
            ..facts()
        };
        assert!(!mentions(&six, "Fewer than 6"), "{:?}", texts(&six));
        assert!(
            raises(
                &six,
                server_compatibility::unexpected_sound_channel_count(6)
            ),
            "{:?}",
            texts(&six)
        );

        let sixteen = HintFacts {
            packaged_channels: Some(16),
            ..facts()
        };
        assert_eq!(hints_from(&sixteen), vec![]);
    }

    #[test]
    fn the_upmix_is_hinted_only_when_it_is_used() {
        let upmixed = HintFacts {
            upmix: true,
            ..facts()
        };
        assert!(mentions(&upmixed, "upmix is in use"));
        assert!(!mentions(&facts(), "upmix is in use"));
    }

    #[test]
    fn stereo_content_is_hinted_and_wider_content_is_not() {
        let stereo_in_eight = HintFacts {
            content_channels: Some(2),
            packaged_channels: Some(8),
            ..facts()
        };
        assert!(mentions(&stereo_in_eight, "centre speaker"));
        let upmixed = HintFacts {
            content_channels: Some(6),
            packaged_channels: Some(16),
            upmix: true,
            ..facts()
        };
        assert!(!mentions(&upmixed, "centre speaker"));
    }

    #[test]
    fn scope_content_in_a_flat_container_is_hinted_and_flat_content_is_not() {
        let letter_boxed = HintFacts {
            container: Some((1998, 1080)),
            content: Some((1998, 836)),
            ..facts()
        };
        assert!(
            mentions(&letter_boxed, "letter-boxed"),
            "{:?}",
            texts(&letter_boxed)
        );

        let fitting = HintFacts {
            content: Some((1998, 1080)),
            ..letter_boxed.clone()
        };
        assert!(!mentions(&fitting, "letter-boxed"), "{:?}", texts(&fitting));
    }

    #[test]
    fn narrow_content_in_a_scope_container_is_hinted_and_190_content_is_not() {
        let pillar_boxed = HintFacts {
            container: Some((2048, 858)),
            content: Some((1526, 858)),
            ..facts()
        };
        assert!(
            mentions(&pillar_boxed, "pillar-boxed"),
            "{:?}",
            texts(&pillar_boxed)
        );

        let wide = HintFacts {
            content: Some((1631, 858)),
            ..pillar_boxed.clone()
        };
        assert!(!mentions(&wide, "pillar-boxed"), "{:?}", texts(&wide));
    }

    #[test]
    fn an_unusual_container_is_hinted_and_flat_and_scope_are_not() {
        let full = HintFacts {
            container: Some((2048, 1080)),
            ..facts()
        };
        assert!(mentions(&full, "neither Flat"), "{:?}", texts(&full));

        for container in [(1998, 1080), (2048, 858), (3996, 2160), (4096, 1716)] {
            let named = HintFacts {
                container: Some(container),
                ..facts()
            };
            assert!(!mentions(&named, "neither Flat"), "{container:?}");
        }
    }

    #[test]
    fn a_very_high_bit_rate_is_hinted_and_one_below_the_line_is_not() {
        let high = HintFacts {
            video_bit_rate_mbps: 245,
            ..facts()
        };
        assert!(mentions(&high, "245 Mbps"), "{:?}", texts(&high));

        let allowed = HintFacts {
            video_bit_rate_mbps: 244,
            ..facts()
        };
        assert!(!mentions(&allowed, "Mbps"), "{:?}", texts(&allowed));
    }

    #[test]
    fn a_frame_rate_not_every_projector_plays_is_hinted_with_its_rate_and_24_is_not() {
        for rate in [25, 48] {
            let job = HintFacts {
                fps: rate,
                ..facts()
            };
            assert!(
                raises(
                    &job,
                    server_compatibility::frame_rate_not_widely_played(rate, false)
                ),
                "{:?}",
                texts(&job)
            );
        }
        let common = HintFacts { fps: 24, ..facts() };
        assert_eq!(hints_from(&common), vec![]);
    }

    #[test]
    fn interop_at_25_fps_gets_the_interop_wording_and_smpte_does_not() {
        let interop = HintFacts {
            fps: 25,
            standard: Standard::Interop,
            ..facts()
        };
        assert!(
            raises(
                &interop,
                server_compatibility::frame_rate_not_widely_played(25, true)
            ),
            "{:?}",
            texts(&interop)
        );

        let smpte = HintFacts { fps: 25, ..facts() };
        assert!(raises(
            &smpte,
            server_compatibility::frame_rate_not_widely_played(25, false)
        ));
        assert!(!raises(
            &smpte,
            server_compatibility::frame_rate_not_widely_played(25, true)
        ));
    }

    #[test]
    fn four_k_3d_is_hinted_and_four_k_2d_or_2k_3d_is_not() {
        let stereo = HintFacts {
            stored_raster: Some((4096, 1716)),
            stereo_3d: true,
            ..facts()
        };
        assert!(
            raises(
                &stereo,
                server_compatibility::four_k_stereoscopic(4096, true)
            ),
            "{:?}",
            texts(&stereo)
        );

        let flat = HintFacts {
            stereo_3d: false,
            ..stereo.clone()
        };
        assert_eq!(hints_from(&flat), vec![]);

        let two_k_stereo = HintFacts {
            stored_raster: Some((2048, 858)),
            ..stereo.clone()
        };
        assert_eq!(hints_from(&two_k_stereo), vec![]);
    }

    /// 25.5/24 is the line: a 25 fps source into a 24 fps DCP stays under it.
    #[test]
    fn a_large_speed_change_is_hinted_and_a_small_one_is_not() {
        let fast = HintFacts {
            fps: 24,
            source_fps: Some(30.0),
            ..facts()
        };
        assert!(mentions(&fast, "wrong pitch"), "{:?}", texts(&fast));

        let near = HintFacts {
            source_fps: Some(25.0),
            ..fast.clone()
        };
        assert!(!mentions(&near, "wrong pitch"), "{:?}", texts(&near));
    }

    #[test]
    fn the_23_976_conform_is_spelled_out_and_a_matched_rate_says_nothing() {
        let pulled_up = HintFacts {
            fps: 24,
            source_fps: Some(24000.0 / 1001.0),
            conforms_with_pull_up: true,
            ..facts()
        };
        assert!(
            mentions(&pulled_up, "0.1% faster"),
            "{:?}",
            texts(&pulled_up)
        );
        assert!(mentions(&pulled_up, "pulled up"));
        assert!(mentions(
            &pulled_up,
            "The 23.976 fps source will play at 24 fps"
        ));

        let ntsc_video = HintFacts {
            fps: 30,
            source_fps: Some(30000.0 / 1001.0),
            ..pulled_up.clone()
        };
        assert!(
            mentions(&ntsc_video, "The 29.970 fps source will play at 30 fps"),
            "{:?}",
            texts(&ntsc_video)
        );

        let matched = HintFacts {
            conforms_with_pull_up: false,
            ..pulled_up.clone()
        };
        assert!(!mentions(&matched, "0.1% faster"));
    }

    #[test]
    fn the_pull_up_hint_is_the_pull_up_text() {
        let source_fps = 30000.0 / 1001.0;
        let pulled_up = HintFacts {
            fps: 30,
            source_fps: Some(source_fps),
            conforms_with_pull_up: true,
            ..facts()
        };
        assert!(
            texts(&pulled_up).contains(&pull_up_text(source_fps, 30)),
            "{:?}",
            texts(&pulled_up)
        );
    }

    #[test]
    fn a_smpte_feature_without_the_credit_markers_is_hinted() {
        let unmarked = HintFacts {
            content_type: ContentType::Feature,
            ..facts()
        };
        assert!(mentions(&unmarked, "FFEC and FFMC"));

        let half = HintFacts {
            marker_labels: vec!["FFEC".to_string()],
            ..unmarked.clone()
        };
        assert!(mentions(&half, "FFEC and FFMC"));

        let marked = HintFacts {
            marker_labels: vec!["FFEC".to_string(), "FFMC".to_string()],
            ..half.clone()
        };
        assert!(!mentions(&marked, "FFEC and FFMC"), "{:?}", texts(&marked));

        let trailer = HintFacts {
            content_type: ContentType::Trailer,
            ..unmarked.clone()
        };
        assert!(!mentions(&trailer, "FFEC and FFMC"));
    }

    fn with_captions(cues: Vec<HintCue>) -> HintFacts {
        HintFacts {
            captions: vec![SubtitleCues {
                file: "captions.srt".to_string(),
                cues,
            }],
            ..facts()
        }
    }

    #[test]
    fn a_caption_line_over_32_characters_is_hinted_and_one_at_32_is_not() {
        let long = with_captions(vec![cue(10_000, 12_000, &["x".repeat(33).as_str()])]);
        assert!(
            mentions(&long, "longer than 32 characters"),
            "{:?}",
            texts(&long)
        );

        let allowed = with_captions(vec![cue(10_000, 12_000, &["x".repeat(32).as_str()])]);
        assert!(!mentions(&allowed, "longer than 32 characters"));
    }

    #[test]
    fn more_than_three_caption_lines_is_hinted_and_three_is_not() {
        let four = with_captions(vec![cue(10_000, 12_000, &["a", "b", "c", "d"])]);
        assert!(mentions(&four, "will be truncated"), "{:?}", texts(&four));

        let three = with_captions(vec![cue(10_000, 12_000, &["a", "b", "c"])]);
        assert!(!mentions(&three, "will be truncated"));
    }

    #[test]
    fn overlapping_captions_are_hinted_on_interop_only() {
        let overlapping = vec![
            cue(10_000, 12_000, &["first"]),
            cue(11_000, 14_000, &["second"]),
        ];
        let interop = HintFacts {
            standard: Standard::Interop,
            ..with_captions(overlapping.clone())
        };
        assert!(mentions(&interop, "overlap at"), "{:?}", texts(&interop));

        let smpte = with_captions(overlapping);
        assert!(!mentions(&smpte, "overlap at"));

        let separated = HintFacts {
            standard: Standard::Interop,
            ..with_captions(vec![
                cue(10_000, 12_000, &["first"]),
                cue(12_000, 14_000, &["second"]),
            ])
        };
        assert!(!mentions(&separated, "overlap at"));
    }

    #[test]
    fn a_clean_job_raises_nothing() {
        let job = HintFacts {
            fps: FPS,
            content_type: ContentType::Short,
            video_bit_rate_mbps: 150,
            container: Some((1998, 1080)),
            content: Some((1998, 1080)),
            packaged_channels: Some(16),
            has_audio: true,
            audio_language: Some("en".to_string()),
            audio: vec![AudioLevel {
                file: "sound.wav".to_string(),
                true_peak_dbtp: -6.0,
            }],
            subtitles: vec![SubtitleCues {
                file: "subs.srt".to_string(),
                cues: vec![
                    cue(5_000, 7_000, &["a line", "another"]),
                    cue(8_000, 10_000, &["one more"]),
                ],
            }],
            ..Default::default()
        };
        assert_eq!(hints_from(&job), vec![]);
    }

    fn raises(facts: &HintFacts, message: Option<String>) -> bool {
        let text = format!("{}.", message.expect("the shared rule fires"));
        texts(facts).contains(&text)
    }

    fn raises_top_aligned_at(texts: &[String], cue_time: &str) -> bool {
        let text = format!("{}.", server_compatibility::top_aligned_subtitle(cue_time));
        texts.contains(&text)
    }

    #[test]
    fn a_flat_raster_at_25_fps_is_hinted_and_at_24_fps_or_scope_is_not() {
        let flat_25 = HintFacts {
            fps: 25,
            stored_raster: Some((1998, 1080)),
            ..facts()
        };
        let flat_message = server_compatibility::flat_at_25_fps(1998, 1080, 25);
        assert!(
            raises(&flat_25, flat_message.clone()),
            "{:?}",
            texts(&flat_25)
        );

        let flat_24 = HintFacts {
            fps: 24,
            ..flat_25.clone()
        };
        assert_eq!(hints_from(&flat_24), vec![]);

        let scope_25 = HintFacts {
            stored_raster: Some((2048, 858)),
            ..flat_25.clone()
        };
        assert!(!raises(&scope_25, flat_message));
    }

    #[test]
    fn the_first_reel_under_5_seconds_is_named_and_a_5_second_reel_is_not() {
        let short = HintFacts {
            reel_frames: vec![u64::from(FPS) * 600, u64::from(FPS) * 4, 1],
            ..facts()
        };
        assert!(
            raises(&short, server_compatibility::short_reel(2, 4.0)),
            "{:?}",
            texts(&short)
        );

        let five_seconds = HintFacts {
            reel_frames: vec![u64::from(FPS) * 5],
            ..facts()
        };
        assert_eq!(hints_from(&five_seconds), vec![]);
    }

    #[test]
    fn a_folder_name_with_a_space_is_hinted_and_an_isdcf_style_name_is_not() {
        let spaced = HintFacts {
            output_folder_name: Some("My Film".to_string()),
            ..facts()
        };
        assert!(
            raises(
                &spaced,
                server_compatibility::unportable_dcp_folder_name("My Film")
            ),
            "{:?}",
            texts(&spaced)
        );

        let plain = HintFacts {
            output_folder_name: Some("MyFilm_FTR-1_F_EN-XX_51_2K_20260930_SMPTE_OV.v2".to_string()),
            ..facts()
        };
        assert_eq!(hints_from(&plain), vec![]);
    }

    #[test]
    fn a_top_aligned_subtitle_is_hinted_with_its_time() {
        let top = HintFacts {
            top_aligned_subtitles: vec![SubtitleCues {
                file: "subs.ass".to_string(),
                cues: vec![cue(4_000, 5_000, &["corner"])],
            }],
            ..facts()
        };
        assert!(
            raises_top_aligned_at(&texts(&top), "00:00:04.000"),
            "{:?}",
            texts(&top)
        );
        assert_eq!(hints_from(&facts()), vec![]);
    }

    fn with_subtitle_font(file_name: &str, data: &[u8]) -> (tempfile::TempDir, HintFacts) {
        let dir = tempfile::tempdir().unwrap();
        let font = dir.path().join(file_name);
        std::fs::write(&font, data).unwrap();
        let facts = HintFacts {
            packaged_subtitle_font: Some(font),
            ..facts()
        };
        (dir, facts)
    }

    #[test]
    fn an_open_type_subtitle_font_is_hinted_by_name() {
        const OPEN_TYPE_DATA: &[u8] = b"OTTO\x00\x0a";
        let (_dir, open_type) = with_subtitle_font("subs.otf", OPEN_TYPE_DATA);
        assert!(
            raises(
                &open_type,
                server_compatibility::font_not_true_type("subs.otf", OPEN_TYPE_DATA)
            ),
            "{:?}",
            texts(&open_type)
        );
    }

    #[test]
    fn a_true_type_or_unreadable_subtitle_font_is_not_hinted() {
        let (_dir, true_type) = with_subtitle_font("subs.ttf", &[0x00, 0x01, 0x00, 0x00, 0x00]);
        assert_eq!(hints_from(&true_type), vec![]);

        let missing = HintFacts {
            packaged_subtitle_font: Some(PathBuf::from("/no/such/font.otf")),
            ..facts()
        };
        assert_eq!(hints_from(&missing), vec![]);
    }

    const BOTTOM_THEN_TOP_ASS: &str = "\
[Script Info]
Title: test

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, Bold, Italic, Underline, Alignment
Style: Default,Arial,40,&H00FFFFFF,0,0,0,2
Style: Top,Arial,40,&H00FFFFFF,0,0,0,8

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:05.00,0:00:07.00,Default,,0,0,0,,bottom
Dialogue: 0,0:00:08.00,0:00:10.00,Top,,0,0,0,,top
";

    fn packaged_ass_hint_texts(valign_override: Option<&str>) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let subtitle = dir.path().join("subs.ass");
        std::fs::write(&subtitle, BOTTOM_THEN_TOP_ASS).unwrap();
        let plan = CreatePlan {
            subtitle: Some(subtitle),
            subtitle_valign: valign_override.map(str::to_string),
            ..Default::default()
        };
        texts(&probe_hint_facts(&plan))
    }

    #[test]
    fn without_an_alignment_override_the_first_top_aligned_cue_is_hinted() {
        let texts = packaged_ass_hint_texts(None);
        assert!(raises_top_aligned_at(&texts, "00:00:08.000"), "{texts:?}");
    }

    #[test]
    fn a_top_alignment_override_hints_the_first_cue() {
        let texts = packaged_ass_hint_texts(Some("top"));
        assert!(raises_top_aligned_at(&texts, "00:00:05.000"), "{texts:?}");
    }

    #[test]
    fn a_bottom_or_centre_alignment_override_hints_nothing() {
        for valign_override in ["bottom", "center"] {
            let texts = packaged_ass_hint_texts(Some(valign_override));
            for cue_time in ["00:00:05.000", "00:00:08.000"] {
                assert!(
                    !raises_top_aligned_at(&texts, cue_time),
                    "{valign_override}: {texts:?}"
                );
            }
        }
    }

    #[test]
    fn the_packaged_subtitle_font_is_carried_into_the_facts() {
        let font = PathBuf::from("/fonts/Subtitles.otf");
        let plan = CreatePlan {
            subtitle_font: Some(font.clone()),
            ..Default::default()
        };
        assert_eq!(probe_hint_facts(&plan).packaged_subtitle_font, Some(font));
    }

    #[test]
    fn a_channel_set_is_sound() {
        let plan = CreatePlan {
            channel_files: vec![PathBuf::from("mix.L.wav"), PathBuf::from("mix.R.wav")],
            ..Default::default()
        };
        assert!(probe_hint_facts(&plan).has_audio);
    }

    #[test]
    fn a_still_held_for_3_seconds_plans_one_3_second_reel() {
        let plan = CreatePlan {
            picture_kind: PictureKind::Still,
            still_frames: u64::from(FPS) * 3,
            fps: FPS,
            ..Default::default()
        };
        assert_eq!(
            probe_hint_facts(&plan).reel_frames,
            vec![u64::from(FPS) * 3]
        );
    }
}
