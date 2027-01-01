//! Every refusal a `create` job can make before the encode starts.
//!
//! The rule: a refusal that fires once the encode has run must also fire from
//! here, so nothing spends a whole encode to find out it cannot be packaged.
//! Each check still lives in the module that owns it, and this runs them in one
//! order over one description of the job.

use postkit::hints::{CueRule, HintCue, MOST_CUE_LINES, SubtitleCues, first_offence};
use std::path::{Path, PathBuf};

use postkit::colour::ColourSpace;
use postkit::encode::InputType;
use postkit::subtitle_raster::BurnStyleOverrides;

use crate::source_picture::{EncodeGeometry, SourcePictureOptions};
use crate::{ContentType, Standard};

/// The shape of picture a job was pointed at: a video file, a single image held
/// for a length, or a directory of codestreams that is already compressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PictureKind {
    #[default]
    Video,
    Still,
    Codestreams,
}

pub fn is_precompressed(input_type: InputType) -> bool {
    matches!(input_type, InputType::J2kSequence | InputType::PictureMxf)
}

/// What a `create` job settles before the encode, as both front ends describe it.
#[derive(Debug, Clone)]
pub struct CreatePlan {
    pub picture: PathBuf,
    pub picture_kind: PictureKind,
    /// What ffprobe read from a video or still picture. The probe counts frames
    /// by decoding, so the front end that already ran one passes it in rather
    /// than paying for a second.
    pub source: Option<postkit::probe::VideoInfo>,
    /// Frames a still is held for; zero when the picture is not a still.
    pub still_frames: u64,
    pub fps: u32,
    pub picture_options: SourcePictureOptions,
    pub geometry: EncodeGeometry,
    pub trim_start_frames: u64,
    pub trim_end_frames: u64,
    pub video_fade_in_seconds: Option<f64>,
    pub video_fade_out_seconds: Option<f64>,
    pub forces_input_range: bool,
    pub pad_head_frames: u64,
    pub pad_tail_frames: u64,
    /// The sound file, or the directory of channel WAVs the build routes into
    /// one. None packages whatever the picture carries.
    pub audio: Option<PathBuf>,
    /// Mono WAVs the build routes into one sound file by their channel suffix,
    /// in place of `audio`.
    pub channel_files: Vec<PathBuf>,
    pub audio_map: Option<String>,
    /// Whether the stereo-to-5.1 upmix is in use.
    pub upmix: bool,
    pub audio_input_order: crate::mxf_wrap::AudioInputOrder,
    pub hi_channel: Option<u32>,
    pub vi_channel: Option<u32>,
    /// How many channels the packaged sound track is filled to. None leaves the
    /// wrap's own rule, which widens 5.1 to 16 and touches nothing else.
    pub audio_channels: Option<u32>,
    pub audio_language: Option<String>,
    pub loudness_target: Option<String>,
    pub subtitle: Option<PathBuf>,
    pub additional_subtitle_languages: Vec<String>,
    pub subtitle_options: crate::subtitle::SubtitleOptions,
    pub ccap: Option<PathBuf>,
    pub version_ccaps: Vec<PathBuf>,
    pub burn_subtitle: Option<PathBuf>,
    pub burn_subtitle_font: Option<PathBuf>,
    pub burn_style: BurnStyleOverrides,
    pub source_colourspace: ColourSpace,
    /// The colour the encoder's frames arrive in, which decides whether a burn
    /// or a mark can still be drawn into them.
    pub source_colour: postkit::encode::SourceColour,
    pub allow_generic_hdr_tonemap: bool,
    pub atmos: Option<PathBuf>,
    /// `LABEL=timecode` marker requests, unparsed.
    pub markers: Vec<String>,
    pub standard: Standard,
    pub content_type: ContentType,
    pub encrypt: bool,
    /// Whether a signer was named, so the CPL and PKL will carry a signature.
    pub signed: bool,
    pub hdr_dci: bool,
    pub video_bit_rate_mbps: u32,
    pub right_eye: Option<PathBuf>,
    pub four_k: bool,
    pub reel_length_minutes: u32,
    pub reel_split_frames: Vec<u64>,
    /// How many library items are joined onto the build as extra reels.
    pub library_items: usize,
    pub output: PathBuf,
    pub resume: bool,
    pub timeline: Option<postkit::timeline::Timeline>,
}

impl Default for CreatePlan {
    fn default() -> Self {
        CreatePlan {
            picture: PathBuf::new(),
            picture_kind: PictureKind::default(),
            source: None,
            still_frames: 0,
            fps: 24,
            picture_options: SourcePictureOptions::default(),
            geometry: EncodeGeometry::default(),
            trim_start_frames: 0,
            trim_end_frames: 0,
            video_fade_in_seconds: None,
            video_fade_out_seconds: None,
            forces_input_range: false,
            pad_head_frames: 0,
            pad_tail_frames: 0,
            audio: None,
            channel_files: Vec::new(),
            audio_map: None,
            upmix: false,
            audio_input_order: Default::default(),
            hi_channel: None,
            vi_channel: None,
            audio_channels: None,
            audio_language: None,
            loudness_target: None,
            subtitle: None,
            additional_subtitle_languages: Vec::new(),
            subtitle_options: crate::subtitle::SubtitleOptions::default(),
            ccap: None,
            version_ccaps: Vec::new(),
            burn_subtitle: None,
            burn_subtitle_font: None,
            burn_style: BurnStyleOverrides::default(),
            source_colourspace: ColourSpace::Rec709,
            source_colour: postkit::encode::SourceColour::default(),
            allow_generic_hdr_tonemap: false,
            atmos: None,
            markers: Vec::new(),
            standard: Standard::default(),
            content_type: ContentType::default(),
            encrypt: false,
            signed: false,
            hdr_dci: false,
            video_bit_rate_mbps: 0,
            right_eye: None,
            four_k: false,
            reel_length_minutes: 0,
            reel_split_frames: Vec::new(),
            library_items: 0,
            output: PathBuf::new(),
            resume: false,
            timeline: None,
        }
    }
}

impl CreatePlan {
    /// The one WAV the job packages, when there is one to read now. A directory
    /// of channel WAVs is routed into a single file during the build, and sound
    /// demuxed from the picture does not exist yet, so neither is readable here.
    pub fn packaged_wav(&self) -> Option<&Path> {
        self.audio.as_deref().filter(|path| path.is_file())
    }

    pub fn soundtrack_source(&self) -> crate::isdcf_title::SoundtrackSource<'_> {
        use crate::isdcf_title::PictureSound;

        crate::isdcf_title::SoundtrackSource {
            audio: self.audio.as_deref(),
            channel_files: (!self.channel_files.is_empty()).then_some(&self.channel_files),
            picture_sound: match &self.timeline {
                Some(timeline) => Some(PictureSound::Timeline(timeline)),
                None => self.video_file().map(PictureSound::Video),
            },
            audio_map: self.audio_map.as_deref(),
            upmix: self.upmix,
            input_order: self.audio_input_order,
            hi_channel: self.hi_channel,
            vi_channel: self.vi_channel,
        }
    }

    pub fn sound_layout(&self) -> Result<Option<crate::sound_layout::SoundLayout>, String> {
        crate::isdcf_title::build_sound_layout(&self.soundtrack_source())
    }

    fn is_codestreams(&self) -> bool {
        self.picture_kind == PictureKind::Codestreams
    }

    fn is_picture_mxf(&self) -> bool {
        self.is_codestreams()
            && postkit::encode::detect_input_type(&self.picture) == InputType::PictureMxf
    }

    // the GUI plans an image sequence directory as Video too
    fn video_file(&self) -> Option<&Path> {
        (self.picture_kind == PictureKind::Video && self.picture.is_file())
            .then_some(self.picture.as_path())
    }

    fn trims(&self) -> bool {
        self.trim_start_frames + self.trim_end_frames > 0
    }
}

/// What the encode will hand the packager: the raster it produces, and the size
/// the content itself lands at inside that raster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedPicture {
    pub raster: (u32, u32),
    pub content: (u32, u32),
}

type PlanCheck = fn(&CreatePlan) -> Result<(), String>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckReads {
    // a timeline runs these once a clip
    Picture,
    Job,
}

// cheapest and most specific first: the first refusal printed is the one to fix
const PLAN_CHECKS: [(PlanCheck, CheckReads); 27] = [
    (check_picture_mxf, CheckReads::Picture),
    (check_precompressed_colourspace, CheckReads::Picture),
    (check_precompressed_picture, CheckReads::Picture),
    (check_video_decodable, CheckReads::Picture),
    (check_hdr_to_dci_lut, CheckReads::Job),
    (check_hdr_source_path, CheckReads::Picture),
    (check_fps_resolution, CheckReads::Job),
    (check_still_length, CheckReads::Picture),
    (check_input_range, CheckReads::Picture),
    (check_trim, CheckReads::Picture),
    (check_video_fades, CheckReads::Picture),
    (check_burn, CheckReads::Job),
    (check_stereo_hdr_dci, CheckReads::Job),
    (check_reel_splitting, CheckReads::Job),
    (check_supplied_xml_is_not_split, CheckReads::Job),
    (check_library_items, CheckReads::Job),
    (check_markers, CheckReads::Job),
    (check_audio_map, CheckReads::Job),
    (check_audio_channels, CheckReads::Job),
    (check_loudness_target, CheckReads::Job),
    (check_active_area, CheckReads::Picture),
    (check_sound, CheckReads::Job),
    (check_signed_when_encrypted, CheckReads::Job),
    (check_atmos, CheckReads::Job),
    (check_timed_text, CheckReads::Job),
    (check_additional_subtitle_languages, CheckReads::Job),
    (check_resume, CheckReads::Picture),
];

pub fn warn_dropped_override_tags_in_plan(plan: &CreatePlan) {
    for path in [
        plan.subtitle.as_deref(),
        plan.burn_subtitle.as_deref(),
        plan.ccap.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        // a file that does not parse is already a refusal
        if let Ok(parsed) =
            postkit::subtitle_formats::load::load_styled_cues(path, f64::from(plan.fps))
        {
            crate::subtitle::warn_dropped_override_tags(&parsed.warnings);
        }
    }
}

pub fn check_before_encode(plan: &CreatePlan) -> Result<(), Vec<String>> {
    let refusals = match &plan.timeline {
        None => run_checks(plan, |_| true),
        Some(timeline) => check_timeline(plan, timeline),
    };
    if refusals.is_empty() {
        return Ok(());
    }
    Err(refusals)
}

fn run_checks(plan: &CreatePlan, runs: impl Fn(CheckReads) -> bool) -> Vec<String> {
    PLAN_CHECKS
        .iter()
        .filter(|(_, reads)| runs(*reads))
        .filter_map(|(check, _)| check(plan).err())
        .collect()
}

fn check_timeline(plan: &CreatePlan, timeline: &postkit::timeline::Timeline) -> Vec<String> {
    let mut refusals = Vec::new();
    match timeline.check() {
        Err(refusal) => refusals.push(refusal),
        Ok(()) => {
            for (index, clip) in timeline.clips.iter().enumerate() {
                let name = format!("clip {} ({})", index + 1, clip.picture.display());
                refusals.extend(
                    run_checks(&clip_plan(plan, clip), |reads| reads == CheckReads::Picture)
                        .into_iter()
                        .map(|refusal| format!("{name}: {refusal}")),
                );
            }
        }
    }
    refusals.extend(run_checks(plan, |reads| reads == CheckReads::Job));
    refusals
}

// the clip as a one-picture job, for the checks that read the picture
fn clip_plan(plan: &CreatePlan, clip: &postkit::timeline::Clip) -> CreatePlan {
    let picture_kind = if postkit::still::is_still_image(&clip.picture) {
        PictureKind::Still
    } else if is_precompressed(postkit::encode::detect_input_type(&clip.picture)) {
        PictureKind::Codestreams
    } else {
        PictureKind::Video
    };
    let probed = picture_kind != PictureKind::Codestreams
        || postkit::encode::detect_input_type(&clip.picture) == InputType::PictureMxf;
    CreatePlan {
        picture: clip.picture.clone(),
        picture_kind,
        source: probed
            .then(|| crate::probe::probe_video(&clip.picture))
            .flatten(),
        still_frames: if picture_kind == PictureKind::Still {
            clip.out_frame - clip.in_frame
        } else {
            0
        },
        source_colour: if clip.source_colour == postkit::encode::SourceColour::default() {
            plan.source_colour.clone()
        } else {
            clip.source_colour.clone()
        },
        trim_start_frames: 0,
        trim_end_frames: 0,
        timeline: None,
        ..plan.clone()
    }
}

// wrapped codestreams cannot be retimed to another rate
fn check_picture_mxf(plan: &CreatePlan) -> Result<(), String> {
    if !plan.is_picture_mxf() {
        return Ok(());
    }
    let info = postkit::mxf_unwrap::probe_picture_mxf(&plan.picture)?;
    if info.edit_rate_den != 1 {
        return Err(format!(
            "{} runs at {}/{} fps, and a DCP runs at a whole number of frames a second",
            plan.picture.display(),
            info.edit_rate_num,
            info.edit_rate_den
        ));
    }
    if info.edit_rate_num != plan.fps {
        return Err(format!(
            "{} runs at {} fps, the job asks for {} fps",
            plan.picture.display(),
            info.edit_rate_num,
            plan.fps
        ));
    }
    Ok(())
}

fn check_precompressed_colourspace(plan: &CreatePlan) -> Result<(), String> {
    if !plan.is_codestreams() {
        return Ok(());
    }
    crate::encode::check_precompressed_colourspace(plan.source_colourspace)
}

fn check_precompressed_picture(plan: &CreatePlan) -> Result<(), String> {
    if !plan.is_codestreams() {
        return Ok(());
    }
    crate::source_picture::check_precompressed_picture(&plan.picture_options)
}

fn check_video_decodable(plan: &CreatePlan) -> Result<(), String> {
    let Some(video) = plan.video_file() else {
        return Ok(());
    };
    crate::probe::ensure_video_decodable(video)
}

fn check_hdr_to_dci_lut(plan: &CreatePlan) -> Result<(), String> {
    let postkit::encode::SourceColour::DciLut(lut) = &plan.source_colour else {
        return Ok(());
    };
    if lut.is_file() {
        return Ok(());
    }
    Err(format!("HDR-to-DCI LUT not found: {}", lut.display()))
}

pub const HDR_SOURCE_NEEDS_A_LUT: &str = "HDR source requires --hdr-to-dci-lut. Use \
    --allow-generic-hdr-tonemap only for an explicitly accepted generic transform.";

fn check_hdr_source_path(plan: &CreatePlan) -> Result<(), String> {
    if !plan.source_colour.is_display_rgb() || plan.allow_generic_hdr_tonemap {
        return Ok(());
    }
    let Some(video) = plan.video_file() else {
        return Ok(());
    };
    if crate::dolby_vision::detect_hdr_type(video) == postkit::dolby_vision::HdrType::Sdr {
        return Ok(());
    }
    Err(HDR_SOURCE_NEEDS_A_LUT.into())
}

fn check_fps_resolution(plan: &CreatePlan) -> Result<(), String> {
    let refusal = crate::hfr::validate_fps_resolution(
        plan.fps,
        plan.four_k,
        plan.standard == Standard::Smpte,
    );
    let conformed_source = plan
        .source
        .as_ref()
        .filter(|_| plan.picture_kind == PictureKind::Video)
        .filter(|info| {
            crate::hfr::conform_source_to_dcp(info.fps_num, info.fps_den, plan.fps).audio_pull_up
        });
    let Some(source) = conformed_source else {
        return refusal;
    };
    refusal.map_err(|refusal| {
        format!(
            "{refusal} (the {:.3} fps source packages at {} fps)",
            f64::from(source.fps_num) / f64::from(source.fps_den),
            plan.fps
        )
    })
}

fn check_still_length(plan: &CreatePlan) -> Result<(), String> {
    if plan.picture_kind != PictureKind::Still || plan.still_frames > 0 {
        return Ok(());
    }
    Err("--still-length: a still must be held for at least one frame".into())
}

fn check_input_range(plan: &CreatePlan) -> Result<(), String> {
    if !plan.forces_input_range || plan.picture_kind == PictureKind::Video {
        return Ok(());
    }
    Err(
        "--input-range applies to a video input; a J2K/image sequence carries no decode range"
            .into(),
    )
}

fn source_frame_count(plan: &CreatePlan) -> Option<u64> {
    let source_frames = match plan.picture_kind {
        PictureKind::Still => plan.still_frames,
        PictureKind::Codestreams if plan.is_picture_mxf() => {
            u64::from(plan.source.as_ref()?.total_frames)
        }
        PictureKind::Codestreams => crate::trim::frame_count(&plan.picture),
        PictureKind::Video => u64::from(plan.source.as_ref()?.total_frames),
    };
    (source_frames > 0).then_some(source_frames)
}

fn check_trim(plan: &CreatePlan) -> Result<(), String> {
    if !plan.trims() {
        return Ok(());
    }
    let Some(source_frames) = source_frame_count(plan) else {
        return Ok(());
    };
    crate::trim::kept_frames(source_frames, plan.trim_start_frames, plan.trim_end_frames)
        .map(|_| ())
}

fn video_encode_window(
    plan: &CreatePlan,
    source_frames: u64,
) -> Option<postkit::encode::FrameRange> {
    if !plan.trims() {
        return None;
    }
    let kept_frames =
        crate::trim::kept_frames(source_frames, plan.trim_start_frames, plan.trim_end_frames)
            .ok()?;
    crate::trim::encode_window(&plan.picture, plan.trim_start_frames, kept_frames)
}

fn check_video_fades(plan: &CreatePlan) -> Result<(), String> {
    if plan.picture_kind == PictureKind::Still && plan.still_frames > 0 {
        return postkit::still::StillFades {
            fade_in_seconds: plan.video_fade_in_seconds,
            fade_out_seconds: plan.video_fade_out_seconds,
        }
        .validate(
            plan.still_frames,
            postkit::encode::FrameRate::whole(plan.fps.max(1)),
        );
    }
    let Some(source) = plan.source.as_ref().filter(|_| plan.video_file().is_some()) else {
        return Ok(());
    };
    let source_frames = u64::from(source.total_frames);
    // a trim that keeps nothing is check_trim's refusal
    if plan.trims()
        && crate::trim::kept_frames(source_frames, plan.trim_start_frames, plan.trim_end_frames)
            .is_err()
    {
        return Ok(());
    }
    // the position moves the fades on the clock, not their lengths
    crate::audio_adjust::video_fade_filter(
        plan.video_fade_in_seconds,
        plan.video_fade_out_seconds,
        &crate::audio_adjust::TrimmedPicture {
            source_frames,
            trim_start_frames: plan.trim_start_frames,
            trim_end_frames: plan.trim_end_frames,
            fps: f64::from(plan.fps.max(1)),
        },
        crate::audio_adjust::FadeFilterPosition::AfterTrim,
    )
    .map(|_| ())
}

fn check_burn(plan: &CreatePlan) -> Result<(), String> {
    let Some(burn) = &plan.burn_subtitle else {
        return Ok(());
    };
    let timed_text: Vec<&Path> = [plan.subtitle.as_deref(), plan.ccap.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    crate::subtitle::check_burn_supported(
        burn,
        &timed_text,
        &plan.source_colour,
        plan.is_codestreams(),
    )?;
    crate::subtitle::check_subtitle_burn(
        burn,
        plan.burn_subtitle_font.as_deref(),
        postkit::encode::FrameRate::whole(plan.fps),
        &plan.burn_style,
    )
}

fn check_stereo_hdr_dci(plan: &CreatePlan) -> Result<(), String> {
    if !plan.hdr_dci || plan.right_eye.is_none() {
        return Ok(());
    }
    Err("--hdr-dci is not supported for stereoscopic (3D) DCPs".into())
}

fn check_reel_splitting(plan: &CreatePlan) -> Result<(), String> {
    check_reel_split_support(&ReelSplitContent {
        splitting: plan.reel_length_minutes > 0 || !plan.reel_split_frames.is_empty(),
        stereo_3d: plan.right_eye.is_some(),
        hdr_dci: plan.hdr_dci,
    })
}

fn check_supplied_xml_is_not_split(plan: &CreatePlan) -> Result<(), String> {
    use postkit::subtitle_formats::load::{SubtitleInputKind, detect_subtitle_kind};

    let is_supplied_xml =
        |path: &PathBuf| matches!(detect_subtitle_kind(path), Ok(SubtitleInputKind::DcpXml));
    let splitting = plan.reel_length_minutes > 0 || !plan.reel_split_frames.is_empty();
    let track_is_split = splitting
        && [&plan.subtitle, &plan.ccap]
            .into_iter()
            .flatten()
            .any(is_supplied_xml);
    // --versions packages an XML when the film fits in one reel
    let version_reels = planned_picture_frames(plan).map_or(1, |frames| {
        crate::reel::plan_reel_ranges(frames, plan.fps, plan.reel_length_minutes).len()
    });
    let version_is_split = version_reels > 1 && plan.version_ccaps.iter().any(is_supplied_xml);
    if track_is_split || version_is_split {
        return Err(crate::subtitle::SUPPLIED_XML_REFUSED_ON_SPLIT.to_string());
    }
    Ok(())
}

fn check_library_items(plan: &CreatePlan) -> Result<(), String> {
    check_library_item_support(&LibraryItemContent {
        attached: plan.library_items > 0,
        stereo_3d: plan.right_eye.is_some(),
        atmos: plan.atmos.is_some(),
        hdr_dci: plan.hdr_dci,
        markers: !plan.markers.is_empty(),
    })
}

/// What a build with library items joined onto it would have to carry, for the
/// tracks an item reel has no place for.
pub struct LibraryItemContent {
    pub attached: bool,
    pub stereo_3d: bool,
    pub atmos: bool,
    pub hdr_dci: bool,
    pub markers: bool,
}

/// An item reel is ordinary 2D SDR picture and sound, so a composition carrying
/// any of these would need the item conformed to something this cannot make.
pub fn check_library_item_support(content: &LibraryItemContent) -> Result<(), String> {
    if !content.attached {
        return Ok(());
    }
    if content.stereo_3d {
        return Err(
            "library items are not supported with stereoscopic 3D: an item has one eye".to_string(),
        );
    }
    if content.atmos {
        return Err(
            "library items are not supported with Atmos: the auxiliary track covers the \
             feature's reels and an item reel carries none"
                .to_string(),
        );
    }
    if content.hdr_dci {
        return Err(
            "library items are not supported with --hdr-dci: an item would have to be graded \
             to ST 2084 PQ to sit in the same composition"
                .to_string(),
        );
    }
    if content.markers {
        return Err(
            "--marker is not supported with library items: a marker offset is relative to its \
             own reel, and the items move which reel the feature is. A composition with items \
             gets the default FFOC/LFOC pair"
                .to_string(),
        );
    }
    Ok(())
}

/// What a split composition would have to carry, for the tracks the multi-reel
/// packer has no place for.
pub struct ReelSplitContent {
    pub splitting: bool,
    pub stereo_3d: bool,
    pub hdr_dci: bool,
}

/// Reel splitting takes the single-reel package apart, and these two ride on
/// the whole composition, so the packer would have to drop them.
pub fn check_reel_split_support(content: &ReelSplitContent) -> Result<(), String> {
    if !content.splitting {
        return Ok(());
    }
    if content.stereo_3d {
        return Err("stereoscopic 3D is not supported with reel splitting".to_string());
    }
    if content.hdr_dci {
        return Err("--hdr-dci is not supported with reel splitting".to_string());
    }
    Ok(())
}

// with no frame count here the offsets are checked against the packaged length after the encode
const MARKER_LENGTH_NOT_KNOWN_YET: u64 = u64::MAX;

fn check_markers(plan: &CreatePlan) -> Result<(), String> {
    let picture_frames = planned_picture_frames(plan).unwrap_or(MARKER_LENGTH_NOT_KNOWN_YET);
    plan.markers.iter().try_for_each(|spec| {
        crate::markers::parse_marker_arg(spec, plan.fps, picture_frames).map(|_| ())
    })
}

fn check_audio_map(plan: &CreatePlan) -> Result<(), String> {
    let (Some(spec), Some(wav)) = (&plan.audio_map, plan.packaged_wav()) else {
        return Ok(());
    };
    crate::audio_map::parse_audio_map(spec, postkit::wav_io::channel_count(wav)?).map(|_| ())
}

/// How many channels the content fills once the map or the upmix has placed
/// them, before any silent fill. None when there is no WAV to read yet.
pub(crate) fn content_channels(plan: &CreatePlan) -> Option<u32> {
    let wav = plan.packaged_wav()?;
    let source_channels = u32::from(read_wav_spec(wav).ok()?.channels);
    match (&plan.audio_map, plan.upmix) {
        (Some(spec), _) => Some(
            crate::audio_map::parse_audio_map(spec, source_channels as usize)
                .ok()?
                .output_channels() as u32,
        ),
        (None, true) => Some(crate::mxf_wrap::CANONICAL_51_CHANNELS),
        (None, false) => Some(source_channels),
    }
}

fn check_audio_channels(plan: &CreatePlan) -> Result<(), String> {
    if let Some(packaged) = plan.audio_channels {
        crate::mxf_wrap::check_packaged_channel_count(packaged)?;
    }
    let requested =
        crate::atmos_track::packaged_sound_channels(plan.audio_channels, plan.atmos.as_deref());
    match plan.sound_layout()? {
        Some(layout) => layout.packaged_channels(requested).map(|_| ()),
        None => Ok(()),
    }
}

fn check_loudness_target(plan: &CreatePlan) -> Result<(), String> {
    let Some(spec) = &plan.loudness_target else {
        return Ok(());
    };
    crate::loudness::parse_loudness_target(spec).map(|_| ())
}

/// The active area a container declares has to fit inside the frames the encoder
/// produces, and the plan says what those frames will be.
fn check_active_area(plan: &CreatePlan) -> Result<(), String> {
    let Some((active_width, active_height)) = plan.geometry.container else {
        return Ok(());
    };
    let Some(planned) = plan_picture(plan)? else {
        return Ok(());
    };
    crate::cpl::check_active_area_fits(
        planned.raster.0,
        planned.raster.1,
        active_width,
        active_height,
    )
}

fn check_sound(plan: &CreatePlan) -> Result<(), String> {
    let Some(wav) = plan.packaged_wav() else {
        return Ok(());
    };
    let spec = read_wav_spec(wav)?;
    check_packageable_sound(&spec, wav)?;
    crate::pad::check_frame_aligned_sample_rate(spec.sample_rate, plan.fps)
}

/// The wrap widens 8 and 16-bit samples to the 24-bit the essence carries, which
/// loses nothing. Nothing converts a deeper or floating point master, so it would
/// package into a DCP that fails its own verification after the whole encode.
fn check_packageable_sound(spec: &hound::WavSpec, wav: &Path) -> Result<(), String> {
    let widens = spec.sample_format == hound::SampleFormat::Int
        && (spec.bits_per_sample == crate::mxf_wrap::PACKAGED_BITS_PER_SAMPLE
            || crate::mxf_wrap::PROMOTABLE_BITS_PER_SAMPLE.contains(&spec.bits_per_sample));
    if !widens {
        let carried = match spec.sample_format {
            hound::SampleFormat::Float => "float",
            hound::SampleFormat::Int => "integer",
        };
        return Err(format!(
            "{} carries {}-bit {carried} sound, which cannot be widened to {}-bit without \
             losing samples: convert it with ffmpeg -c:a pcm_s24le",
            wav.display(),
            spec.bits_per_sample,
            crate::mxf_wrap::PACKAGED_BITS_PER_SAMPLE,
        ));
    }
    if !crate::mxf_wrap::DCP_SAMPLE_RATES.contains(&spec.sample_rate) {
        return Err(format!(
            "{} is sampled at {} Hz; DCI allows {} or {} Hz",
            wav.display(),
            spec.sample_rate,
            crate::mxf_wrap::DCP_SAMPLE_RATES[0],
            crate::mxf_wrap::DCP_SAMPLE_RATES[1],
        ));
    }
    Ok(())
}

pub const ENCRYPTED_PACKAGE_NEEDS_SIGNER: &str = "an encrypted package needs a signed CPL and PKL: \
     name a signer with --signer-cert and --signer-key";

/// A KDM binds to a signed CPL, so an encrypted package with nothing to sign it
/// is one no projector can be given keys for.
fn check_signed_when_encrypted(plan: &CreatePlan) -> Result<(), String> {
    if !plan.encrypt || plan.signed {
        return Ok(());
    }
    Err(format!(
        "{ENCRYPTED_PACKAGE_NEEDS_SIGNER}, or build it without --encrypt"
    ))
}

fn check_atmos(plan: &CreatePlan) -> Result<(), String> {
    let Some(atmos) = &plan.atmos else {
        return Ok(());
    };
    check_atmos_path(atmos)?;
    check_atmos_sync_sound(plan)?;
    let source = crate::atmos_track::AtmosSource::open(atmos, plan.fps)?;
    let Some(picture_frames) = planned_picture_frames(plan) else {
        return Ok(());
    };
    check_atmos_frame_count(source.frame_count(), picture_frames)
}

/// Parse every timed-text file with the reader the wrap uses, so a file the
/// packager cannot read is refused in a second rather than after the encode.
fn check_timed_text(plan: &CreatePlan) -> Result<(), String> {
    for path in [plan.subtitle.as_deref(), plan.ccap.as_deref()]
        .into_iter()
        .flatten()
        .filter(|path| path.exists())
    {
        crate::subtitle::check_timed_text_readable(path, plan.fps, &plan.subtitle_options)?;
        check_supplied_xml_fits_the_picture(plan, path)?;
    }
    if let Some(ccap) = plan.ccap.as_deref().filter(|path| path.exists()) {
        check_caption_limits(ccap, plan.fps, plan.subtitle_options.wrap_cols)?;
        check_caption_size(plan, ccap, &plan.subtitle_options.for_closed_caption())?;
    }
    for ccap in plan.version_ccaps.iter().filter(|path| path.exists()) {
        crate::subtitle::check_timed_text_readable(ccap, plan.fps, &plan.subtitle_options)?;
        check_caption_limits(ccap, plan.fps, None)?;
        let unwrapped = crate::subtitle::SubtitleOptions {
            wrap_cols: None,
            ..plan.subtitle_options.for_closed_caption()
        };
        check_caption_size(plan, ccap, &unwrapped)?;
    }
    Ok(())
}

const MOST_CAPTION_XML_BYTES: usize = 256 * 1024;

fn check_caption_size(
    plan: &CreatePlan,
    path: &Path,
    options: &crate::subtitle::SubtitleOptions,
) -> Result<(), String> {
    use postkit::subtitle_formats::load::{SubtitleInputKind, detect_subtitle_kind};

    let file = crate::hints::short_name(path);
    if detect_subtitle_kind(path)? == SubtitleInputKind::DcpXml {
        let bytes = std::fs::metadata(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?
            .len();
        if bytes > MOST_CAPTION_XML_BYTES as u64 {
            return Err(format!(
                "the closed caption XML {file} is {bytes} bytes and {MOST_CAPTION_XML_BYTES} is \
                 the most a DCP can have: take the indentation and fades out of it, or give the \
                 captions as an SRT"
            ));
        }
        return Ok(());
    }
    let Some(picture_frames) = planned_picture_frames(plan) else {
        return Ok(());
    };
    let trimmed = plan.trim_start_frames + plan.trim_end_frames > 0;
    let trim = if trimmed && plan.timeline.is_none() {
        crate::subtitle::SourceTrim {
            start_frames: plan.trim_start_frames,
            kept_frames: picture_frames - plan.pad_head_frames - plan.pad_tail_frames,
        }
    } else {
        crate::subtitle::SourceTrim::default()
    };
    let cues = crate::subtitle::load_cues_for_package(path, plan.fps)?;
    let cues = crate::subtitle::trim_wrap_and_reorder(&cues, trim, plan.fps, options);
    let reels = crate::reel::job_reel_ranges(
        picture_frames,
        plan.fps,
        &plan.reel_split_frames,
        plan.reel_length_minutes,
    )?;
    for (index, reel) in reels.iter().enumerate() {
        let bytes = crate::subtitle::reel_dcst_bytes(&cues, *reel, plan.fps, options);
        if bytes > MOST_CAPTION_XML_BYTES {
            return Err(format!(
                "the closed captions of {file} in reel {} come to {bytes} bytes of XML and \
                 {MOST_CAPTION_XML_BYTES} is the most a reel can have: split the film into \
                 shorter reels with --reel-length or --split-at",
                index + 1
            ));
        }
    }
    Ok(())
}

const MOST_CAPTION_LINE_CHARACTERS: usize = 32;

const CAPTION_LIMITS: [CueRule; 2] = [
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
                "a closed caption line in {file} at {at} is longer than \
                 {MOST_CAPTION_LINE_CHARACTERS} characters, the most a caption line can have: \
                 break it in the file, or wrap a file given with --ccap with --subtitle-wrap \
                 {MOST_CAPTION_LINE_CHARACTERS}"
            )
        },
    },
    CueRule {
        offends: |context| context.cue.lines.len() > MOST_CUE_LINES,
        say: |file, at| {
            format!(
                "the closed caption in {file} at {at} has more than {MOST_CUE_LINES} lines once \
                 it is wrapped, and {MOST_CUE_LINES} is the most a caption can have: split it \
                 into two cues"
            )
        },
    },
];

fn check_caption_limits(path: &Path, fps: u32, wrap_cols: Option<usize>) -> Result<(), String> {
    use postkit::subtitle_formats::{
        load::{SubtitleInputKind, detect_subtitle_kind, load_styled_cues},
        wrap::wrap_styled,
    };

    let cues = if detect_subtitle_kind(path)? == SubtitleInputKind::DcpXml {
        crate::subtitle_extract::read_subtitle_asset(path)?
            .iter()
            .map(|cue| HintCue {
                start_ms: cue.start_ms,
                end_ms: cue.end_ms,
                lines: crate::hints::cue_lines(&cue.text),
            })
            .collect()
    } else {
        load_styled_cues(path, f64::from(fps))?
            .cues
            .iter()
            .map(|cue| match wrap_cols.filter(|columns| *columns > 0) {
                Some(columns) => crate::hints::hint_cue(&wrap_styled(cue, columns)),
                None => crate::hints::hint_cue(cue),
            })
            .collect()
    };
    let file = SubtitleCues {
        file: crate::hints::short_name(path),
        cues,
    };
    CAPTION_LIMITS
        .iter()
        .find_map(|limit| first_offence(std::slice::from_ref(&file), f64::from(fps), limit))
        .map_or(Ok(()), |offence| Err(offence.text))
}

fn check_supplied_xml_fits_the_picture(plan: &CreatePlan, path: &Path) -> Result<(), String> {
    use postkit::subtitle_formats::load::{SubtitleInputKind, detect_subtitle_kind};

    if detect_subtitle_kind(path)? != SubtitleInputKind::DcpXml {
        return Ok(());
    }
    let Some(picture_frames) = planned_picture_frames(plan) else {
        return Ok(());
    };
    let xml = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let last_cue_end = postkit::subtitle_retime::subtitle_end_frame(&xml, f64::from(plan.fps));
    match last_cue_end.map(u64::from) {
        Some(end) if end > picture_frames => Err(format!(
            "{} has a cue ending at frame {end}, past the picture's {picture_frames} frames",
            path.display()
        )),
        _ => Ok(()),
    }
}

fn check_additional_subtitle_languages(plan: &CreatePlan) -> Result<(), String> {
    let has_subtitle_track = plan.subtitle.is_some()
        || plan
            .timeline
            .as_ref()
            .is_some_and(crate::timeline_build::carries_subtitle);
    if plan.additional_subtitle_languages.is_empty() || has_subtitle_track {
        return Ok(());
    }
    Err("additional subtitle languages need a subtitle track".into())
}

fn check_resume(plan: &CreatePlan) -> Result<(), String> {
    if !plan.resume {
        return Ok(());
    }
    let Some(source) = plan.source.as_ref().filter(|_| plan.video_file().is_some()) else {
        return Ok(());
    };
    let Some(planned) = plan_picture(plan)? else {
        return Ok(());
    };
    let source_frames = u64::from(source.total_frames);
    let encode_state = crate::encode_qol::EncodeState {
        source: plan.picture.to_string_lossy().to_string(),
        total_frames: video_encode_window(plan, source_frames)
            .map_or(source_frames, |window| window.frame_count),
        fps: plan.fps,
        width: planned.raster.0,
        height: planned.raster.1,
        bitrate_mbps: plan.video_bit_rate_mbps,
    };
    encode_state.check_resumable(&plan.output).map(|_| ())
}

fn check_atmos_sync_sound(plan: &CreatePlan) -> Result<(), String> {
    let sample_rate = match plan.packaged_wav() {
        Some(wav) => read_wav_spec(wav)?.sample_rate,
        None => crate::audio_fallback::SAMPLE_RATE,
    };
    postkit::atmos_sync::check_atmos_sync_sound(
        plan.fps,
        sample_rate,
        crate::atmos_track::atmos_sound_channels(plan.audio_channels),
    )
}

/// The Atmos essence has to be there before the picture is encoded around it.
pub fn check_atmos_path(atmos: &Path) -> Result<(), String> {
    if atmos.exists() {
        return Ok(());
    }
    Err(format!("Atmos input not found: {}", atmos.display()))
}

/// One Atmos input file is one frame, so an auxiliary track that does not cover
/// the picture would produce a broken DCP.
pub fn check_atmos_frame_count(atmos_frames: u64, picture_frames: u64) -> Result<(), String> {
    if atmos_frames == picture_frames {
        return Ok(());
    }
    Err(format!(
        "Atmos track is {atmos_frames} frames but the picture is {picture_frames}. The Atmos \
         track file or frame directory has to hold one frame per picture frame"
    ))
}

/// What the encode will produce for this job, or None when nothing here can
/// measure the source.
pub fn plan_picture(plan: &CreatePlan) -> Result<Option<PlannedPicture>, String> {
    if plan.is_picture_mxf() {
        return Ok(plan.source.as_ref().map(|info| {
            let raster = (info.width, info.height);
            PlannedPicture {
                raster,
                content: raster,
            }
        }));
    }
    if plan.is_codestreams() {
        let Some(frame) = crate::reel::collect_frames(&plan.picture)
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        let raster = crate::pad::read_j2k_dimensions(&frame)?;
        return Ok(Some(PlannedPicture {
            raster,
            content: raster,
        }));
    }
    let Some(info) = plan.source.as_ref() else {
        return Ok(None);
    };
    let resolved = crate::source_picture::resolve_picture(
        &plan.picture_options,
        &plan.picture,
        info.raster(),
        &plan.geometry,
        crate::source_picture::is_image_sequence_directory(&plan.picture),
    )?;
    Ok(Some(PlannedPicture {
        raster: (resolved.encode_width, resolved.encode_height),
        content: (resolved.plan.visible_width, resolved.plan.visible_height),
    }))
}

/// How many frames the packaged picture will carry, or None when nothing here
/// can count them.
pub fn planned_picture_frames(plan: &CreatePlan) -> Option<u64> {
    if let Some(timeline) = &plan.timeline {
        return Some(timeline.total_frames() + plan.pad_head_frames + plan.pad_tail_frames);
    }
    let source_frames = source_frame_count(plan)?;
    Some(
        source_frames
            .saturating_sub(plan.trim_start_frames)
            .saturating_sub(plan.trim_end_frames)
            + plan.pad_head_frames
            + plan.pad_tail_frames,
    )
}

pub(crate) fn read_wav_spec(path: &Path) -> Result<hound::WavSpec, String> {
    postkit::wav_io::WavLayout::read(path)
        .map(|layout| layout.spec)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additional_subtitle_languages_need_a_subtitle_track() {
        let without_track = CreatePlan {
            additional_subtitle_languages: vec!["nl".into()],
            ..CreatePlan::default()
        };
        let refusal = check_additional_subtitle_languages(&without_track).unwrap_err();
        assert!(refusal.contains("need a subtitle track"), "{refusal}");

        let with_track = CreatePlan {
            subtitle: Some(PathBuf::from("subs.srt")),
            ..without_track
        };
        assert!(check_additional_subtitle_languages(&with_track).is_ok());
    }

    fn plan_with_picture(picture: PathBuf) -> CreatePlan {
        CreatePlan {
            picture,
            picture_kind: PictureKind::Codestreams,
            ..Default::default()
        }
    }

    fn only_refusal(plan: &CreatePlan) -> String {
        let refusals = check_before_encode(plan).unwrap_err();
        assert_eq!(refusals.len(), 1, "{refusals:?}");
        refusals[0].clone()
    }

    /// A codestream carrying nothing but the SIZ marker the raster is read from.
    fn write_codestream(path: &Path, width: u32, height: u32) {
        let mut siz: Vec<u8> = Vec::new();
        siz.extend_from_slice(&3u16.to_be_bytes());
        for value in [width, height, 0, 0, width, height, 0, 0] {
            siz.extend_from_slice(&value.to_be_bytes());
        }
        siz.extend_from_slice(&3u16.to_be_bytes());
        siz.extend_from_slice(&[11, 1, 1, 11, 1, 1, 11, 1, 1]);

        let mut codestream: Vec<u8> = vec![0xff, 0x4f, 0xff, 0x51];
        codestream.extend_from_slice(&((siz.len() + 2) as u16).to_be_bytes());
        codestream.extend_from_slice(&siz);
        codestream.extend_from_slice(&[0xff, 0xd9]);
        std::fs::write(path, codestream).unwrap();
    }

    fn write_codestreams(dir: &Path, count: u32, width: u32, height: u32) {
        std::fs::create_dir_all(dir).unwrap();
        for frame in 0..count {
            write_codestream(&dir.join(format!("frame_{frame:08}.j2c")), width, height);
        }
    }

    const PICTURE_MXF_FRAMES: usize = 4;
    const PICTURE_MXF_FPS: u32 = 24;
    const PICTURE_MXF_SIZE: u32 = 64;

    fn write_picture_mxf(dir: &Path, fps_num: u32, fps_den: u32) -> PathBuf {
        let codestream = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../extern/postkit/tests/fixtures/cinema2k_64x64.j2c"),
        )
        .unwrap();
        let input_files = (0..PICTURE_MXF_FRAMES)
            .map(|frame| {
                let path = dir.join(format!("frame_{frame}.j2c"));
                std::fs::write(&path, &codestream).unwrap();
                path
            })
            .collect();
        let mxf = dir.join("picture.mxf");
        let track = postkit::mxf_wrap::mxf_wrap(&postkit::mxf_wrap::MxfWrapOptions {
            input_files,
            output: mxf.clone(),
            essence_type: postkit::mxf_wrap::EssenceType::J2k,
            standard: postkit::mxf_wrap::MxfStandard::AsDcp,
            fps_num,
            fps_den,
            partition_size: 0,
            encryption: None,
            mca_config: None,
            resource_ids: Vec::new(),
            hdr: None,
            asset_uuid: None,
            timed_text_duration_frames: None,
        });
        assert!(track.success, "wrap failed: {}", track.error);
        mxf
    }

    fn picture_mxf_plan(mxf: PathBuf) -> CreatePlan {
        CreatePlan {
            source: crate::probe::probe_video(&mxf),
            fps: PICTURE_MXF_FPS,
            ..plan_with_picture(mxf)
        }
    }

    #[test]
    fn a_59_94_source_refused_at_60_fps_names_its_own_rate() {
        let plan = CreatePlan {
            picture_kind: PictureKind::Video,
            source: Some(postkit::probe::VideoInfo {
                codec_name: "h264".to_string(),
                width: 3840,
                height: 2160,
                fps_num: 60_000,
                fps_den: 1_001,
                has_audio: false,
                total_frames: 120,
                pix_fmt: "yuv420p".to_string(),
                color_space: "bt709".to_string(),
                color_range: "tv".to_string(),
                color_transfer: "bt709".to_string(),
                color_primaries: "bt709".to_string(),
                bit_rate: None,
                pixel_aspect: postkit::picture_processing::PixelAspect::SQUARE,
            }),
            fps: 60,
            ..Default::default()
        };
        let four_k = CreatePlan {
            four_k: true,
            ..plan.clone()
        };
        let interop = CreatePlan {
            standard: Standard::Interop,
            ..plan.clone()
        };
        for refused in [four_k, interop] {
            let refusal = check_fps_resolution(&refused).unwrap_err();
            assert!(
                refusal.contains("60 fps") && refusal.contains("59.940 fps source"),
                "{refusal}"
            );
        }
        assert_eq!(check_fps_resolution(&plan), Ok(()));
    }

    #[test]
    fn a_picture_mxf_is_planned_at_the_raster_and_length_its_probe_reads() {
        let dir = tempfile::tempdir().unwrap();
        let plan = picture_mxf_plan(write_picture_mxf(dir.path(), PICTURE_MXF_FPS, 1));

        let planned = plan_picture(&plan)
            .unwrap()
            .expect("the probe reads the raster");
        let expected = (PICTURE_MXF_SIZE, PICTURE_MXF_SIZE);
        assert_eq!(planned.raster, expected);
        assert_eq!(planned.content, expected);
        assert_eq!(
            planned_picture_frames(&plan),
            Some(PICTURE_MXF_FRAMES as u64)
        );
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn a_job_rate_other_than_the_picture_mxf_edit_rate_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mxf = write_picture_mxf(dir.path(), PICTURE_MXF_FPS, 1);
        let plan = CreatePlan {
            fps: 25,
            ..picture_mxf_plan(mxf.clone())
        };

        assert_eq!(
            only_refusal(&plan),
            format!("{} runs at 24 fps, the job asks for 25 fps", mxf.display())
        );
    }

    #[test]
    fn a_fractional_picture_mxf_edit_rate_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mxf = write_picture_mxf(dir.path(), 24_000, 1_001);

        let error = only_refusal(&picture_mxf_plan(mxf));
        assert!(error.contains("runs at 24000/1001 fps"), "{error}");
    }

    fn write_wav(path: &Path, channels: u16, sample_rate: u32) {
        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for _ in 0..(sample_rate as usize * channels as usize) {
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();
    }

    /// A container the encoded frames cannot hold has to be refused before the
    /// encode, not by the CPL writer after it.
    #[test]
    fn a_container_larger_than_the_encode_raster_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 1, 1920, 1080);

        let mut plan = plan_with_picture(codestreams);
        plan.geometry.container = Some((2048, 858));
        let error = only_refusal(&plan);
        assert!(
            error.contains("2048x858 is larger than the 1920x1080"),
            "{error}"
        );

        plan.geometry.container = Some((1920, 1080));
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn a_marker_spec_that_does_not_parse_is_refused_before_the_encode() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 1, 2048, 1080);
        let mut plan = plan_with_picture(codestreams);

        plan.markers = vec!["BOGUS=1".into()];
        let error = only_refusal(&plan);
        assert!(error.contains("unknown marker label 'BOGUS'"), "{error}");

        plan.markers = vec!["FFEC=abc".into()];
        let error = only_refusal(&plan);
        assert!(error.contains("invalid frame 'abc'"), "{error}");

        plan.markers = vec!["FFEC=00:00:00:00".into()];
        assert_eq!(check_markers(&plan), Ok(()));
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn a_marker_at_or_past_the_planned_picture_length_is_refused_before_the_encode() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 3, 2048, 1080);
        let mut plan = plan_with_picture(codestreams);
        plan.pad_tail_frames = 2;

        plan.markers = vec!["LFOC=4".into()];
        assert_eq!(check_before_encode(&plan), Ok(()));

        plan.markers = vec!["LFOC=5".into()];
        let error = only_refusal(&plan);
        assert!(
            error.contains(
                "marker LFOC at frame 5 is at or past the picture's 5 frames, the last frame is 4"
            ),
            "{error}"
        );

        let unknown_length = CreatePlan {
            picture_kind: PictureKind::Video,
            markers: vec!["FFEC=00:58:12:03".into()],
            ..Default::default()
        };
        assert_eq!(check_markers(&unknown_length), Ok(()));
    }

    #[test]
    fn supplied_xml_with_a_cue_past_the_picture_is_refused_before_the_encode() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 48, 2048, 1080);
        let xml = dir.path().join("subs.xml");
        let write_cue_ending_at = |time_out: &str| {
            std::fs::write(
                &xml,
                format!(
                    "<dcst:SubtitleReel xmlns:dcst=\"http://www.smpte-ra.org/schemas/428-7/2010/DCST\">\
                     <dcst:Id>urn:uuid:8b3c1c0e-6f0f-4a53-9d0a-0c7d4a7c2f11</dcst:Id>\
                     <dcst:TimeCodeRate>24</dcst:TimeCodeRate><dcst:SubtitleList><dcst:Font>\
                     <dcst:Subtitle TimeIn=\"00:00:00:12\" TimeOut=\"{time_out}\">\
                     <dcst:Text>Line</dcst:Text></dcst:Subtitle></dcst:Font>\
                     </dcst:SubtitleList></dcst:SubtitleReel>"
                ),
            )
            .unwrap();
        };
        let mut plan = plan_with_picture(codestreams);
        plan.subtitle = Some(xml.clone());

        write_cue_ending_at("00:00:02:00");
        assert_eq!(check_timed_text(&plan), Ok(()));

        write_cue_ending_at("00:00:02:01");
        let error = check_timed_text(&plan).unwrap_err();
        assert!(
            error.contains("a cue ending at frame 49, past the picture's 48 frames"),
            "{error}"
        );
    }

    /// Filling only adds silence, so a source the packaged count cannot hold is
    /// refused at plan time, not an encode later.
    #[test]
    fn a_source_wider_than_the_packaged_channel_count_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 1, 2048, 1080);
        let wav = dir.path().join("sound.wav");
        write_wav(&wav, 8, 48_000);

        let mut plan = plan_with_picture(codestreams);
        plan.audio = Some(wav);
        plan.audio_channels = Some(6);
        let error = only_refusal(&plan);
        assert!(error.contains('8') && error.contains('6'), "{error}");
        assert!(error.contains("--audio-map"), "{error}");

        plan.audio_channels = Some(16);
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    /// The upmix widens the content to 5.1 before the fill, so the count the
    /// check measures is what the upmix leaves, not what the file carries.
    #[test]
    fn the_upmix_widens_the_content_the_packaged_count_is_measured_against() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 1, 2048, 1080);
        let wav = dir.path().join("sound.wav");
        write_wav(&wav, 2, 48_000);

        let mut plan = plan_with_picture(codestreams);
        plan.audio = Some(wav);
        plan.upmix = true;
        assert_eq!(content_channels(&plan), Some(6));
        plan.audio_channels = Some(2);
        assert!(check_before_encode(&plan).is_err());
    }

    #[test]
    fn an_audio_sample_rate_that_is_not_whole_frames_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("sound.wav");
        write_wav(&wav, 2, 44_100);

        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.audio = Some(wav.clone());
        let error = only_refusal(&plan);
        assert!(error.contains("44100 Hz"), "{error}");

        write_wav(&wav, 2, 48_000);
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn an_atmos_path_that_is_not_there_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.atmos = Some(dir.path().join("atmos"));

        let error = only_refusal(&plan);
        assert!(error.contains("Atmos input not found"), "{error}");
    }

    #[test]
    fn an_atmos_job_whose_sound_cannot_carry_the_sync_signal_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 2, 1920, 1080);
        let atmos = dir.path().join("atmos");
        std::fs::create_dir_all(&atmos).unwrap();
        for frame in 0..2 {
            std::fs::write(atmos.join(format!("atmos_{frame}.bin")), b"frame").unwrap();
        }
        let wav = dir.path().join("sound.wav");
        write_wav(&wav, 2, 48_000);
        let mut plan = plan_with_picture(codestreams);
        plan.atmos = Some(atmos);
        plan.audio = Some(wav.clone());
        assert_eq!(check_before_encode(&plan), Ok(()));

        plan.audio_channels = Some(8);
        let error = only_refusal(&plan);
        assert!(error.contains("channel 14"), "{error}");

        plan.audio_channels = None;
        write_wav(&wav, 2, 96_000);
        let error = only_refusal(&plan);
        assert!(error.contains("96000 Hz"), "{error}");
    }

    #[test]
    fn an_atmos_track_shorter_than_the_picture_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 3, 1920, 1080);
        let atmos = dir.path().join("atmos");
        std::fs::create_dir_all(&atmos).unwrap();
        for frame in 0..2 {
            std::fs::write(atmos.join(format!("atmos_{frame}.bin")), b"frame").unwrap();
        }

        let mut plan = plan_with_picture(codestreams);
        plan.atmos = Some(atmos.clone());
        let error = only_refusal(&plan);
        assert!(error.contains("2 frames but the picture is 3"), "{error}");

        std::fs::write(atmos.join("atmos_2.bin"), b"frame").unwrap();
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    fn write_atmos_track_file(
        dir: &Path,
        frames: usize,
        fps: u32,
        encryption: Option<postkit::mxf_wrap::MxfEncryption>,
    ) -> PathBuf {
        let frame_files: Vec<PathBuf> = (0..frames)
            .map(|frame| {
                let path = dir.join(format!("atmos_{frame}.bin"));
                // asdcplib aborts encrypting a frame shorter than one AES block
                std::fs::write(&path, [0u8; 64]).unwrap();
                path
            })
            .collect();
        let track_file = dir.join(format!("atmos_{frames}_frames_at_{fps}.mxf"));
        crate::mxf_wrap::wrap_mxf_files(
            frame_files,
            &track_file,
            crate::mxf_wrap::MxfType::Atmos,
            fps,
            encryption,
            None,
            None,
        )
        .unwrap();
        track_file
    }

    #[test]
    fn an_atmos_track_file_is_measured_against_the_picture_and_can_be_split() {
        let dir = tempfile::tempdir().unwrap();
        let codestreams = dir.path().join("j2k");
        write_codestreams(&codestreams, 3, 1920, 1080);

        let mut plan = plan_with_picture(codestreams);
        plan.atmos = Some(write_atmos_track_file(dir.path(), 2, 24, None));
        let error = only_refusal(&plan);
        assert!(error.contains("2 frames but the picture is 3"), "{error}");

        plan.atmos = Some(write_atmos_track_file(dir.path(), 3, 24, None));
        plan.reel_length_minutes = 20;
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn an_atmos_track_file_at_another_edit_rate_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.atmos = Some(write_atmos_track_file(dir.path(), 3, 25, None));

        let error = only_refusal(&plan);
        assert!(error.contains("25/1") && error.contains("24/1"), "{error}");
    }

    #[test]
    fn an_encrypted_atmos_track_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan_with_picture(dir.path().join("j2k"));
        let encryption = postkit::mxf_wrap::MxfEncryption {
            content_key: [7; 16],
            key_id: [9; 16],
        };
        plan.atmos = Some(write_atmos_track_file(dir.path(), 3, 24, Some(encryption)));

        let error = only_refusal(&plan);
        assert!(error.contains("decrypt it first"), "{error}");
    }

    #[test]
    fn a_subtitle_the_packager_cannot_read_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let subtitle = dir.path().join("subs.srt");
        std::fs::write(&subtitle, "this is not a cue list").unwrap();

        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.subtitle = Some(subtitle.clone());
        assert!(check_before_encode(&plan).is_err());

        std::fs::write(&subtitle, "1\n00:00:05,000 --> 00:00:07,000\nhello\n").unwrap();
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn a_caption_file_in_a_format_with_no_reader_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let ccap = dir.path().join("captions.txt");
        std::fs::write(&ccap, "hello").unwrap();

        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.ccap = Some(ccap);
        let error = only_refusal(&plan);
        assert!(error.contains("unsupported subtitle format"), "{error}");
    }

    #[test]
    fn an_audio_map_that_does_not_parse_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("sound.wav");
        write_wav(&wav, 2, 48_000);

        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.audio = Some(wav);
        plan.audio_map = Some("1:L,2".to_string());
        assert!(check_before_encode(&plan).is_err());

        plan.audio_map = Some("1:L,2:R".to_string());
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn a_split_composition_carrying_a_track_the_packer_drops_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.right_eye = Some(dir.path().join("right.mov"));

        assert_eq!(check_before_encode(&plan), Ok(()));

        plan.reel_length_minutes = 20;
        let error = only_refusal(&plan);
        assert!(
            error.contains("not supported with reel splitting"),
            "{error}"
        );
    }

    #[test]
    fn a_supplied_xml_in_a_split_film_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let xml = dir.path().join("captions.xml");
        std::fs::write(
            &xml,
            "<dcst:SubtitleReel xmlns:dcst=\"http://www.smpte-ra.org/schemas/428-7/2010/DCST\">\
             <dcst:SubtitleList/></dcst:SubtitleReel>",
        )
        .unwrap();
        let srt = dir.path().join("captions.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nfirst line\n\n").unwrap();

        for (subtitle, ccap) in [(Some(xml.clone()), None), (None, Some(xml.clone()))] {
            let mut plan = plan_with_picture(dir.path().join("j2k"));
            plan.subtitle = subtitle;
            plan.ccap = ccap;
            plan.reel_length_minutes = 20;
            let error = check_supplied_xml_is_not_split(&plan).unwrap_err();
            assert!(error.contains("split across reels"), "{error}");

            plan.reel_length_minutes = 0;
            assert_eq!(check_supplied_xml_is_not_split(&plan), Ok(()));
        }

        const VERSION_MINUTES: u64 = 15;
        let mut plan = plan_with_picture(dir.path().join("still.tif"));
        plan.picture_kind = PictureKind::Still;
        plan.still_frames = VERSION_MINUTES * 60 * u64::from(plan.fps);
        plan.version_ccaps = vec![xml];
        for (reel_length_minutes, fits) in [(20, true), (10, false)] {
            plan.reel_length_minutes = reel_length_minutes;
            assert_eq!(check_supplied_xml_is_not_split(&plan).is_ok(), fits);
        }

        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.ccap = Some(srt);
        plan.reel_split_frames = vec![24];
        assert_eq!(check_before_encode(&plan), Ok(()));
    }

    #[test]
    fn every_refusal_is_returned_in_check_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan_with_picture(dir.path().join("j2k"));
        plan.encrypt = true;
        plan.atmos = Some(dir.path().join("atmos"));
        plan.hdr_dci = true;
        plan.right_eye = Some(dir.path().join("right.mov"));

        let refusals = check_before_encode(&plan).unwrap_err();
        assert_eq!(refusals.len(), 3, "{refusals:?}");
        assert!(refusals[0].contains("stereoscopic (3D)"), "{refusals:?}");
        assert!(refusals[1].contains("signed CPL and PKL"), "{refusals:?}");
        assert!(
            refusals[2].contains("Atmos input not found"),
            "{refusals:?}"
        );
    }

    #[test]
    fn a_caption_past_the_line_limits_is_refused_unless_the_wrap_fixes_it() {
        let dir = tempfile::tempdir().unwrap();
        let captions = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("1\n00:00:01,000 --> 00:00:03,000\n{text}\n")).unwrap();
            path
        };
        let mut plan = plan_with_picture(dir.path().join("j2k"));

        plan.ccap = Some(captions("fits.srt", &"x".repeat(32)));
        assert_eq!(check_before_encode(&plan), Ok(()));

        let long = captions(
            "long.srt",
            "This caption line is much longer than 32 characters",
        );
        plan.ccap = Some(long.clone());
        let error = only_refusal(&plan);
        assert!(
            error.contains("long.srt at 00:00:01") && error.contains("--subtitle-wrap 32"),
            "{error}"
        );
        plan.subtitle_options.wrap_cols = Some(32);
        assert_eq!(check_before_encode(&plan), Ok(()));

        plan.ccap = Some(captions("wraps_to_four.srt", &"word ".repeat(22)));
        let error = only_refusal(&plan);
        assert!(error.contains("more than 3 lines"), "{error}");

        plan.ccap = None;
        plan.version_ccaps = vec![long];
        let error = only_refusal(&plan);
        assert!(
            error.contains("long.srt"),
            "the wrap is not applied to versions: {error}"
        );
    }

    #[test]
    fn captions_over_the_size_limit_are_refused_until_the_film_is_split() {
        const CAPTIONS: usize = 1500;
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("many.srt");
        let time = |second: usize| {
            format!(
                "{:02}:{:02}:{:02},000",
                second / 3600,
                second / 60 % 60,
                second % 60
            )
        };
        let text: String = (0..CAPTIONS)
            .map(|index| {
                format!(
                    "{}\n{} --> {}\nthis line has thirty characters\nand so does this one below it\n\n",
                    index + 1,
                    time(index * 2),
                    time(index * 2 + 1)
                )
            })
            .collect();
        std::fs::write(&srt, text).unwrap();

        let still = dir.path().join("still.tif");
        let mut plan = plan_with_picture(still);
        plan.picture_kind = PictureKind::Still;
        plan.still_frames = CAPTIONS as u64 * 2 * u64::from(plan.fps);
        plan.ccap = Some(srt);
        let error = check_timed_text(&plan).unwrap_err();
        assert!(
            error.contains("many.srt in reel 1") && error.contains("--reel-length"),
            "{error}"
        );

        plan.reel_length_minutes = 20;
        assert_eq!(check_timed_text(&plan), Ok(()));

        let xml = dir.path().join("supplied.xml");
        let header =
            "<dcst:SubtitleReel xmlns:dcst=\"http://www.smpte-ra.org/schemas/428-7/2014/DCST\">";
        std::fs::write(
            &xml,
            format!(
                "{header}{}</dcst:SubtitleReel>",
                " ".repeat(MOST_CAPTION_XML_BYTES)
            ),
        )
        .unwrap();
        let options = crate::subtitle::SubtitleOptions::default().for_closed_caption();
        let error = check_caption_size(&plan, &xml, &options).unwrap_err();
        assert!(error.contains("supplied.xml"), "{error}");
    }

    #[test]
    fn a_supplied_caption_xml_is_held_to_the_line_limits() {
        let dir = tempfile::tempdir().unwrap();
        let xml = dir.path().join("captions.xml");
        std::fs::write(
            &xml,
            format!(
                "<dcst:SubtitleReel xmlns:dcst=\"http://www.smpte-ra.org/schemas/428-7/2014/DCST\">\
                 <dcst:TimeCodeRate>24</dcst:TimeCodeRate><dcst:SubtitleList><dcst:Font>\
                 <dcst:Subtitle TimeIn=\"00:00:00:00\" TimeOut=\"00:00:00:01\">\
                 <dcst:Text>{}</dcst:Text></dcst:Subtitle>\
                 </dcst:Font></dcst:SubtitleList></dcst:SubtitleReel>",
                "x".repeat(33)
            ),
        )
        .unwrap();
        let error = check_caption_limits(&xml, 24, None).unwrap_err();
        assert!(error.contains("captions.xml"), "{error}");
    }

    #[test]
    fn an_escaped_apostrophe_is_one_character_of_a_caption_line() {
        let dir = tempfile::tempdir().unwrap();
        let xml = dir.path().join("captions.xml");
        for (letters, fits) in [(31, true), (32, false)] {
            for apostrophe in ["'", "&apos;", "&#39;", "&#x27;"] {
                std::fs::write(
                    &xml,
                    format!(
                        "<SubtitleReel><TimeCodeRate>24</TimeCodeRate><SubtitleList><Font>\
                         <Subtitle TimeIn=\"00:00:00:00\" TimeOut=\"00:00:00:01\">\
                         <Text>{apostrophe}{}</Text></Subtitle></Font></SubtitleList></SubtitleReel>",
                        "x".repeat(letters)
                    ),
                )
                .unwrap();
                assert_eq!(
                    check_caption_limits(&xml, 24, None).is_ok(),
                    fits,
                    "{apostrophe} and {letters} letters"
                );
            }
        }
    }

    /// A caption track is timed text the package carries, so burning that same
    /// file in is the conflict a packaged subtitle is refused for.
    #[test]
    fn a_burn_file_that_is_also_the_caption_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let cues = dir.path().join("cues.srt");
        std::fs::write(&cues, "1\n00:00:00,000 --> 00:00:01,000\nfirst line\n\n").unwrap();

        let mut plan = plan_with_picture(dir.path().join("movie.mov"));
        plan.picture_kind = PictureKind::Video;
        plan.burn_subtitle = Some(cues.clone());
        plan.ccap = Some(cues);

        let error = check_burn(&plan).unwrap_err();
        assert!(error.contains("pick one"), "{error}");

        plan.ccap = Some(dir.path().join("captions.srt"));
        assert_eq!(check_burn(&plan), Ok(()));
    }
}
