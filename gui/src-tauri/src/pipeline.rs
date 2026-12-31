use postkit::loudness::SoundMeasurementProgress;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Default encode target in Mbit/s. Under DCI's 250 on purpose: rate allocation
/// lands a frame either side of the target, so 250 fails the peak bitrate check.
const DEFAULT_BANDWIDTH_MBPS: u32 = 230;

/// Panel frame rate keys and the CPL edit rate numerator each stands for. Every
/// rate the panel offers is integer, so the denominator is always 1.
const FRAME_RATE_DENOMINATOR: u32 = 1;
const DEFAULT_FRAME_RATE: (&str, u32) = ("24", 24);
const AUTO_FRAME_RATE: &str = "auto";

const DEFAULT_STANDARD: &str = "smpte";
const DEFAULT_RESOLUTION: &str = "auto";
const DEFAULT_COLOUR: &str = "xyz";
const DEFAULT_CONTENT_KIND: &str = "feature";
const DEFAULT_CHANNELS: &str = "5.1";
const DEFAULT_LANGUAGE: &str = "en";

// ─── Progress / Events ─────────────────────────────────────────────────────

#[derive(Clone, Serialize)]
pub struct PipelineProgress {
    pub job_id: u64,
    pub stage: String,
    pub message: String,
    pub frame: u64,
    pub total_frames: u64,
    pub fps: f64,
    pub elapsed_secs: f64,
    pub percent: Option<f64>,
}

// ─── ISDCF naming ──────────────────────────────────────────────────────────

/// One certification rating as the panel collects it.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct RatingInput {
    pub agency: String,
    pub label: String,
}

/// The naming fieldset plus the ISDCF naming setting. Every field is package
/// metadata in its own right, so it lands in the CPL whether or not the built
/// name replaces the title.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NamingMetadata {
    pub audio_language: Option<String>,
    pub studio: Option<String>,
    pub territory_type: Option<String>,
    /// Comma-separated, the way the panel's single field collects them.
    pub content_versions: Option<String>,
    pub ratings: Vec<RatingInput>,
    pub temp_version: bool,
    pub pre_release: bool,
    pub red_band: bool,
    pub two_d_version_of_three_d: bool,
    pub version_file: bool,
    pub isdcf_naming: bool,
}

/// Everything the ISDCF content title is built from, so the panel's preview and
/// the submitted job read the same facts.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IsdcfNameRequest {
    pub title: String,
    pub standard: Option<String>,
    pub resolution: Option<String>,
    pub framerate: Option<String>,
    pub content_kind: Option<String>,
    pub video_path: Option<String>,
    pub audio_path: Option<String>,
    pub audio_channel_files: Option<Vec<PathBuf>>,
    pub audio_map: Option<String>,
    pub upmix: Option<String>,
    pub subtitle: Option<String>,
    pub subtitle_language: Option<String>,
    #[serde(default)]
    pub additional_subtitle_languages: String,
    pub burn_subtitle: Option<String>,
    pub subtitles_burnt_in: bool,
    pub ccap: Option<String>,
    pub ccap_language: Option<String>,
    pub right_eye: Option<String>,
    pub atmos: Option<String>,
    pub facility: Option<String>,
    pub composition_metadata: CompositionMetadataFields,
    pub naming: NamingMetadata,
    pub source_width: Option<u32>,
    pub source_height: Option<u32>,
    pub source_pixel_aspect: Option<String>,
    pub source_fps: Option<String>,
    pub crop_left: Option<u32>,
    pub crop_right: Option<u32>,
    pub crop_top: Option<u32>,
    pub crop_bottom: Option<u32>,
    pub rotate: Option<String>,
    // the sound of a job that builds as a timeline is its clips' sound
    pub timeline: Option<postkit::timeline::Timeline>,
    #[serde(skip)]
    pub picture_raster: Option<(u32, u32)>,
}

const CONTENT_VERSION_SEPARATOR: char = ',';

fn standard_of(standard: &str) -> dcpwizard_core::Standard {
    match standard {
        "interop" => dcpwizard_core::Standard::Interop,
        _ => dcpwizard_core::Standard::Smpte,
    }
}

fn resolution_of(resolution: &str) -> dcpwizard_core::Resolution {
    if resolution.contains("4k") {
        dcpwizard_core::Resolution::FourK
    } else {
        dcpwizard_core::Resolution::TwoK
    }
}

fn request_picture_raster(request: &IsdcfNameRequest) -> Result<Option<(u32, u32)>, String> {
    if request.resolution.as_deref() != Some("auto") {
        return Ok(None);
    }
    let (Some(width), Some(height)) = (request.source_width, request.source_height) else {
        return Ok(None);
    };
    let options = dcpwizard_core::source_picture::SourcePictureOptions {
        crop: postkit::picture_processing::Crop {
            left: request.crop_left.unwrap_or(0),
            right: request.crop_right.unwrap_or(0),
            top: request.crop_top.unwrap_or(0),
            bottom: request.crop_bottom.unwrap_or(0),
        },
        rotation: postkit::picture_processing::parse_rotation(
            request.rotate.as_deref().unwrap_or_default(),
        )?,
        ..Default::default()
    };
    let resolved = dcpwizard_core::source_picture::resolve_picture(
        &options,
        Path::new("source"),
        postkit::picture_processing::SourceRaster {
            width,
            height,
            pixel_aspect: request.source_pixel_aspect.as_deref().map_or(
                postkit::picture_processing::PixelAspect::SQUARE,
                postkit::probe::parse_pixel_aspect,
            ),
        },
        &dcpwizard_core::source_picture::EncodeGeometry::default(),
        false,
    )?;
    Ok(Some((resolved.encode_width, resolved.encode_height)))
}

fn content_type_of(content_kind: &str) -> dcpwizard_core::ContentType {
    match content_kind {
        "trailer" => dcpwizard_core::ContentType::Trailer,
        "test" => dcpwizard_core::ContentType::Test,
        "short" => dcpwizard_core::ContentType::Short,
        "advertisement" => dcpwizard_core::ContentType::Advertisement,
        "episode" => dcpwizard_core::ContentType::Episode,
        _ => dcpwizard_core::ContentType::Feature,
    }
}

fn content_versions_of(spec: Option<&str>) -> Vec<String> {
    spec.unwrap_or_default()
        .split(CONTENT_VERSION_SEPARATOR)
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .map(str::to_string)
        .collect()
}

fn ratings_of(ratings: &[RatingInput]) -> Vec<dcpwizard_core::isdcf_name::Rating> {
    ratings
        .iter()
        .filter(|rating| !rating.agency.trim().is_empty() && !rating.label.trim().is_empty())
        .map(|rating| dcpwizard_core::isdcf_name::Rating {
            agency: rating.agency.trim().to_string(),
            label: rating.label.trim().to_string(),
        })
        .collect()
}

fn territory_type_of(
    territory_type: Option<&str>,
) -> Result<dcpwizard_core::isdcf_name::TerritoryType, String> {
    match territory_type.unwrap_or("specific") {
        "specific" => Ok(dcpwizard_core::isdcf_name::TerritoryType::Specific),
        "international-texted" => {
            Ok(dcpwizard_core::isdcf_name::TerritoryType::InternationalTexted)
        }
        "international-textless" => {
            Ok(dcpwizard_core::isdcf_name::TerritoryType::InternationalTextless)
        }
        other => Err(format!("Unknown territory type '{other}'")),
    }
}

fn package_title(
    request: &IsdcfNameRequest,
    composition: &CompositionMetadata,
    upmix: bool,
) -> Result<String, String> {
    if !request.naming.isdcf_naming {
        return Ok(request.title.clone());
    }
    let (config, options) = isdcf_naming_facts(request, composition)?;
    isdcf_naming(request, &config, &options, upmix).name()
}

fn isdcf_naming<'a>(
    request: &'a IsdcfNameRequest,
    config: &'a dcpwizard_core::dcp::DcpConfig,
    options: &'a dcpwizard_core::isdcf_title::IsdcfNamingOptions,
    upmix: bool,
) -> dcpwizard_core::isdcf_title::IsdcfNaming<'a> {
    dcpwizard_core::isdcf_title::IsdcfNaming {
        config,
        options,
        // prepare_audio routes channel files in place of the sound file
        sound: dcpwizard_core::isdcf_title::SoundtrackSource {
            audio: filled(&request.audio_path).map(Path::new),
            channel_files: request.audio_channel_files.as_deref(),
            picture_sound: match &request.timeline {
                Some(timeline) => Some(dcpwizard_core::isdcf_title::PictureSound::Timeline(
                    timeline,
                )),
                None => filled(&request.video_path).map(|video| {
                    dcpwizard_core::isdcf_title::PictureSound::Video(Path::new(video))
                }),
            },
            audio_map: filled(&request.audio_map),
            upmix,
            input_order: Default::default(),
            hi_channel: None,
            vi_channel: None,
        },
        burnt_in_subtitle: filled(&request.burn_subtitle).is_some() || request.subtitles_burnt_in,
    }
}

fn isdcf_naming_facts(
    request: &IsdcfNameRequest,
    composition: &CompositionMetadata,
) -> Result<
    (
        dcpwizard_core::dcp::DcpConfig,
        dcpwizard_core::isdcf_title::IsdcfNamingOptions,
    ),
    String,
> {
    let resolution = request.resolution.as_deref().unwrap_or(DEFAULT_RESOLUTION);
    let picture_raster = if resolution == "auto" {
        request.picture_raster.or(request_picture_raster(request)?)
    } else {
        None
    };
    let (container_width, container_height) =
        picture_raster.unwrap_or_else(|| container_of(resolution));
    let framerate = framerate_from_source(
        request
            .framerate
            .clone()
            .unwrap_or_else(|| DEFAULT_FRAME_RATE.0.into()),
        request
            .source_fps
            .as_deref()
            .and_then(postkit::timecode::parse_frame_rate),
    );
    let (frame_rate_num, frame_rate_den) = frame_rate_of(&framerate);
    let some_path = |value: &Option<String>| {
        value
            .as_deref()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    };

    let subtitle_language = request
        .subtitle_language
        .clone()
        .unwrap_or_else(|| DEFAULT_LANGUAGE.into());
    let config = dcpwizard_core::dcp::DcpConfig {
        title: request.title.clone(),
        standard: standard_of(request.standard.as_deref().unwrap_or(DEFAULT_STANDARD)),
        resolution: picture_raster
            .map(|(width, height)| dcpwizard_core::Resolution::for_raster(width, height))
            .unwrap_or_else(|| resolution_of(resolution)),
        content_type: content_type_of(
            request
                .content_kind
                .as_deref()
                .unwrap_or(DEFAULT_CONTENT_KIND),
        ),
        frame_rate_num,
        frame_rate_den,
        container_width,
        container_height,
        stereo_3d: some_path(&request.right_eye).is_some(),
        atmos_path: some_path(&request.atmos),
        subtitle_path: some_path(&request.subtitle),
        subtitle_language: subtitle_language.clone(),
        additional_subtitle_languages: dcpwizard_core::dcp::parse_additional_subtitle_languages(
            &request.additional_subtitle_languages,
            &subtitle_language,
        )?,
        ccap_path: some_path(&request.ccap),
        ccap_language: request
            .ccap_language
            .clone()
            .unwrap_or_else(|| DEFAULT_LANGUAGE.into()),
        version_number: composition.version_number,
        chain: composition.chain.clone(),
        // build_dcp_config falls back to the Settings code the same way
        facility: composition
            .facility
            .clone()
            .or_else(|| request.facility.clone().filter(|code| !code.is_empty())),
        luminance: composition.luminance.clone(),
        audio_language: request
            .naming
            .audio_language
            .clone()
            .filter(|tag| !tag.is_empty()),
        ratings: ratings_of(&request.naming.ratings),
        content_versions: content_versions_of(request.naming.content_versions.as_deref()),
        ..Default::default()
    };

    let options = dcpwizard_core::isdcf_title::IsdcfNamingOptions {
        studio: request
            .naming
            .studio
            .clone()
            .filter(|code| !code.is_empty()),
        temp_version: request.naming.temp_version,
        pre_release: request.naming.pre_release,
        red_band: request.naming.red_band,
        two_d_version_of_three_d: request.naming.two_d_version_of_three_d,
        territory_type: territory_type_of(request.naming.territory_type.as_deref())?,
        date: None,
        version_file: request.naming.version_file,
    };

    Ok((config, options))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageNamePreview {
    pub title: String,
    pub folder_name: String,
}

fn package_name_for(request: &IsdcfNameRequest) -> Result<PackageNamePreview, String> {
    let composition = composition_metadata_of(&request.composition_metadata)?;
    let upmix = parse_upmixer(request.upmix.as_deref())?.is_some();
    let title = package_title(request, &composition, upmix)?;
    Ok(PackageNamePreview {
        folder_name: dcpwizard_core::package_dir::package_folder_name(&title)?,
        title,
    })
}

#[tauri::command]
pub async fn package_name_preview(request: IsdcfNameRequest) -> Result<PackageNamePreview, String> {
    package_name_for(&request)
}

// ─── Job types ─────────────────────────────────────────────────────────────

#[derive(Clone, Serialize, Deserialize)]
pub struct JobConfig {
    pub(crate) id: u64,
    video_path: PathBuf,
    title: String,
    output_dir: PathBuf,
    audio_path: Option<String>,
    validate: bool,
    standard: String,
    resolution: String,
    framerate: String,
    bandwidth: u32,
    /// PSNR target in dB for the J2K encode, None when the encode allocates by
    /// compression ratio.
    #[serde(default)]
    quality_psnr: Option<f64>,
    colour: String,
    content_kind: String,
    encrypt: bool,
    key_out: Option<String>,
    // signer leaf certificate and its private key, empty when the panel names none
    signing_cert: Option<String>,
    signing_key: Option<String>,
    #[serde(default)]
    signing_chain: Vec<String>,
    channels: String,
    // right-eye video for a stereoscopic 3D DCP (main input is the left eye)
    right_eye: Option<String>,
    // dolby atmos / dcdata bitstream wrapped as a ST 429-18 aux track
    atmos: Option<String>,
    subtitle: Option<String>,
    subtitle_language: String,
    #[serde(default)]
    additional_subtitle_languages: Vec<String>,
    // subtitle file drawn into the picture during the encode. Registers no
    // timed-text track: burnt-in text is part of the image.
    burn_subtitle: Option<String>,
    burn_subtitle_font: Option<String>,
    #[serde(default)]
    subtitles_burnt_in: bool,
    // how the burnt-in text and the packaged track look
    burn_style: postkit::subtitle_raster::BurnStyleOverrides,
    subtitle_appearance: dcpwizard_core::subtitle::TimedTextAppearance,
    subtitle_halign: Option<String>,
    subtitle_valign: Option<String>,
    subtitle_vposition: Option<f64>,
    subtitle_zposition: Option<f64>,
    #[serde(default)]
    subtitle_rtl: dcpwizard_core::subtitle::RtlMode,
    subtitle_wrap: Option<usize>,
    subtitle_font: Option<String>,
    #[serde(default)]
    subtitle_no_subset: bool,
    ccap: Option<String>,
    ccap_language: String,
    // loudness normalize spec (leqm=<db> or lufs=<value>) applied to the audio
    loudness_target: Option<String>,
    true_peak_ceiling: Option<f64>,
    // mono channel WAVs (name_L.wav, name.Lfe.wav, ...) routed to one
    // interleaved WAV, replacing audio_path
    audio_channel_files: Option<Vec<PathBuf>>,
    audio_input_order: dcpwizard_core::mxf_wrap::AudioInputOrder,
    // how many channels the packaged sound track is filled to. None widens 5.1
    // to 16 and packages every other source at its own width
    audio_channels: Option<u32>,
    // sign-language video (ISDCF Doc 13) packed onto sound channel 15
    sign_language_video: Option<String>,
    sign_language_tag: Option<String>,
    pad_head: Option<String>,
    pad_tail: Option<String>,
    pad_color: Option<String>,
    // shift the sound against the picture, keeping the running time
    audio_delay_ms: i64,
    // head/tail trim of the source in frames, applied before any padding
    trim_start_frames: u64,
    trim_end_frames: u64,
    // how long a single-image input is held, in frames. Zero = not a still
    still_length_frames: u64,
    // crop, deinterlace, denoise, rotate, flip and container fill, applied to
    // the source while it decodes
    picture: dcpwizard_core::source_picture::SourcePictureOptions,
    // IN:LANE@GAIN mix matrix applied to the sound before anything else
    audio_map: Option<String>,
    // colour space the source carries, which decides the encoder transform
    source_colourspace: postkit::colour::ColourSpace,
    // stereo -> 5.1 upmix applied before loudness normalization
    upmix: Option<postkit::upmix::Upmixer>,
    reel_length_minutes: u32,
    // explicit reel boundaries in frames, from the panel's split timecodes
    reel_split_frames: Vec<u64>,
    split_chapters: bool,
    // one CPL per entry over shared essence; empty keeps the single-CPL path
    versions: Vec<dcpwizard_core::versions::VersionSpec>,
    // LABEL=timecode specs, empty for the default FFOC/LFOC pair
    #[serde(default)]
    markers: Vec<String>,
    // DCI HDR Addendum: stamp ST 2084 PQ / P3-D65 on the picture MXF
    hdr_dci: bool,
    // how the source reaches the encoder: display RGB, through an HDR-to-DCI
    // LUT, or already PQ. Nothing but display RGB gets the X'Y'Z' transform.
    source_colour: postkit::encode::SourceColour,
    // tone map an HDR source down to SDR with ffmpeg's generic transform
    allow_generic_hdr_tonemap: bool,
    // mastering facility for the composition metadata and the ISDCF name
    facility: Option<String>,
    // naming and metadata from the panel's fieldset
    naming: NamingMetadata,
    #[serde(default)]
    composition_metadata: CompositionMetadata,
    /// What ffprobe read from the source. The probe counts frames by decoding,
    /// so the check runs one and the build reads it back rather than paying twice.
    source: Option<postkit::probe::VideoInfo>,
    /// What the pre-build check found, carried through so the job log lists it
    /// without measuring the source a second time.
    hints: Vec<String>,
    /// Library items joined onto the build as reels before the feature's, in
    /// the order the panel put them in, and after it for the tail.
    head_items: Vec<dcpwizard_core::library::AttachedItem>,
    tail_items: Vec<dcpwizard_core::library::AttachedItem>,
    // gain and fades on the finished sound, in kept time after any trim
    #[serde(default)]
    audio_gain_db: Option<f64>,
    #[serde(default)]
    audio_fade_in_seconds: Option<f64>,
    #[serde(default)]
    audio_fade_out_seconds: Option<f64>,
    // fades on the picture, counted from the first kept frame
    #[serde(default)]
    video_fade_in_seconds: Option<f64>,
    #[serde(default)]
    video_fade_out_seconds: Option<f64>,
    // set for more than one clip only
    #[serde(default)]
    timeline: Option<postkit::timeline::Timeline>,
    #[serde(default)]
    ignore_source_sound: bool,
    #[serde(default)]
    timed_text_ignores_trim: bool,
}

impl JobConfig {
    fn audio_adjust(&self) -> postkit::audio_adjust::AudioAdjust {
        postkit::audio_adjust::AudioAdjust {
            gain_db: self.audio_gain_db,
            fade_in_seconds: self.audio_fade_in_seconds,
            fade_out_seconds: self.audio_fade_out_seconds,
        }
    }

    fn fades_picture(&self) -> bool {
        self.video_fade_in_seconds.is_some() || self.video_fade_out_seconds.is_some()
    }
}

// the output folder name hint reads the package folder from the plan
fn apply_package_name_to_job_and_plan(
    job: &mut JobConfig,
    plan: &mut dcpwizard_core::preflight::CreatePlan,
    picture_raster: Option<(u32, u32)>,
) -> Result<(), String> {
    apply_package_name_to_job(job, picture_raster)?;
    plan.output = job.output_dir.clone();
    Ok(())
}

// the panel sends the folder the package goes in, not the package folder
fn apply_package_name_to_job(
    job: &mut JobConfig,
    picture_raster: Option<(u32, u32)>,
) -> Result<(), String> {
    let request = IsdcfNameRequest {
        title: job.title.clone(),
        standard: Some(job.standard.clone()),
        resolution: Some(job.resolution.clone()),
        framerate: Some(job.framerate.clone()),
        content_kind: Some(job.content_kind.clone()),
        video_path: Some(job.video_path.to_string_lossy().into_owned()),
        audio_path: job.audio_path.clone(),
        audio_channel_files: job.audio_channel_files.clone(),
        audio_map: job.audio_map.clone(),
        subtitle: job.subtitle.clone(),
        subtitle_language: Some(job.subtitle_language.clone()),
        additional_subtitle_languages: job.additional_subtitle_languages.join(" "),
        burn_subtitle: job.burn_subtitle.clone(),
        subtitles_burnt_in: job.subtitles_burnt_in,
        ccap: job.ccap.clone(),
        ccap_language: Some(job.ccap_language.clone()),
        right_eye: job.right_eye.clone(),
        atmos: job.atmos.clone(),
        facility: job.facility.clone(),
        naming: job.naming.clone(),
        timeline: job.timeline.clone(),
        picture_raster,
        ..Default::default()
    };
    let title = package_title(&request, &job.composition_metadata, job.upmix.is_some())?;
    job.output_dir = dcpwizard_core::package_dir::new_package_dir(&job.output_dir, &title)?;
    job.title = title;
    Ok(())
}

// ─── Queue state (managed by Tauri) ────────────────────────────────────────

impl postkit::job_queue::QueueJob for JobConfig {
    fn id(&self) -> u64 {
        self.id
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn output_dir(&self) -> Option<&Path> {
        Some(&self.output_dir)
    }
}

pub type JobQueue = postkit::job_queue::JobQueue<JobConfig>;

/// Where the Jobs panel keeps its queue. `DCPWIZARD_JOBS_FILE` is the daemon's
/// own jobs.jsonl and names a different file.
pub fn jobs_path() -> PathBuf {
    postkit::job_queue::jobs_path(
        "DCPWIZARD_GUI_JOBS_FILE",
        dcpwizard_core::store::data_dir().join("gui-jobs.jsonl"),
    )
}

/// What a panel field holds, or None when the user left it empty.
fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

/// A number typed into an appearance field, refused under the name of the
/// `create` flag it feeds.
fn parsed_field<T: std::str::FromStr>(
    flag: &str,
    value: &Option<String>,
) -> Result<Option<T>, String> {
    match filled(value) {
        Some(text) => text
            .parse()
            .map(Some)
            .map_err(|_| format!("{flag}: {text} is not a number")),
        None => Ok(None),
    }
}

// the ST 429-16 identity fields as the panel sends them, luminance as "<value> <units>"
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompositionMetadataFields {
    version_number: Option<String>,
    chain: Option<String>,
    distributor: Option<String>,
    facility: Option<String>,
    luminance: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct CompositionMetadata {
    version_number: Option<u32>,
    chain: Option<String>,
    distributor: Option<String>,
    facility: Option<String>,
    luminance: Option<dcpwizard_core::cpl::Luminance>,
}

fn composition_metadata_of(
    fields: &CompositionMetadataFields,
) -> Result<CompositionMetadata, String> {
    let text = |value: &Option<String>| filled(value).map(str::to_string);
    Ok(CompositionMetadata {
        version_number: parsed_field("--version-number", &fields.version_number)?,
        chain: text(&fields.chain),
        distributor: text(&fields.distributor),
        facility: text(&fields.facility),
        luminance: filled(&fields.luminance)
            .map(dcpwizard_core::cpl::Luminance::parse)
            .transpose()?,
    })
}

/// A colour typed into an appearance field, refused under the name of the
/// `create` flag it feeds.
fn parsed_colour(
    flag: &str,
    value: &Option<String>,
) -> Result<Option<postkit::subtitle_formats::Rgba>, String> {
    match filled(value) {
        Some(text) => dcpwizard_core::subtitle::parse_colour_flag(flag, text).map(Some),
        None => Ok(None),
    }
}

/// What a submitted build came back with: the queued job, or the hints that
/// have to be shown before one is queued.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitResult {
    pub job_id: Option<u64>,
    pub hints: Vec<String>,
    pub title: String,
    pub output_dir: String,
}

// a job that names nothing is verified, the way the CLI's create is
fn verify_after_build(validate: Option<bool>) -> bool {
    validate.unwrap_or(true)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubmitRequest {
    video_path: String,
    title: String,
    output_dir: String,
    audio_path: Option<String>,
    validate: Option<bool>,
    standard: Option<String>,
    resolution: Option<String>,
    framerate: Option<String>,
    bandwidth: Option<u32>,
    quality_psnr: Option<f64>,
    colour: Option<String>,
    content_kind: Option<String>,
    encrypt: Option<bool>,
    key_out: Option<String>,
    signing_cert: Option<String>,
    signing_key: Option<String>,
    signing_chain: Option<Vec<String>>,
    channels: Option<String>,
    right_eye: Option<String>,
    atmos: Option<String>,
    subtitle: Option<String>,
    subtitle_language: Option<String>,
    additional_subtitle_languages: Option<String>,
    subtitle_font_size: Option<String>,
    subtitle_colour: Option<String>,
    subtitle_effect: Option<String>,
    subtitle_effect_colour: Option<String>,
    subtitle_fade_up: Option<String>,
    subtitle_fade_down: Option<String>,
    subtitle_halign: Option<String>,
    subtitle_valign: Option<String>,
    subtitle_vposition: Option<String>,
    subtitle_zposition: Option<String>,
    subtitle_rtl: Option<String>,
    subtitle_wrap: Option<String>,
    subtitle_font: Option<String>,
    subtitle_no_subset: Option<bool>,
    burn_subtitle: Option<String>,
    burn_subtitle_font: Option<String>,
    subtitles_burnt_in: Option<bool>,
    burn_font_size: Option<String>,
    burn_colour: Option<String>,
    burn_effect: Option<String>,
    burn_effect_colour: Option<String>,
    burn_outline_width: Option<String>,
    burn_line_height: Option<String>,
    burn_margin: Option<String>,
    burn_fade_up: Option<String>,
    burn_fade_down: Option<String>,
    ccap: Option<String>,
    ccap_language: Option<String>,
    loudness_target: Option<String>,
    true_peak_ceiling: Option<f64>,
    audio_channel_files: Option<Vec<String>>,
    audio_input_order: Option<String>,
    audio_channels: Option<u32>,
    audio_map: Option<String>,
    crop_left: Option<u32>,
    crop_right: Option<u32>,
    crop_top: Option<u32>,
    crop_bottom: Option<u32>,
    fill_crop: Option<bool>,
    deinterlace: Option<bool>,
    denoise: Option<bool>,
    rotate: Option<String>,
    flip: Option<String>,
    picture_scale_percent: Option<f64>,
    picture_offset_x: Option<i32>,
    picture_offset_y: Option<i32>,
    sign_language_video: Option<String>,
    sign_language_tag: Option<String>,
    pad_head: Option<String>,
    pad_tail: Option<String>,
    pad_color: Option<String>,
    audio_delay_ms: Option<i64>,
    trim_start: Option<String>,
    trim_end: Option<String>,
    still_length: Option<String>,
    source_colourspace: Option<String>,
    upmix: Option<String>,
    reel_length_minutes: Option<u32>,
    split_at: Option<String>,
    split_chapters: Option<bool>,
    versions: Option<String>,
    markers: Option<Vec<String>>,
    hdr_dci: Option<bool>,
    hdr_source: Option<String>,
    hdr_peak_nits: Option<f32>,
    hdr_to_dci_lut: Option<String>,
    hdr_already_pq: Option<bool>,
    allow_generic_hdr_tonemap: Option<bool>,
    facility: Option<String>,
    naming: Option<NamingMetadata>,
    composition_metadata: Option<CompositionMetadataFields>,
    head_items: Option<Vec<String>>,
    tail_items: Option<Vec<String>>,
    hints_accepted: Option<bool>,
    audio_gain_db: Option<f64>,
    audio_fade_in_seconds: Option<f64>,
    audio_fade_out_seconds: Option<f64>,
    video_fade_in_seconds: Option<f64>,
    video_fade_out_seconds: Option<f64>,
    timeline: Option<postkit::timeline::Timeline>,
}

const SOUND_COMES_FROM_THE_TIMELINE: &str = "the sound comes from the timeline's sound track";

// a one-clip timeline builds as one picture
fn timeline_shape_of(
    request: &SubmitRequest,
) -> Result<Option<postkit::timeline::TimelineShape>, String> {
    let Some(timeline) = &request.timeline else {
        return Ok(None);
    };
    if !request.video_path.is_empty() {
        return Err("The job names both a video and a timeline: send one".into());
    }
    if timeline.version != postkit::timeline::TIMELINE_FORMAT_VERSION {
        return Err(format!(
            "The timeline is version {}, and this build reads version {}",
            timeline.version,
            postkit::timeline::TIMELINE_FORMAT_VERSION
        ));
    }
    let given = |value: &Option<String>| filled(value).is_some();
    let beside_timeline = [
        (
            "A sound asset",
            given(&request.audio_path),
            SOUND_COMES_FROM_THE_TIMELINE,
        ),
        (
            "Trim off the head",
            given(&request.trim_start),
            dcpwizard_core::timeline_build::CLIPS_CARRY_THEIR_LENGTH,
        ),
        (
            "Trim off the tail",
            given(&request.trim_end),
            dcpwizard_core::timeline_build::CLIPS_CARRY_THEIR_LENGTH,
        ),
        (
            "Still length",
            given(&request.still_length),
            dcpwizard_core::timeline_build::CLIPS_CARRY_THEIR_LENGTH,
        ),
        (
            "Split at timecodes",
            given(&request.split_at),
            dcpwizard_core::timeline_build::REEL_STARTS_COME_FROM_THE_TIMELINE,
        ),
        (
            "Split at source chapter marks",
            request.split_chapters == Some(true),
            dcpwizard_core::timeline_build::REEL_STARTS_COME_FROM_THE_TIMELINE,
        ),
        (
            "Reel length",
            request
                .reel_length_minutes
                .is_some_and(|minutes| minutes > 0),
            dcpwizard_core::timeline_build::REEL_STARTS_COME_FROM_THE_TIMELINE,
        ),
    ];
    if let Some((field, _, reason)) = beside_timeline.into_iter().find(|(_, set, _)| *set) {
        return Err(format!("{field} does not apply to a timeline: {reason}"));
    }
    if given(&request.subtitle) && dcpwizard_core::timeline_build::carries_subtitle(timeline) {
        return Err(
            "A subtitle asset and the timeline's subtitle both time the subtitle track: keep one"
                .into(),
        );
    }
    let channel_set_given = request
        .audio_channel_files
        .as_ref()
        .is_some_and(|files| !files.is_empty());
    if channel_set_given && matches!(timeline.sound, postkit::timeline::SoundTrack::Override(_)) {
        return Err(
            "A sound channel set and the timeline's own sound file both fill the sound track: keep one"
                .into(),
        );
    }
    let shape = postkit::timeline::shape(timeline)?;
    if matches!(shape, postkit::timeline::TimelineShape::MultiClip) {
        let refusals = dcpwizard_core::timeline_build::refuse_with_multi_clip(
            &dcpwizard_core::timeline_build::MultiClipFlags {
                burn_subtitle: given(&request.burn_subtitle)
                    .then_some("Burn subtitles into the picture"),
                right_eye: given(&request.right_eye).then_some("Right-eye video"),
                hdr_dci: (request.hdr_dci == Some(true)).then_some("DCI HDR"),
                allow_generic_hdr_tonemap: (request.allow_generic_hdr_tonemap == Some(true))
                    .then_some("Allow generic FFmpeg tone mapping"),
                video_fade_in: request
                    .video_fade_in_seconds
                    .is_some()
                    .then_some("Picture fade in"),
                video_fade_out: request
                    .video_fade_out_seconds
                    .is_some()
                    .then_some("Picture fade out"),
                ..Default::default()
            },
        );
        if !refusals.is_empty() {
            return Err(refusals.join("\n"));
        }
    }
    Ok(Some(shape))
}

fn clear_image_sequence_embedded_sound(timeline: &mut postkit::timeline::Timeline) {
    use postkit::encode::{detect_input_type, InputType};
    use postkit::timeline::ClipSound;

    // saved projects can mark an image sequence clip as having embedded sound
    for clip in &mut timeline.clips {
        if clip.sound == ClipSound::Embedded
            && clip.picture.is_dir()
            && matches!(
                detect_input_type(&clip.picture),
                InputType::ImageSequence | InputType::J2kSequence
            )
        {
            clip.sound = ClipSound::None;
        }
    }
}

fn job_config_of(id: u64, mut request: SubmitRequest) -> Result<JobConfig, String> {
    if let Some(timeline) = &mut request.timeline {
        clear_image_sequence_embedded_sound(timeline);
    }
    let timeline_shape = timeline_shape_of(&request)?;
    let SubmitRequest {
        video_path,
        title,
        output_dir,
        audio_path,
        validate,
        standard,
        resolution,
        framerate,
        bandwidth,
        quality_psnr,
        colour,
        content_kind,
        encrypt,
        key_out,
        signing_cert,
        signing_key,
        signing_chain,
        channels,
        right_eye,
        atmos,
        subtitle,
        subtitle_language,
        additional_subtitle_languages,
        subtitle_font_size,
        subtitle_colour,
        subtitle_effect,
        subtitle_effect_colour,
        subtitle_fade_up,
        subtitle_fade_down,
        subtitle_halign,
        subtitle_valign,
        subtitle_vposition,
        subtitle_zposition,
        subtitle_rtl,
        subtitle_wrap,
        subtitle_font,
        subtitle_no_subset,
        burn_subtitle,
        burn_subtitle_font,
        subtitles_burnt_in,
        burn_font_size,
        burn_colour,
        burn_effect,
        burn_effect_colour,
        burn_outline_width,
        burn_line_height,
        burn_margin,
        burn_fade_up,
        burn_fade_down,
        ccap,
        ccap_language,
        loudness_target,
        true_peak_ceiling,
        audio_channel_files,
        audio_input_order,
        audio_channels,
        audio_map,
        crop_left,
        crop_right,
        crop_top,
        crop_bottom,
        fill_crop,
        deinterlace,
        denoise,
        rotate,
        flip,
        picture_scale_percent,
        picture_offset_x,
        picture_offset_y,
        sign_language_video,
        sign_language_tag,
        pad_head,
        pad_tail,
        pad_color,
        audio_delay_ms,
        trim_start,
        trim_end,
        still_length,
        source_colourspace,
        upmix,
        reel_length_minutes,
        split_at,
        split_chapters,
        versions,
        markers,
        hdr_dci,
        hdr_source,
        hdr_peak_nits,
        hdr_to_dci_lut,
        hdr_already_pq,
        allow_generic_hdr_tonemap,
        facility,
        naming,
        composition_metadata,
        head_items,
        tail_items,
        hints_accepted: _,
        audio_gain_db,
        audio_fade_in_seconds,
        audio_fade_out_seconds,
        video_fade_in_seconds,
        video_fade_out_seconds,
        timeline,
    } = request;

    // Never encrypt without an explicit key destination.
    if encrypt.unwrap_or(false) && key_out.as_deref().unwrap_or("").is_empty() {
        return Err("Key Output File is required when encrypting".into());
    }

    // a name the library no longer holds, or media it has lost, fails here
    // rather than after the encode
    let library = dcpwizard_core::library::Library::open();
    let head_items =
        dcpwizard_core::library_reel::attach_by_name(&library, &head_items.unwrap_or_default())?;
    let tail_items =
        dcpwizard_core::library_reel::attach_by_name(&library, &tail_items.unwrap_or_default())?;

    let single_clip = match timeline_shape {
        Some(postkit::timeline::TimelineShape::SingleClip(build)) => Some(build),
        Some(postkit::timeline::TimelineShape::MultiClip) | None => None,
    };
    let timeline_rate = timeline
        .as_ref()
        .map(|timeline| (timeline.fps.numerator, timeline.fps.denominator));
    let multi_clip_timeline = timeline.filter(|_| single_clip.is_none());
    // the probe, placement and naming read the first layer 0 clip
    let video = match (&single_clip, &multi_clip_timeline) {
        (Some(build), _) => build.picture.clone(),
        (None, Some(timeline)) => dcpwizard_core::timeline_build::first_base_clip(timeline)?
            .1
            .picture
            .clone(),
        (None, None) => PathBuf::from(&video_path),
    };
    let still_input = multi_clip_timeline.is_none() && postkit::still::is_still_image(&video);
    let source = probe_job_source(&video, still_input);
    let framerate = framerate_from_source(
        framerate.unwrap_or_else(|| DEFAULT_FRAME_RATE.0.into()),
        timeline_rate.or(source.as_ref().map(|info| (info.fps_num, info.fps_den))),
    );
    let naming = naming.unwrap_or_default();
    let facility = facility.filter(|code| !code.is_empty());
    let composition_metadata = composition_metadata_of(&composition_metadata.unwrap_or_default())?;

    let audio_input_order = parse_audio_input_order(audio_input_order.as_deref())?;
    let audio_channel_files = audio_channel_files
        .filter(|files| !files.is_empty())
        .map(|files| files.into_iter().map(PathBuf::from).collect::<Vec<_>>());

    let sign_language_video = sign_language_video.filter(|s| !s.is_empty());
    let sign_language_tag = sign_language_tag.filter(|s| !s.is_empty());
    if sign_language_video.is_some() && sign_language_tag.is_none() {
        return Err("Sign Language tag is required with a sign-language video".into());
    }

    // reject bad pad specs here, before the encode, not after it.
    let pad_head = pad_head.filter(|s| !s.is_empty());
    let pad_tail = pad_tail.filter(|s| !s.is_empty());
    let pad_color = pad_color.filter(|s| !s.is_empty());
    let (fps_num, _) = frame_rate_of(&framerate);
    for spec in [pad_head.as_deref(), pad_tail.as_deref()]
        .into_iter()
        .flatten()
    {
        dcpwizard_core::pad::parse_pad_frames(spec, fps_num)?;
    }
    if let Some(spec) = pad_color.as_deref() {
        dcpwizard_core::pad::parse_pad_color(spec)?;
    }

    // trim and still specs share the pad syntax, and are parsed here for the same
    // reason: a bad spec must fail before the encode, not after it.
    let duration_frames = |spec: Option<&str>, label: &str| -> Result<u64, String> {
        match spec.map(str::trim).filter(|s| !s.is_empty()) {
            Some(spec) => dcpwizard_core::pad::parse_pad_frames(spec, fps_num)
                .map_err(|e| format!("{label}: {e}")),
            None => Ok(0),
        }
    };
    let (trim_start_frames, trim_end_frames) = match &single_clip {
        Some(build) => (build.trim_start_frames, build.trim_end_frames),
        None => (
            duration_frames(trim_start.as_deref(), "Trim start")?,
            duration_frames(trim_end.as_deref(), "Trim end")?,
        ),
    };
    let still_length_frames = match &single_clip {
        Some(build) => build.still_hold_frames.unwrap_or(0),
        None => duration_frames(still_length.as_deref(), "Still length")?,
    };

    if still_input && still_length_frames == 0 {
        return Err("The video is a single image and has no length: set a still length".into());
    }
    if !still_input && still_length_frames > 0 {
        return Err(
            "Still length applies to a single-image video; a video carries its own length".into(),
        );
    }
    if still_input && trim_start_frames + trim_end_frames > 0 {
        return Err(
            "A still is held for exactly its still length: shorten that instead of trimming".into(),
        );
    }
    let fades = [
        ("Sound fade in", audio_fade_in_seconds),
        ("Sound fade out", audio_fade_out_seconds),
        ("Picture fade in", video_fade_in_seconds),
        ("Picture fade out", video_fade_out_seconds),
    ];
    for (name, seconds) in fades {
        if let Some(seconds) = seconds.filter(|seconds| *seconds <= 0.0) {
            return Err(format!("{name} of {seconds} s must be longer than zero"));
        }
    }
    let fades_picture = video_fade_in_seconds.is_some() || video_fade_out_seconds.is_some();
    if fades_picture
        && dcpwizard_core::preflight::is_precompressed(postkit::encode::detect_input_type(&video))
    {
        return Err(
            "Video fades are not applied to J2K input: it is already compressed, so there are no frames to fade"
                .into(),
        );
    }

    let source_colourspace = dcpwizard_core::encode::parse_source_colourspace(
        source_colourspace
            .as_deref()
            .unwrap_or(dcpwizard_core::encode::DEFAULT_SOURCE_COLOURSPACE),
    )?;
    let xyz_route = dcpwizard_core::encode::xyz_route(source_colourspace)?;
    // a J2K directory is picture that is already encoded: no transform runs
    // over it, so a colour space here would be ignored
    if dcpwizard_core::preflight::is_precompressed(postkit::encode::detect_input_type(&video)) {
        dcpwizard_core::encode::check_precompressed_colourspace(source_colourspace)?;
    }

    let upmix = parse_upmixer(upmix.as_deref())?;

    let (flip_horizontal, flip_vertical) =
        postkit::picture_processing::parse_flip(flip.as_deref().unwrap_or_default())?;
    let picture = dcpwizard_core::source_picture::SourcePictureOptions {
        crop: postkit::picture_processing::Crop {
            left: crop_left.unwrap_or(0),
            right: crop_right.unwrap_or(0),
            top: crop_top.unwrap_or(0),
            bottom: crop_bottom.unwrap_or(0),
        },
        fill_crop: fill_crop.unwrap_or(false),
        deinterlace: deinterlace.unwrap_or(false),
        denoise: denoise.unwrap_or(false),
        rotation: postkit::picture_processing::parse_rotation(
            rotate.as_deref().unwrap_or_default(),
        )?,
        flip_horizontal,
        flip_vertical,
        placement: postkit::picture_processing::Placement {
            scale_percent: picture_scale_percent
                .unwrap_or(postkit::picture_processing::Placement::default().scale_percent),
            offset_x: picture_offset_x.unwrap_or(0),
            offset_y: picture_offset_y.unwrap_or(0),
        },
        ..dcpwizard_core::source_picture::SourcePictureOptions::default()
    };
    if dcpwizard_core::preflight::is_precompressed(postkit::encode::detect_input_type(&video)) {
        dcpwizard_core::source_picture::check_precompressed_picture(&picture)?;
    }
    let audio_map = audio_map.filter(|spec| !spec.trim().is_empty());
    let placement = dcpwizard_core::channel_placement::ChannelPlacement {
        audio_map: audio_map.is_some(),
        input_order: audio_input_order,
        upmix: upmix.is_some(),
        channel_set: audio_channel_files.is_some(),
    };
    if let Some(conflict) = placement.conflict() {
        return Err(channel_placement_refusal(conflict));
    }
    if let (Some(files), Some(spec)) = (&audio_channel_files, &audio_map) {
        dcpwizard_core::audio_route::channel_set_matrix(files, Some(spec))?;
    }

    // reel splitting: length, timecodes and chapters are three ways to say the
    // same thing, so only one may be set (the CLI rejects the combos too).
    let reel_length_minutes = reel_length_minutes.unwrap_or(0);
    let split_at = split_at.filter(|s| !s.trim().is_empty());
    let split_chapters = split_chapters.unwrap_or(false);
    let split_sources = [reel_length_minutes > 0, split_at.is_some(), split_chapters]
        .into_iter()
        .filter(|set| *set)
        .count();
    if split_sources > 1 {
        return Err(
            "Choose one reel split: reel length, split timecodes, or split at chapters".into(),
        );
    }
    let reel_split_frames = match (&single_clip, &multi_clip_timeline, split_at.as_deref()) {
        (Some(build), _, _) => build.reel_split_frames.clone(),
        (None, Some(timeline), _) => timeline.reel_starts.clone(),
        (None, None, Some(spec)) => parse_split_timecodes(spec, fps_num)?,
        (None, None, None) => Vec::new(),
    };

    let versions = load_version_specs(versions.as_deref())?;
    // stands in for the joined clip subtitles until the build writes them
    let timeline_subtitle = match (&single_clip, &multi_clip_timeline) {
        (Some(build), _) => build.subtitle.clone(),
        (None, Some(timeline)) => timeline
            .subtitle
            .iter()
            .chain(
                timeline
                    .clips
                    .iter()
                    .filter_map(|clip| clip.subtitle.as_ref()),
            )
            .next()
            .cloned(),
        (None, None) => None,
    };
    let subtitle = subtitle
        .filter(|s| !s.is_empty())
        .or(timeline_subtitle.map(|path| path.to_string_lossy().into_owned()));
    let audio_path = match &single_clip {
        Some(build) => build
            .audio
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
        None => audio_path,
    };
    let ccap = ccap.filter(|s| !s.is_empty());
    if !versions.is_empty() && (subtitle.is_some() || ccap.is_some()) {
        return Err(
            "A versions manifest carries its own subtitles and captions: clear the subtitle and CCAP fields".into(),
        );
    }
    // multi-CPL packages reel by length only, so refuse the split the packer
    // would drop on the floor.
    if !versions.is_empty() && (!reel_split_frames.is_empty() || split_chapters) {
        return Err(
            "A versions manifest splits reels by length only: clear the split timecodes and chapter split".into(),
        );
    }

    let subtitle_appearance = dcpwizard_core::subtitle::TimedTextAppearance::from_flags(
        parsed_field("--subtitle-font-size", &subtitle_font_size)?,
        filled(&subtitle_colour),
        filled(&subtitle_effect),
        filled(&subtitle_effect_colour),
        parsed_field("--subtitle-fade-up", &subtitle_fade_up)?,
        parsed_field("--subtitle-fade-down", &subtitle_fade_down)?,
    )?;
    let subtitle_vposition = parsed_field("--subtitle-vposition", &subtitle_vposition)?;
    let subtitle_zposition = parsed_field("--subtitle-zposition", &subtitle_zposition)?;
    let subtitle_wrap = parsed_field("--subtitle-wrap", &subtitle_wrap)?;
    let subtitle_rtl = filled(&subtitle_rtl)
        .map(str::parse::<dcpwizard_core::subtitle::RtlMode>)
        .transpose()?
        .unwrap_or_default();
    let burn_style = postkit::subtitle_raster::BurnStyleOverrides {
        font_size_percent: parsed_field("--burn-font-size", &burn_font_size)?,
        colour: parsed_colour("--burn-colour", &burn_colour)?,
        effect: match filled(&burn_effect) {
            Some(text) => Some(dcpwizard_core::subtitle::parse_effect_flag(
                "--burn-effect",
                text,
            )?),
            None => None,
        },
        effect_colour: parsed_colour("--burn-effect-colour", &burn_effect_colour)?,
        outline_width_percent: parsed_field("--burn-outline-width", &burn_outline_width)?,
        line_height_ratio: parsed_field("--burn-line-height", &burn_line_height)?,
        margin_percent: parsed_field("--burn-margin", &burn_margin)?,
        x_scale: None,
        y_scale: None,
        fade_up_ms: parsed_field("--burn-fade-up", &burn_fade_up)?,
        fade_down_ms: parsed_field("--burn-fade-down", &burn_fade_down)?,
    };

    let burn_subtitle = burn_subtitle.filter(|s| !s.is_empty());
    let burn_subtitle_font = burn_subtitle_font.filter(|s| !s.is_empty());
    if subtitle.is_none()
        && subtitle_appearance != dcpwizard_core::subtitle::TimedTextAppearance::default()
    {
        return Err(
            "The subtitle appearance styles the timed-text track the subtitle field packages, and captions keep the default appearance: pick a subtitle file or clear those fields".into(),
        );
    }
    if burn_subtitle.is_none()
        && burn_style != postkit::subtitle_raster::BurnStyleOverrides::default()
    {
        return Err(
            "The burn-in appearance styles the text the burn-in field draws into the picture: pick a burn-in subtitle file or clear those fields".into(),
        );
    }
    let right_eye = right_eye.filter(|s| !s.is_empty());
    let hdr_dci = hdr_dci.unwrap_or(false);
    let allow_generic_hdr_tonemap = allow_generic_hdr_tonemap.unwrap_or(false);
    // the generic tone map lands on Rec.709, so it and a wide-gamut source
    // colour space cannot both describe the frames the encoder gets
    if allow_generic_hdr_tonemap && !xyz_route.compressor_transform() {
        return Err(
            "The source colour space and the generic HDR tone map both decide what the encoder converts: set one or the other".into(),
        );
    }
    let hdr_source_colour = resolve_hdr(
        &HdrPanelOptions {
            dci: hdr_dci,
            source: hdr_source,
            peak_nits: hdr_peak_nits,
            lut: hdr_to_dci_lut,
            already_pq: hdr_already_pq.unwrap_or(false),
            allow_generic_tonemap: allow_generic_hdr_tonemap,
        },
        Path::new(&video),
        fps_num,
        bandwidth.unwrap_or(DEFAULT_BANDWIDTH_MBPS),
        right_eye.is_some(),
        reel_length_minutes > 0 || !reel_split_frames.is_empty() || split_chapters,
        !versions.is_empty(),
    )?;
    // the source colour space and the HDR options both answer "does the encoder
    // run its X'Y'Z' transform?", so only one of them may.
    let source_colour = match (
        hdr_source_colour.compressor_xyz_source_gamma().is_some(),
        xyz_route.compressor_transform(),
    ) {
        // no HDR option is set, so the source colour space decides
        (true, _) => xyz_route.source_colour(),
        (false, true) => hdr_source_colour,
        (false, false) => {
            return Err(
                "The source colour space and the HDR options both decide the encoder's colour transform: set one or the other".into(),
            );
        }
    };

    if let Some(path) = burn_subtitle.as_deref() {
        if !versions.is_empty() {
            return Err(
                "A versions manifest carries its own subtitles: clear the burn-in field".into(),
            );
        }
        // parse the cue file and build the burn now, so a bad file or a missing
        // font fails here instead of part way through the encode
        let timed_text_paths: Vec<&Path> = [subtitle.as_deref(), ccap.as_deref()]
            .into_iter()
            .flatten()
            .map(Path::new)
            .collect();
        dcpwizard_core::subtitle::check_burn_supported(
            Path::new(path),
            &timed_text_paths,
            &source_colour,
            dcpwizard_core::preflight::is_precompressed(postkit::encode::detect_input_type(&video)),
        )?;
        dcpwizard_core::subtitle::check_subtitle_burn(
            Path::new(path),
            burn_subtitle_font.as_deref().map(Path::new),
            postkit::encode::FrameRate::whole(fps_num),
            &burn_style,
        )?;
    }

    let subtitle_language = subtitle_language.unwrap_or_else(|| DEFAULT_LANGUAGE.into());
    Ok(JobConfig {
        id,
        video_path: video,
        title: title.clone(),
        output_dir: PathBuf::from(&output_dir),
        audio_path,
        validate: verify_after_build(validate),
        standard: standard.unwrap_or_else(|| DEFAULT_STANDARD.into()),
        resolution: resolution.unwrap_or_else(|| DEFAULT_RESOLUTION.into()),
        framerate,
        bandwidth: bandwidth.unwrap_or(DEFAULT_BANDWIDTH_MBPS),
        quality_psnr,
        colour: colour.unwrap_or_else(|| DEFAULT_COLOUR.into()),
        content_kind: content_kind.unwrap_or_else(|| DEFAULT_CONTENT_KIND.into()),
        encrypt: encrypt.unwrap_or(false),
        key_out: key_out.filter(|k| !k.is_empty()),
        signing_cert: signing_cert.filter(|c| !c.is_empty()),
        signing_key: signing_key.filter(|k| !k.is_empty()),
        signing_chain: signing_chain.unwrap_or_default(),
        channels: channels.unwrap_or_else(|| DEFAULT_CHANNELS.into()),
        right_eye,
        atmos: atmos.filter(|s| !s.is_empty()),
        subtitle,
        additional_subtitle_languages: dcpwizard_core::dcp::parse_additional_subtitle_languages(
            additional_subtitle_languages.as_deref().unwrap_or_default(),
            &subtitle_language,
        )?,
        subtitle_language,
        burn_subtitle,
        burn_subtitle_font,
        subtitles_burnt_in: subtitles_burnt_in.unwrap_or(false),
        burn_style,
        subtitle_appearance,
        subtitle_halign: subtitle_halign.filter(|s| !s.is_empty()),
        subtitle_valign: subtitle_valign.filter(|s| !s.is_empty()),
        subtitle_vposition,
        subtitle_zposition,
        subtitle_rtl,
        subtitle_wrap,
        subtitle_font: subtitle_font.filter(|s| !s.is_empty()),
        subtitle_no_subset: subtitle_no_subset.unwrap_or(false),
        ccap,
        ccap_language: ccap_language.unwrap_or_else(|| DEFAULT_LANGUAGE.into()),
        loudness_target: loudness_target.filter(|s| !s.is_empty()),
        true_peak_ceiling,
        audio_channel_files,
        audio_input_order,
        audio_channels,
        audio_map,
        picture,
        sign_language_video,
        sign_language_tag,
        pad_head,
        pad_tail,
        pad_color,
        audio_delay_ms: audio_delay_ms.unwrap_or(0),
        trim_start_frames,
        trim_end_frames,
        still_length_frames,
        source_colourspace,
        upmix,
        reel_length_minutes,
        reel_split_frames,
        split_chapters,
        versions,
        markers: markers.unwrap_or_default(),
        hdr_dci,
        source_colour,
        allow_generic_hdr_tonemap,
        facility,
        naming,
        composition_metadata,
        source,
        hints: Vec::new(),
        head_items,
        tail_items,
        audio_gain_db,
        audio_fade_in_seconds,
        audio_fade_out_seconds,
        video_fade_in_seconds,
        video_fade_out_seconds,
        ignore_source_sound: single_clip.as_ref().is_some_and(|build| build.silent),
        // the timeline's own subtitle is on the timeline clock
        timed_text_ignores_trim: single_clip
            .as_ref()
            .is_some_and(|build| !build.subtitle_from_clip),
        timeline: multi_clip_timeline,
    })
}

// ─── Tauri commands ────────────────────────────────────────────────────────

#[tauri::command]
pub async fn submit_job(app: AppHandle, request: SubmitRequest) -> Result<SubmitResult, String> {
    let queue = app.state::<JobQueue>();
    let id = queue.reserve_job_id();

    // Measure runs on a sound with no picture
    if request.video_path.is_empty() && request.timeline.is_none() {
        return Err("Pick a video or lay clips on the timeline".into());
    }
    let hints_accepted = request.hints_accepted;
    let mut job = job_config_of(id, request)?;

    let (mut plan, planned_picture) = checked_job_plan(&job)?;
    apply_package_name_to_job_and_plan(
        &mut job,
        &mut plan,
        planned_picture.map(|picture| picture.raster),
    )?;
    let submitted_title = job.title.clone();
    let submitted_output_dir = job.output_dir.to_string_lossy().into_owned();

    if queue.is_building_into(&job.output_dir) {
        return Err(format!(
            "A build is already running into {}. Wait for it to finish or cancel it.",
            job.output_dir.display()
        ));
    }
    let hints: Vec<String> = dcpwizard_core::hints::gather_hints(&plan)
        .into_iter()
        .map(|hint| hint.text)
        .collect();
    // the pref lives in the panel, which says it has taken the hints by sending
    // hintsAccepted rather than by naming the pref here
    if !hints.is_empty() && hints_accepted != Some(true) {
        return Ok(SubmitResult {
            job_id: None,
            hints,
            title: submitted_title,
            output_dir: submitted_output_dir,
        });
    }
    let job = JobConfig {
        hints: hints.clone(),
        ..job
    };

    queue.submit(job);

    if !queue.has_running_job() {
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            run_queue_worker(app2).await;
        });
    }

    Ok(SubmitResult {
        job_id: Some(id),
        hints,
        title: submitted_title,
        output_dir: submitted_output_dir,
    })
}

const SOUND_MEASUREMENT_DIRECTORY: &str = "sound-measurement";

#[tauri::command]
pub async fn measure_sound(
    app: AppHandle,
    request: SubmitRequest,
    progress: tauri::ipc::Channel<SoundMeasurementProgress>,
) -> Result<postkit::loudness::SoundMeasurement, String> {
    let scratch_parent = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("no cache folder to build the sound in: {e}"))?
        .join(SOUND_MEASUREMENT_DIRECTORY);
    tokio::task::spawn_blocking(move || {
        let job = job_config_of(0, request)?;
        measure_job_sound(&job, &scratch_parent, |shown| {
            if let Err(error) = progress.send(shown) {
                eprintln!("[measure] {error}");
            }
        })
    })
    .await
    .map_err(|e| format!("the sound measurement stopped: {e}"))?
}

// the same steps a build runs on the sound, in a scratch folder removed afterwards
fn measure_job_sound(
    job: &JobConfig,
    scratch_parent: &Path,
    on_progress: impl Fn(SoundMeasurementProgress),
) -> Result<postkit::loudness::SoundMeasurement, String> {
    std::fs::create_dir_all(scratch_parent).map_err(|e| e.to_string())?;
    let scratch = tempfile::tempdir_in(scratch_parent).map_err(|e| e.to_string())?;
    let steps = std::cell::RefCell::new(Vec::new());
    let log = |line: &str| {
        if let Some(step) = line.strip_prefix("[AUDIO] ") {
            steps.borrow_mut().push(step.to_string());
            on_progress(SoundMeasurementProgress::Step {
                text: step.to_string(),
            });
        }
    };
    let (fps_num, _) = frame_rate_of(&job.framerate);
    let mut sound = match &job.timeline {
        Some(timeline) if job.audio_channel_files.is_some() => {
            prepare_timeline_channel_set(job, timeline, job_conform(job), scratch.path(), log)?
        }
        Some(timeline) => prepare_audio(
            &job_with_timeline_sound(
                job,
                postkit::timeline::render_sound(
                    timeline,
                    &scratch
                        .path()
                        .join(dcpwizard_core::timeline_build::TIMELINE_SOUND_FILE),
                )?,
            ),
            job_conform(job),
            scratch.path(),
            log,
        )?,
        None => prepare_audio(job, job_conform(job), scratch.path(), log)?,
    };
    let trimmed = job.trim_start_frames + job.trim_end_frames > 0;
    if let (true, Some(input)) = (trimmed, &sound) {
        let window = job_encode_window(job, &job.video_path)?.ok_or(
            "The picture's length could not be read, so the trimmed sound cannot be measured",
        )?;
        sound = Some(trim_sound(
            job,
            input,
            scratch.path(),
            window.frame_count,
            fps_num,
        )?);
        log(&format!(
            "[AUDIO] Trimmed to the {} kept frames",
            window.frame_count
        ));
    }
    let before_sound = sound
        .ok_or("There is no sound to measure: import a sound asset or a video that carries one")?;
    let delivered_sound = finish_sound(job, &before_sound, scratch.path(), log)?;
    let channels = postkit::wav_io::channel_count(&delivered_sound)?;
    postkit::loudness::measure_before_and_delivered(
        &before_sound,
        &delivered_sound,
        steps.into_inner(),
        dcp_channel_labels(channels),
        |percent| on_progress(SoundMeasurementProgress::Measuring { percent }),
    )
}

// the delivered sound is in DCP lane order
fn dcp_channel_labels(channels: usize) -> Vec<String> {
    (0..channels)
        .map(|channel| {
            dcp_lane_name(channel)
                .map(str::to_string)
                .unwrap_or_else(|| format!("Channel {}", channel + 1))
        })
        .collect()
}

/// Read the source once for the pre-build check. A codestream directory has
/// nothing for ffprobe to read, so it is not offered one.
fn probe_job_source(
    video: &std::path::Path,
    still_input: bool,
) -> Option<postkit::probe::VideoInfo> {
    let codestreams =
        postkit::encode::detect_input_type(video) == postkit::encode::InputType::J2kSequence;
    (still_input || !codestreams)
        .then(|| dcpwizard_core::probe::probe_video(video))
        .flatten()
}

/// The signer, or None when the panel named no cert or key. An empty string is
/// the panel's unset default, so it never becomes a signer path: a mistyped or
/// unreadable cert instead fails loudly at check_usable before anything writes.
fn job_signer(job: &JobConfig) -> Option<dcpwizard_core::package_signature::PackageSigner> {
    let cert = job.signing_cert.as_deref().filter(|c| !c.is_empty())?;
    let key = job.signing_key.as_deref().filter(|k| !k.is_empty())?;
    Some(dcpwizard_core::package_signature::PackageSigner {
        signer_cert: PathBuf::from(cert),
        signer_key: PathBuf::from(key),
        signer_chain: job.signing_chain.iter().map(PathBuf::from).collect(),
    })
}

fn job_subtitle_options(job: &JobConfig) -> dcpwizard_core::subtitle::SubtitleOptions {
    dcpwizard_core::subtitle::SubtitleOptions {
        halign: job.subtitle_halign.clone(),
        valign: job.subtitle_valign.clone(),
        vposition: job.subtitle_vposition,
        zposition: job.subtitle_zposition,
        rtl: job.subtitle_rtl,
        wrap_cols: job.subtitle_wrap,
        font_path: job.subtitle_font.as_ref().map(PathBuf::from),
        no_subset: job.subtitle_no_subset,
        appearance: job.subtitle_appearance.clone(),
        closed_caption: false,
    }
}

/// One description of the job for the checks and the hints, from the same
/// values the build itself runs on.
fn job_plan(job: &JobConfig) -> dcpwizard_core::preflight::CreatePlan {
    let (fps, _) = frame_rate_of(&job.framerate);
    let pad_frames = |spec: &Option<String>| -> u64 {
        spec.as_deref()
            .and_then(|spec| dcpwizard_core::pad::parse_pad_frames(spec, fps).ok())
            .unwrap_or(0)
    };
    let codestreams = dcpwizard_core::preflight::is_precompressed(
        postkit::encode::detect_input_type(&job.video_path),
    );
    dcpwizard_core::preflight::CreatePlan {
        picture: job.video_path.clone(),
        // the first layer 0 clip of a timeline can be a still with no length of the job's own
        picture_kind: match (postkit::still::is_still_image(&job.video_path), codestreams) {
            (true, _) => dcpwizard_core::preflight::PictureKind::Still,
            (_, true) => dcpwizard_core::preflight::PictureKind::Codestreams,
            _ => dcpwizard_core::preflight::PictureKind::Video,
        },
        source: job.source.clone(),
        still_frames: job.still_length_frames,
        fps,
        picture_options: job.picture.clone(),
        geometry: job_geometry(job),
        trim_start_frames: job.trim_start_frames,
        trim_end_frames: job.trim_end_frames,
        video_fade_in_seconds: job.video_fade_in_seconds,
        video_fade_out_seconds: job.video_fade_out_seconds,
        forces_input_range: false,
        pad_head_frames: pad_frames(&job.pad_head),
        pad_tail_frames: pad_frames(&job.pad_tail),
        audio: job.audio_path.as_ref().map(PathBuf::from),
        channel_files: job.audio_channel_files.clone().unwrap_or_default(),
        audio_map: job.audio_map.clone(),
        upmix: job.upmix.is_some(),
        audio_input_order: job.audio_input_order,
        hi_channel: None,
        vi_channel: None,
        audio_channels: job.audio_channels,
        audio_language: job.naming.audio_language.clone(),
        loudness_target: job.loudness_target.clone(),
        subtitle: job.subtitle.as_ref().map(PathBuf::from),
        additional_subtitle_languages: job.additional_subtitle_languages.clone(),
        subtitle_options: job_subtitle_options(job),
        ccap: job.ccap.as_ref().map(PathBuf::from),
        version_ccaps: job
            .versions
            .iter()
            .filter_map(|version| version.ccap.clone())
            .collect(),
        burn_subtitle: job.burn_subtitle.as_ref().map(PathBuf::from),
        burn_subtitle_font: job.burn_subtitle_font.as_ref().map(PathBuf::from),
        burn_style: job.burn_style.clone(),
        source_colourspace: job.source_colourspace,
        source_colour: job.source_colour.clone(),
        allow_generic_hdr_tonemap: job.allow_generic_hdr_tonemap,
        atmos: job.atmos.as_ref().map(PathBuf::from),
        markers: job.markers.clone(),
        standard: standard_of(&job.standard),
        content_type: content_type_of(&job.content_kind),
        encrypt: job.encrypt,
        signed: job_signer(job).is_some(),
        hdr_dci: job.hdr_dci,
        video_bit_rate_mbps: job.bandwidth,
        right_eye: job.right_eye.as_ref().map(PathBuf::from),
        four_k: job.resolution.contains("4k"),
        reel_length_minutes: job.reel_length_minutes,
        reel_split_frames: job.reel_split_frames.clone(),
        library_items: job.head_items.len() + job.tail_items.len(),
        output: job.output_dir.clone(),
        resume: false,
        timeline: job.timeline.clone(),
    }
}

fn checked_job_plan(
    job: &JobConfig,
) -> Result<
    (
        dcpwizard_core::preflight::CreatePlan,
        Option<dcpwizard_core::preflight::PlannedPicture>,
    ),
    String,
> {
    let mut plan = job_plan(job);
    let planned_picture = dcpwizard_core::preflight::plan_picture(&plan)?;
    if let Some(picture) = planned_picture {
        plan.four_k = dcpwizard_core::Resolution::for_raster(picture.raster.0, picture.raster.1)
            == dcpwizard_core::Resolution::FourK;
    }
    dcpwizard_core::preflight::check_before_encode(&plan)
        .map_err(|refusals| refusals.join("\n"))?;
    Ok((plan, planned_picture))
}

// ─── Delivery profiles ─────────────────────────────────────────────────────

/// A delivery profile as panel control values. A field is null when the profile
/// carries nothing the panel can express, and the panel leaves that control
/// alone.
#[derive(Clone, Serialize)]
pub struct ProfilePanelSettings {
    pub name: String,
    pub description: String,
    pub standard: Option<String>,
    pub resolution: Option<String>,
    pub framerate: String,
    pub bandwidth: u32,
    pub content_kind: String,
}

fn profile_panel_settings(profile: &dcpwizard_core::profiles::Profile) -> ProfilePanelSettings {
    let standard = profile.standard.to_lowercase();
    ProfilePanelSettings {
        name: profile.name.clone(),
        description: profile.description.clone(),
        standard: matches!(standard.as_str(), "smpte" | "interop").then_some(standard),
        resolution: resolution_key_of(profile.resolution_width, profile.resolution_height)
            .map(str::to_string),
        framerate: profile.frame_rate.to_string(),
        bandwidth: profile.bitrate_mbps,
        content_kind: profile.content_kind.clone(),
    }
}

fn profile_panel_list() -> Vec<ProfilePanelSettings> {
    dcpwizard_core::profiles::all_profiles()
        .iter()
        .map(profile_panel_settings)
        .collect()
}

#[tauri::command]
pub async fn list_profiles() -> Vec<ProfilePanelSettings> {
    profile_panel_list()
}

#[tauri::command]
pub fn marker_labels() -> Vec<&'static str> {
    dcpwizard_core::markers::MARKER_LABELS.to_vec()
}

/// The black borders a source carries, and what the picture plan around them
/// does, for the panel's auto-crop button.
#[derive(Serialize)]
pub struct DetectedCrop {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
    pub description: String,
}

/// Measure the black borders around `video_path`'s content.
#[tauri::command]
pub async fn detect_source_crop(
    video_path: String,
    threshold: Option<f32>,
    resolution: Option<String>,
) -> Result<DetectedCrop, String> {
    let source = PathBuf::from(&video_path);
    let info = dcpwizard_core::probe::probe_video(&source)
        .ok_or_else(|| format!("cannot read the size of {video_path}"))?;
    let resolved = dcpwizard_core::source_picture::resolve_picture(
        &dcpwizard_core::source_picture::SourcePictureOptions {
            auto_crop: true,
            auto_crop_threshold: threshold
                .unwrap_or(postkit::picture_processing::DEFAULT_AUTO_CROP_THRESHOLD),
            ..dcpwizard_core::source_picture::SourcePictureOptions::default()
        },
        &source,
        info.raster(),
        &geometry_for_resolution(resolution.as_deref().unwrap_or(DEFAULT_RESOLUTION)),
        dcpwizard_core::source_picture::is_image_sequence_directory(&source),
    )?;
    Ok(DetectedCrop {
        left: resolved.processing.crop.left,
        right: resolved.processing.crop.right,
        top: resolved.processing.crop.top,
        bottom: resolved.processing.crop.bottom,
        description: resolved.plan.describe(),
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PicturePlacement {
    pub raster_width: u32,
    pub raster_height: u32,
    pub container_width: u32,
    pub container_height: u32,
    // the part of the scaled picture that lands on the raster, in raster pixels
    pub picture_x: u32,
    pub picture_y: u32,
    pub picture_width: u32,
    pub picture_height: u32,
    pub crop_left: u32,
    pub crop_right: u32,
    pub crop_top: u32,
    pub crop_bottom: u32,
    pub filters: Vec<String>,
    pub description: String,
}

fn picture_placement_of(
    resolved: &dcpwizard_core::source_picture::ResolvedPicture,
) -> PicturePlacement {
    let plan = &resolved.plan;
    let (container_width, container_height) = resolved
        .processing
        .fit
        .map(|fit| (fit.box_width, fit.box_height))
        .unwrap_or((plan.output_width, plan.output_height));
    PicturePlacement {
        raster_width: plan.output_width,
        raster_height: plan.output_height,
        container_width,
        container_height,
        picture_x: plan.pad_left,
        picture_y: plan.pad_top,
        picture_width: plan.visible_width,
        picture_height: plan.visible_height,
        crop_left: plan.crop.left,
        crop_right: plan.crop.right,
        crop_top: plan.crop.top,
        crop_bottom: plan.crop.bottom,
        filters: plan.filters.clone(),
        description: plan.describe(),
    }
}

/// Where the job's picture lands on the raster the build writes.
#[tauri::command]
pub async fn picture_placement(
    request: SubmitRequest,
    clip_index: usize,
) -> Result<PicturePlacement, String> {
    tokio::task::spawn_blocking(move || job_picture_placement(request, clip_index))
        .await
        .map_err(|e| format!("the picture placement stopped: {e}"))?
}

// a job with one picture has no other clip to place
fn job_picture_placement(
    request: SubmitRequest,
    clip_index: usize,
) -> Result<PicturePlacement, String> {
    let job = job_config_of(0, request)?;
    let resolved = match &job.timeline {
        Some(timeline) => timeline_clip_picture(&job, timeline, clip_index)?,
        None => resolve_job_picture(&job, &job.video_path)?,
    };
    Ok(picture_placement_of(&resolved))
}

#[tauri::command]
pub async fn pull_up_hint(request: SubmitRequest) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || job_pull_up_hint(request))
        .await
        .map_err(|e| format!("the pull-up check stopped: {e}"))?
}

fn job_pull_up_hint(request: SubmitRequest) -> Result<Option<String>, String> {
    let job = job_config_of(0, request)?;
    let (dcp_fps, _) = frame_rate_of(&job.framerate);
    let pulled_up_source_fps = job_source_rate(&job)
        .filter(|_| job_conform(&job).audio_pull_up)
        .map(|(numerator, denominator)| f64::from(numerator) / f64::from(denominator));
    Ok(pulled_up_source_fps
        .map(|source_fps| dcpwizard_core::hints::pull_up_text(source_fps, dcp_fps)))
}

#[tauri::command]
pub async fn check_timeline(timeline: postkit::timeline::Timeline) -> Result<(), String> {
    tokio::task::spawn_blocking(move || timeline.check())
        .await
        .map_err(|e| format!("the timeline check stopped: {e}"))?
}

#[tauri::command(async)]
pub fn preview_load_timeline(
    app: AppHandle,
    mut timeline: postkit::timeline::Timeline,
    request: SubmitRequest,
    play_state: guikit::preview::PlayState,
    state: tauri::State<'_, guikit::preview::PreviewPlayer>,
) -> Result<guikit::preview::TimelinePreview, String> {
    let preferences = dcpwizard_core::preferences::load_preferences()
        .map_err(|e| format!("Cannot load the preferences: {e}"))?;
    clear_image_sequence_embedded_sound(&mut timeline);
    let (timeline, options) = timeline_preview_input(timeline, request, &preferences)?;
    guikit::preview::load_timeline_preview(&app, &state, timeline, options, play_state)
}

// the options are None unless a stretch is rendered, and then fit and encode the way the build does
fn timeline_preview_input(
    timeline: postkit::timeline::Timeline,
    request: SubmitRequest,
    preferences: &dcpwizard_core::preferences::Preferences,
) -> Result<
    (
        postkit::timeline::Timeline,
        Option<postkit::pipeline::EncodeRunOptions>,
    ),
    String,
> {
    if !postkit::timeline::preview_renders_any_stretch(&timeline) {
        return Ok((timeline, None));
    }
    let job = job_config_of(0, request)?;
    let composition = dcpwizard_core::timeline_build::CompositionPicture::resolve(
        &timeline,
        &job.picture,
        &job_geometry(&job),
    )?;
    let fitted = dcpwizard_core::timeline_build::fit_timeline(
        &timeline,
        &timeline_encode_options(&job, preferences),
        &composition,
    )?;
    Ok((fitted.timeline, Some(fitted.options)))
}

// resolved over the whole timeline, the way encode_job_timeline fits each clip
fn timeline_clip_picture(
    job: &JobConfig,
    timeline: &postkit::timeline::Timeline,
    clip_index: usize,
) -> Result<dcpwizard_core::source_picture::ResolvedPicture, String> {
    let clip = timeline.clips.get(clip_index).ok_or_else(|| {
        format!(
            "there is no clip {clip_index}, the timeline has {}",
            timeline.clips.len()
        )
    })?;
    dcpwizard_core::timeline_build::CompositionPicture::resolve(
        timeline,
        &job.picture,
        &job_geometry(job),
    )?
    .resolved_clip_picture(clip)
}

/// Where the preview's SRT copies of the timed text are written, inside the
/// app's cache folder.
const PREVIEW_SUBTITLE_DIRECTORY: &str = "preview-subtitles";

/// A subtitle file the preview player can render, converting the job's timed
/// text to SRT when g2g-player cannot read it as it stands. `source_path` is a subtitle
/// file the job packages or a built DCP directory, and `track` picks which
/// timed-text track of a DCP is read.
#[tauri::command]
pub async fn subtitle_file_for_preview(
    app: AppHandle,
    source_path: String,
    track: dcpwizard_core::subtitle_extract::PackagedTrack,
    frame_rate: f64,
) -> Result<String, String> {
    let work_dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("no cache folder to write the preview subtitles into: {e}"))?
        .join(PREVIEW_SUBTITLE_DIRECTORY);
    let playable = dcpwizard_core::subtitle_preview::playable_subtitle_file(
        &PathBuf::from(&source_path),
        track,
        frame_rate,
        &work_dir,
    )?;
    Ok(playable.to_string_lossy().into_owned())
}

/// The audio mapping grid the panel draws: one row per source channel, one
/// column per DCP lane.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioMapPanel {
    pub channels: usize,
    pub lanes: Vec<String>,
    pub channel_names: Vec<String>,
    // the lane each row lands on when no map is typed, none for a row the upmix spreads
    pub auto_routes: Vec<Option<String>>,
    pub upmix_lanes: Vec<String>,
    pub upmix_description: Option<String>,
    // the build refuses any typed value while this is set
    pub typed_gains_off: Option<String>,
    pub typed_map_refusal: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputOrderField {
    pub disabled: bool,
    pub hint: Option<String>,
}

enum MappedSound {
    Wav(String),
    ChannelSet(Vec<String>),
    Embedded(String),
}

#[tauri::command]
pub fn declared_source_colourspace(
    primaries: Option<String>,
    matrix: Option<String>,
    transfer: Option<String>,
) -> dcpwizard_core::declared_colourspace::DeclaredColourspace {
    // ffprobe's JSON leaves out a tag the stream does not carry
    dcpwizard_core::declared_colourspace::declared_colourspace(
        primaries.as_deref().unwrap_or_default(),
        matrix.as_deref().unwrap_or_default(),
        transfer.as_deref().unwrap_or_default(),
    )
}

/// The rows a channel set, an interleaved WAV or a picture's own sound gives the
/// grid, and the lanes a map may name.
#[tauri::command]
pub async fn probe_audio_map(
    audio_path: Option<String>,
    channel_files: Option<Vec<String>>,
    embedded_sound_picture: Option<String>,
    audio_input_order: Option<String>,
    upmix: Option<String>,
) -> Result<AudioMapPanel, String> {
    let sound = match (audio_path, channel_files, embedded_sound_picture) {
        (Some(path), None, None) => MappedSound::Wav(path),
        (None, Some(files), None) => MappedSound::ChannelSet(files),
        (None, None, Some(picture)) => MappedSound::Embedded(picture),
        _ => return Err("name exactly one sound to map".into()),
    };
    audio_map_panel(sound, audio_input_order.as_deref(), upmix.as_deref())
}

// a saved alternate order stays editable beside its conflict
#[tauri::command]
pub fn input_order_field(
    upmix: Option<String>,
    channel_set: bool,
    audio_input_order: Option<String>,
) -> Result<InputOrderField, String> {
    let input_order = parse_audio_input_order(audio_input_order.as_deref())?;
    let placement = dcpwizard_core::channel_placement::ChannelPlacement {
        input_order,
        upmix: parse_upmixer(upmix.as_deref())?.is_some(),
        channel_set,
        ..Default::default()
    };
    let input_order_placer = dcpwizard_core::channel_placement::ChannelPlacer::InputOrder;
    let Some(conflict) = placement.conflict_if_set(input_order_placer) else {
        return Ok(InputOrderField {
            disabled: false,
            hint: None,
        });
    };
    if input_order == dcpwizard_core::mxf_wrap::AudioInputOrder::LrcLsRsLfe {
        return Ok(InputOrderField {
            disabled: false,
            hint: Some(format!("{}.", channel_placement_refusal(conflict))),
        });
    }
    Ok(InputOrderField {
        disabled: true,
        hint: Some(format!(
            "Not used: {}.",
            placer_in_charge(other_placer(conflict, input_order_placer))
        )),
    })
}

const STEREO_CHANNELS: usize = 2;

fn interleaved_rows(
    channels: usize,
    input_order: dcpwizard_core::mxf_wrap::AudioInputOrder,
) -> (Vec<String>, Vec<Option<String>>) {
    let layout =
        dcpwizard_core::sound_layout::SoundLayout::of_source(channels, input_order, None, None)
            .expect("a sound with no HI or VI channel named always has a layout");
    layout
        .lane_of_source_channel()
        .iter()
        .enumerate()
        .map(|(input, lane)| {
            (
                format!("Channel {}", input + 1),
                dcp_lane_name(*lane).map(str::to_string),
            )
        })
        .unzip()
}

fn audio_map_panel(
    sound: MappedSound,
    audio_input_order: Option<&str>,
    upmix: Option<&str>,
) -> Result<AudioMapPanel, String> {
    let input_order = parse_audio_input_order(audio_input_order)?;
    let upmix = parse_upmixer(upmix)?;
    let placement = dcpwizard_core::channel_placement::ChannelPlacement {
        input_order,
        upmix: upmix.is_some(),
        channel_set: matches!(sound, MappedSound::ChannelSet(_)),
        ..Default::default()
    };
    let audio_map_placer = dcpwizard_core::channel_placement::ChannelPlacer::AudioMap;
    let typed_map_conflict = placement.conflict_if_set(audio_map_placer);
    let typed_gains_off = typed_map_conflict.map(|conflict| {
        format!(
            "Typed gains are off: {}.",
            placer_in_charge(other_placer(conflict, audio_map_placer))
        )
    });
    let typed_map_refusal = typed_map_conflict.map(channel_placement_refusal);
    let lanes = dcpwizard_core::audio_map::DCP_LANE_NAMES
        .iter()
        .map(|lane| lane.to_string())
        .collect();
    let (channel_names, routes) = match sound {
        MappedSound::ChannelSet(files) => {
            let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
            dcpwizard_core::audio_route::channel_files_in_set_order(&files)
                .iter()
                .map(|(lane, path)| (file_name_of(path), dcp_lane_name(*lane).map(str::to_string)))
                .unzip()
        }
        MappedSound::Wav(path) => interleaved_rows(
            postkit::wav_io::channel_count(Path::new(&path))?,
            input_order,
        ),
        MappedSound::Embedded(picture) => {
            let picture = Path::new(&picture);
            match dcpwizard_core::audio_fallback::embedded_channel_count(picture)? {
                0 => return Err(format!("{} carries no sound", file_name_of(picture))),
                channels => interleaved_rows(channels, input_order),
            }
        }
    };
    let channels = channel_names.len();
    let Some(variant) = upmix else {
        return Ok(AudioMapPanel {
            channels,
            lanes,
            channel_names,
            auto_routes: routes,
            upmix_lanes: Vec::new(),
            upmix_description: None,
            typed_gains_off,
            typed_map_refusal,
        });
    };
    let upmix_description = if channels == STEREO_CHANNELS {
        upmix_variant_description(variant).to_string()
    } else {
        format!(
            "The upmix takes a stereo sound, and this one has {channels} channels, so the build \
             stops at the upmix."
        )
    };
    Ok(AudioMapPanel {
        channels,
        lanes,
        channel_names,
        auto_routes: vec![None; channels],
        upmix_lanes: (0..dcpwizard_core::mxf_wrap::CANONICAL_51_CHANNELS as usize)
            .filter_map(dcp_lane_name)
            .map(str::to_string)
            .collect(),
        upmix_description: Some(upmix_description),
        typed_gains_off,
        typed_map_refusal,
    })
}

// the filters postkit::upmix runs for each variant
fn upmix_variant_description(variant: postkit::upmix::Upmixer) -> &'static str {
    match variant {
        postkit::upmix::Upmixer::A => {
            "Variant A makes L and R from 1.9 to 4.8 kHz of L and R, C from 150 Hz to 1.9 kHz of \
             L plus R, LFE from L plus R below 150 Hz, and Ls and Rs from L and R above 4.8 kHz."
        }
        postkit::upmix::Upmixer::B => {
            "Variant B passes L and R through and makes C from L plus R, LFE from L plus R below \
             150 Hz, and both Ls and Rs from L minus R delayed by 20 ms."
        }
    }
}

fn channel_placer_name(placer: dcpwizard_core::channel_placement::ChannelPlacer) -> &'static str {
    match placer {
        dcpwizard_core::channel_placement::ChannelPlacer::AudioMap => "the audio mapping",
        dcpwizard_core::channel_placement::ChannelPlacer::InputOrder => {
            "the six-channel input order"
        }
        dcpwizard_core::channel_placement::ChannelPlacer::Upmix => "the stereo upmix",
        dcpwizard_core::channel_placement::ChannelPlacer::ChannelSet => "a channel set",
    }
}

fn placer_in_charge(placer: dcpwizard_core::channel_placement::ChannelPlacer) -> String {
    format!("{} places the channels itself", channel_placer_name(placer))
}

fn other_placer(
    (first, second): (
        dcpwizard_core::channel_placement::ChannelPlacer,
        dcpwizard_core::channel_placement::ChannelPlacer,
    ),
    placer: dcpwizard_core::channel_placement::ChannelPlacer,
) -> dcpwizard_core::channel_placement::ChannelPlacer {
    if first == placer {
        second
    } else {
        first
    }
}

fn channel_placement_refusal(
    (first, second): (
        dcpwizard_core::channel_placement::ChannelPlacer,
        dcpwizard_core::channel_placement::ChannelPlacer,
    ),
) -> String {
    let first = channel_placer_name(first);
    let (initial, rest) = first.split_at(1);
    format!(
        "{}{rest} and {} both decide which DCP lane each channel lands on: use one or the other",
        initial.to_uppercase(),
        channel_placer_name(second)
    )
}

fn dcp_lane_name(lane: usize) -> Option<&'static str> {
    dcpwizard_core::audio_map::DCP_LANE_NAMES
        .into_iter()
        .find(|name| dcpwizard_core::audio_route::channel_index(name) == Some(lane))
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Mono WAVs that share a name up to a channel suffix.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelGroup {
    pub prefix: String,
    pub files: Vec<ChannelFile>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelFile {
    pub path: String,
    pub lane: String,
    pub lane_index: usize,
    pub lane_in_name: bool,
}

/// Group the paths that can join a channel set by their name before the
/// channel suffix. A path that is not a mono WAV, or whose name has no
/// separator and is no channel name, is left out.
#[tauri::command]
pub async fn group_channel_files(paths: Vec<String>) -> Vec<ChannelGroup> {
    channel_groups(paths)
}

fn channel_groups(paths: Vec<String>) -> Vec<ChannelGroup> {
    let mut grouped: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for path in paths.into_iter().map(PathBuf::from) {
        let Some(prefix) = channel_set_prefix(&path) else {
            continue;
        };
        match grouped.iter_mut().find(|(name, _)| *name == prefix) {
            Some((_, files)) if files.contains(&path) => {}
            Some((_, files)) => files.push(path),
            None => grouped.push((prefix, vec![path])),
        }
    }
    grouped
        .into_iter()
        .map(|(prefix, files)| ChannelGroup {
            prefix,
            files: dcpwizard_core::audio_route::channel_files_in_set_order(&files)
                .into_iter()
                .map(|(lane_index, path)| ChannelFile {
                    lane: dcp_lane_name(lane_index)
                        .expect("every channel file lane has a name")
                        .to_string(),
                    lane_index,
                    lane_in_name: dcpwizard_core::audio_route::named_lane(&path).is_some(),
                    path: path.to_string_lossy().into_owned(),
                })
                .collect(),
        })
        .collect()
}

// the set name of a mono WAV whose name has a channel suffix separator or is a channel name
fn channel_set_prefix(path: &Path) -> Option<String> {
    let is_wav = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"));
    if !is_wav {
        return None;
    }
    let (prefix, _) = dcpwizard_core::audio_route::channel_stem(path)?;
    if dcpwizard_core::mxf_wrap::wav_channels(path).ok()? != 1 {
        return None;
    }
    Some(prefix)
}

#[derive(Serialize)]
pub struct DiskSpace {
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub percent_free: f64,
}

/// Free space on the volume holding `path`.
#[tauri::command]
pub async fn disk_space(path: String) -> Result<DiskSpace, String> {
    // the output folder is only created once the build starts, so report the
    // volume of the nearest folder that does exist
    let mut dir = PathBuf::from(&path);
    while !dir.exists() {
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => return Err(format!("no existing folder above {path}")),
        }
    }
    let (free, total) = postkit::free_space::volume_bytes(&dir)
        .map_err(|e| format!("Could not read free space: {e}"))?;
    Ok(DiskSpace {
        free_bytes: free,
        total_bytes: total,
        percent_free: if total == 0 {
            0.0
        } else {
            free as f64 * 100.0 / total as f64
        },
    })
}

/// Give a built DCP a new content title without re-encoding: the CPL is
/// rewritten with a new composition id and the essence is left alone. The folder
/// is renamed too when it is still named after the old title. Returns the
/// package path, which changes when the folder is renamed.
#[tauri::command]
pub async fn retitle_dcp(
    path: String,
    title: String,
    isdcf_naming: Option<bool>,
) -> Result<String, String> {
    let dir = PathBuf::from(&path);
    if !dcpwizard_core::package_dir::holds_dcp(&dir) {
        return Err(format!("{path} does not hold a DCP"));
    }
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err("Enter a new title".into());
    }
    let old_title = dcpwizard_core::multi_cpl::list_cpls(&dir)
        .first()
        .map(|cpl| cpl.content_title.clone())
        .ok_or_else(|| format!("No CPL found in {path}"))?;
    let title = retitled_content_title(&old_title, title, isdcf_naming.unwrap_or(false));

    let config = dcpwizard_core::edit::EditConfig {
        input: dir.clone(),
        title: Some(title.clone()),
        ..Default::default()
    };
    if dcpwizard_core::edit::edit_dcp(&config) != 0 {
        return Err(format!(
            "Could not retitle {path}. Encrypted packages are refused: every KDM is bound to the CPL id, and a retitle mints a new one."
        ));
    }

    let Some(renamed) = retitled_package_dir(&dir, &old_title, &title) else {
        return Ok(path);
    };
    let log = postkit::job_log::job_log_path(&dir)?;
    let renamed_log = postkit::job_log::job_log_path(&renamed)?;
    if renamed.exists() || renamed_log.exists() {
        return Ok(path);
    }
    std::fs::rename(&dir, &renamed)
        .map_err(|e| format!("Retitled, but could not rename the folder: {e}"))?;
    if log.exists() {
        std::fs::rename(&log, &renamed_log).map_err(|e| {
            format!(
                "Retitled and moved the package to {}, but could not rename its job log: {e}",
                renamed.display()
            )
        })?;
    }
    Ok(renamed.to_string_lossy().into_owned())
}

// with ISDCF naming on the typed title replaces the title part of the ISDCF name
fn retitled_content_title(old_title: &str, typed_title: String, isdcf_naming: bool) -> String {
    if !isdcf_naming {
        return typed_title;
    }
    dcpwizard_core::isdcf_name::retitled_isdcf_name(old_title, &typed_title).unwrap_or(typed_title)
}

fn retitled_package_dir(dir: &Path, old_title: &str, new_title: &str) -> Option<PathBuf> {
    let old_folder_name = dcpwizard_core::package_dir::package_folder_name(old_title).ok()?;
    if dir.file_name() != Some(std::ffi::OsStr::new(&old_folder_name)) {
        return None;
    }
    let new_folder_name = dcpwizard_core::package_dir::package_folder_name(new_title).ok()?;
    Some(dir.with_file_name(new_folder_name))
}

/// Delete a built DCP folder and everything in it. Refuses any folder that is
/// not a DCP, so a stale recent entry cannot take out a folder of source media.
#[tauri::command]
pub async fn delete_dcp(app: AppHandle, path: String) -> Result<(), String> {
    let dir = PathBuf::from(&path);
    if !dir.exists() {
        return Err(format!("{path} no longer exists"));
    }
    if !dcpwizard_core::package_dir::holds_dcp(&dir) {
        return Err(format!("{path} does not hold a DCP, refusing to delete it"));
    }
    let queue = app.state::<JobQueue>();
    if queue.is_building_into(&dir) {
        return Err(format!(
            "A build is writing into {path}. Cancel it before deleting."
        ));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("Could not delete {path}: {e}"))
}

#[tauri::command]
pub async fn cancel_job(app: AppHandle, job_id: u64) -> Result<(), String> {
    let queue = app.state::<JobQueue>();
    let cancelled = queue.cancel(job_id);
    // a queued job leaves the queue here and the worker never reports it
    let left_the_queue = cancelled
        && queue
            .get(job_id)
            .is_some_and(|job| job.state == postkit::job_queue::JobState::Cancelled);
    if left_the_queue {
        emit_progress(&app, job_id, "cancelled", "", 0, 0, 0.0, 0.0, None);
    }
    Ok(())
}

#[tauri::command]
pub async fn move_job(
    app: AppHandle,
    job_id: u64,
    before_job_id: Option<u64>,
) -> Result<bool, String> {
    Ok(app.state::<JobQueue>().move_before(job_id, before_job_id))
}

#[tauri::command]
pub async fn pause_job(app: AppHandle) -> Result<(), String> {
    app.state::<JobQueue>().pause();
    Ok(())
}

#[tauri::command]
pub async fn resume_job(app: AppHandle) -> Result<(), String> {
    app.state::<JobQueue>().resume();
    Ok(())
}

#[tauri::command]
pub async fn list_jobs(app: AppHandle) -> Vec<postkit::job_queue::JobInfo> {
    app.state::<JobQueue>().snapshot()
}

// ─── Version File (supplemental DCP) ───────────────────────────────────────

// One reel replacement from the GUI. Empty strings mean "reference the OV".
#[derive(Deserialize)]
pub struct VfReplacementInput {
    reel_number: u32,
    picture: Option<String>,
    sound: Option<String>,
}

#[tauri::command]
pub async fn create_vf(
    ov_dir: String,
    output_dir: String,
    title: Option<String>,
    replacements: Vec<VfReplacementInput>,
) -> Result<String, String> {
    let path_opt = |s: Option<String>| s.filter(|p| !p.is_empty()).map(PathBuf::from);
    let replacement_reels: Vec<dcpwizard_core::vf::ReplacementReel> = replacements
        .into_iter()
        .map(|r| dcpwizard_core::vf::ReplacementReel {
            reel_number: r.reel_number,
            picture: path_opt(r.picture),
            sound: path_opt(r.sound),
            subtitle: None,
            ccap: None,
        })
        .collect();

    if !replacement_reels
        .iter()
        .any(|r| r.picture.is_some() || r.sound.is_some())
    {
        return Err("Add at least one replacement reel with a picture or sound".into());
    }

    let config = dcpwizard_core::vf::VfConfig {
        ov_dir: PathBuf::from(&ov_dir),
        vf_dir: PathBuf::from(&output_dir),
        title: title.unwrap_or_default(),
        replacement_reels,
        subtitle_language: String::new(),
        subtitle_opts: dcpwizard_core::subtitle::SubtitleOptions::default(),
        signer: None,
    };

    let package_dir = dcpwizard_core::vf::new_vf_package_dir(&config)?;
    // create_vf does blocking IO (mxf wrap, hashing), keep it off the async runtime.
    let code = tokio::task::spawn_blocking(move || dcpwizard_core::vf::create_vf(&config))
        .await
        .map_err(|e| format!("VF task panicked: {e}"))?;

    if code == 0 {
        Ok(package_dir.to_string_lossy().into_owned())
    } else {
        Err(format!(
            "VF creation failed (rc={code}); see log for details"
        ))
    }
}

// ─── Queue worker ──────────────────────────────────────────────────────────

async fn run_queue_worker(app: AppHandle) {
    loop {
        let job = app.state::<JobQueue>().take_next();

        let Some(job) = job else {
            app.state::<JobQueue>().clear_current();
            break;
        };

        app.state::<JobQueue>().start(&job);

        let job_started = Instant::now();
        let result = tokio::task::spawn_blocking({
            let app = app.clone();
            let job = job.clone();
            move || run_job(&app, &job)
        })
        .await;

        let queue = app.state::<JobQueue>();
        let elapsed_secs = job_started.elapsed().as_secs_f64();
        match result {
            Ok(Ok(_)) => {
                queue.finish(&job, postkit::job_queue::JobState::Completed, "");
                emit_progress(
                    &app,
                    job.id,
                    "done",
                    "Complete",
                    0,
                    0,
                    0.0,
                    elapsed_secs,
                    Some(100.0),
                );
            }
            Ok(Err(e)) => {
                let cancelled = queue.is_cancelled();
                let state = if cancelled {
                    postkit::job_queue::JobState::Cancelled
                } else {
                    postkit::job_queue::JobState::Failed
                };
                queue.finish(&job, state, &e);
                let stage = if cancelled { "cancelled" } else { "error" };
                emit_progress(&app, job.id, stage, &e, 0, 0, 0.0, elapsed_secs, None);
            }
            // a panic leaves no error event, so the panel would wait forever
            Err(e) => {
                queue.finish(
                    &job,
                    postkit::job_queue::JobState::Failed,
                    &format!("Build panicked: {e}"),
                );
                emit_progress(
                    &app,
                    job.id,
                    "error",
                    &format!("Build panicked: {e}"),
                    0,
                    0,
                    0.0,
                    elapsed_secs,
                    None,
                );
            }
        }

        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

// ─── Job execution ─────────────────────────────────────────────────────────

fn log_to(log_file: &Arc<Mutex<std::fs::File>>, msg: &str) {
    eprintln!("[pipeline] {msg}");
    let _ = writeln!(log_file.lock().unwrap(), "{msg}");
}

const SECONDS_PER_MINUTE: u64 = 60;

/// One `[TIMING]` line for the job log, sitting alongside the `[ENCODE]` and
/// `[PACKAGE]` lines the same stage writes.
fn format_stage_timing(stage: &str, duration: std::time::Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "[TIMING] {stage} took {}m{}s",
        seconds / SECONDS_PER_MINUTE,
        seconds % SECONDS_PER_MINUTE
    )
}

/// The `[TIMING]` line naming where the time inside an encode went, when measured.
fn format_encode_breakdown(progress: &postkit::pipeline::PipelineProgress) -> Option<String> {
    let measured = progress.decode_wait_secs > 0.0
        || progress.prepare_secs > 0.0
        || progress.encode_secs > 0.0
        || progress.write_secs > 0.0;
    measured.then(|| format!("[TIMING] encode breakdown: {}", progress.phase_breakdown()))
}

fn parse_audio_input_order(
    value: Option<&str>,
) -> Result<dcpwizard_core::mxf_wrap::AudioInputOrder, String> {
    match value.unwrap_or("dcp") {
        "dcp" => Ok(dcpwizard_core::mxf_wrap::AudioInputOrder::Canonical51),
        "lrc-ls-rs-lfe" => Ok(dcpwizard_core::mxf_wrap::AudioInputOrder::LrcLsRsLfe),
        other => Err(format!("Unknown audio input order: {other}")),
    }
}

/// Panel resolution keys and the CPL container they stand for. scope/flat/full
/// are distinct containers, not just 2K vs 4K.
const RESOLUTION_CONTAINERS: [(&str, u32, u32); 6] = [
    ("2k-scope", 2048, 858),
    ("2k-flat", 1998, 1080),
    ("2k-full", 2048, 1080),
    ("4k-scope", 4096, 1716),
    ("4k-flat", 3996, 2160),
    ("4k-full", 4096, 2160),
];

/// What `container_of` answers for a resolution key that names no container,
/// which is the panel's "Auto (from source)".
const NO_CONTAINER: (u32, u32) = (0, 0);

fn container_of(resolution: &str) -> (u32, u32) {
    RESOLUTION_CONTAINERS
        .iter()
        .find(|(key, _, _)| *key == resolution)
        .map(|(_, width, height)| (*width, *height))
        .unwrap_or(NO_CONTAINER)
}

/// The raster a job's picture has to land on. Choosing a container in the panel
/// is choosing the coded raster, so the picture is scaled onto the container
/// itself; the container fill only decides whether the source is cropped to the
/// container's aspect or letterboxed inside it.
fn job_geometry(job: &JobConfig) -> dcpwizard_core::source_picture::EncodeGeometry {
    geometry_for_resolution(&job.resolution)
}

fn geometry_for_resolution(resolution: &str) -> dcpwizard_core::source_picture::EncodeGeometry {
    let container = container_of(resolution);
    let named = (container != NO_CONTAINER).then_some(container);
    dcpwizard_core::source_picture::EncodeGeometry {
        forced_raster: named,
        container: named,
    }
}

/// The picture processing a job asks for, planned against the source it decodes.
fn resolve_job_picture(
    job: &JobConfig,
    source: &std::path::Path,
) -> Result<dcpwizard_core::source_picture::ResolvedPicture, String> {
    let info = dcpwizard_core::probe::probe_video(source)
        .ok_or_else(|| format!("cannot read the size of {}", source.display()))?;
    // codestreams are wrapped as they are
    if dcpwizard_core::preflight::is_precompressed(postkit::encode::detect_input_type(source)) {
        let processing = postkit::picture_processing::PictureProcessing::default();
        let plan = processing.plan(info.raster())?;
        return Ok(dcpwizard_core::source_picture::ResolvedPicture {
            encode_width: plan.output_width,
            encode_height: plan.output_height,
            processing,
            plan,
        });
    }
    dcpwizard_core::source_picture::resolve_picture(
        &job.picture,
        source,
        info.raster(),
        &job_geometry(job),
        dcpwizard_core::source_picture::is_image_sequence_directory(source),
    )
}

fn resolution_key_of(width: u32, height: u32) -> Option<&'static str> {
    RESOLUTION_CONTAINERS
        .iter()
        .find(|(_, w, h)| *w == width && *h == height)
        .map(|(key, _, _)| *key)
}

fn parse_upmixer(value: Option<&str>) -> Result<Option<postkit::upmix::Upmixer>, String> {
    match value.unwrap_or("") {
        "" | "none" => Ok(None),
        "a" => Ok(Some(postkit::upmix::Upmixer::A)),
        "b" => Ok(Some(postkit::upmix::Upmixer::B)),
        other => Err(format!("Unknown upmix variant '{other}' (use a or b)")),
    }
}

/// The create panel's HDR controls, before validation.
// what the HDR source selector reads when the master's own tags decide
const AUTO_HDR_SOURCE: &str = "auto";

struct HdrPanelOptions {
    dci: bool,
    // the master's own grade when the selector is left on auto
    source: Option<String>,
    peak_nits: Option<f32>,
    lut: Option<String>,
    already_pq: bool,
    allow_generic_tonemap: bool,
}

/// Resolve the HDR controls into the source colour the encoder gets, rejecting
/// the combinations the CLI rejects before an encode starts. A DCI HDR package
/// only leaves here with a source that never sees the X'Y'Z' transform, so PQ
/// signaling can never end up over transformed frames.
fn resolve_hdr(
    panel: &HdrPanelOptions,
    video: &Path,
    frame_rate: u32,
    bandwidth: u32,
    stereoscopic: bool,
    splits_reels: bool,
    versions: bool,
) -> Result<postkit::encode::SourceColour, String> {
    use dcpwizard_core::hdr;
    use postkit::encode::SourceColour;

    let lut = panel
        .lut
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty());
    let grade = panel
        .source
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != AUTO_HDR_SOURCE);
    let source_paths = [
        lut.is_some(),
        panel.already_pq,
        panel.allow_generic_tonemap,
        grade.is_some(),
    ]
    .into_iter()
    .filter(|set| *set)
    .count();
    if source_paths > 1 {
        return Err(
            "Choose one HDR source path: an HDR grade, an HDR-to-DCI LUT, an already-PQ source, or generic tone mapping".into(),
        );
    }
    if let Some(name) = grade.filter(|_| !panel.dci) {
        return Err(format!(
            "An HDR source of {name} only names the grade a DCI HDR package is authored from: turn DCI HDR on"
        ));
    }
    if panel.allow_generic_tonemap && panel.dci {
        return Err(
            "The generic tone map lands on SDR, which is not an HDR grade to signal: turn DCI HDR off or drop the tone map".into(),
        );
    }

    let source_colour = match (lut, panel.already_pq) {
        (Some(path), _) => {
            let path = PathBuf::from(path);
            if !path.is_file() {
                return Err(format!("HDR-to-DCI LUT not found: {}", path.display()));
            }
            SourceColour::DciLut(path)
        }
        (None, true) => SourceColour::AlreadyPq,
        (None, false) => SourceColour::DisplayRgb,
    };

    if !panel.dci {
        return Ok(source_colour);
    }
    // the master's own grade is the third path to PQ, read from its colour tags
    // when the panel names none
    let source_colour = if source_colour == SourceColour::DisplayRgb {
        let format = match grade {
            Some(name) => Some(
                dcpwizard_core::hdr::HdrSourceFormat::parse(name)
                    .ok_or_else(|| format!("Unknown HDR source '{name}'"))?,
            ),
            None => None,
        };
        dcpwizard_core::hdr::plan_hdr_dcdm(video, format, panel.peak_nits)?
    } else {
        source_colour
    };
    if bandwidth > hdr::HDR_MAX_MBPS {
        return Err(format!(
            "DCI HDR caps the codestream at {} bytes/frame ({} Mbit/s at {frame_rate} fps): lower the bandwidth from {bandwidth}",
            hdr::hdr_codestream_byte_cap(frame_rate),
            hdr::HDR_MAX_MBPS
        ));
    }
    if stereoscopic {
        return Err("DCI HDR is not supported for stereoscopic (3D) DCPs".into());
    }
    if splits_reels {
        return Err("DCI HDR is not supported with reel splitting".into());
    }
    if versions {
        return Err("DCI HDR is not supported with a versions manifest".into());
    }
    Ok(source_colour)
}

/// What a detected HDR source needs before the J2K encode.
#[derive(Debug, PartialEq, Eq)]
enum HdrSourceStep {
    EncodeDirectly,
    TonemapToSdr,
}

/// Mirrors the CLI: an HDR source reaches the encoder as its own DCI HDR grade,
/// through an HDR-to-DCI LUT, or as already-PQ essence, and anything else needs
/// the generic tone map opt-in. The tone map lands on SDR, so it is unreachable
/// for any of those three.
fn plan_hdr_source(
    hdr_type: postkit::dolby_vision::HdrType,
    source_colour: &postkit::encode::SourceColour,
    allow_generic_tonemap: bool,
) -> Result<HdrSourceStep, String> {
    use postkit::dolby_vision::HdrType;

    // a wide-gamut source is display RGB too, so an HDR file labelled that way
    // still has to name how it reaches DCI
    if hdr_type == HdrType::Sdr || !source_colour.is_display_rgb() {
        return Ok(HdrSourceStep::EncodeDirectly);
    }
    if allow_generic_tonemap {
        return Ok(HdrSourceStep::TonemapToSdr);
    }
    Err(format!(
        "Source is {hdr_type:?}: turn DCI HDR on, choose an HDR-to-DCI LUT, mark it already PQ, or allow generic tone mapping"
    ))
}

/// Hand the encoder a source it can compress honestly: the file itself, or the
/// generic tone map's SDR conversion when the panel opted into it.
fn prepare_hdr_input(
    source: &std::path::Path,
    job: &JobConfig,
    tonemapped: PathBuf,
    log: impl Fn(&str),
) -> Result<PathBuf, String> {
    let hdr_type = dcpwizard_core::dolby_vision::detect_hdr_type(source);
    match plan_hdr_source(hdr_type, &job.source_colour, job.allow_generic_hdr_tonemap)? {
        HdrSourceStep::EncodeDirectly => Ok(source.to_path_buf()),
        HdrSourceStep::TonemapToSdr => {
            log(&format!(
                "[ENCODE] Generic FFmpeg tone map of a {hdr_type:?} source. It is not a delivery transform."
            ));
            if let Some(parent) = tonemapped.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let code = dcpwizard_core::dolby_vision::convert_hdr(
                source,
                postkit::dolby_vision::HdrType::Sdr,
                &tonemapped,
            );
            if code != 0 {
                return Err(format!("HDR tone mapping failed (rc={code})"));
            }
            Ok(tonemapped)
        }
    }
}

fn parse_split_timecodes(spec: &str, fps: u32) -> Result<Vec<u64>, String> {
    let mut frames = Vec::new();
    for timecode in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        frames.push(dcpwizard_core::reel::parse_timecode(timecode, fps)?);
    }
    if frames.is_empty() {
        return Err("Split timecodes need at least one HH:MM:SS or HH:MM:SS:FF entry".into());
    }
    Ok(frames)
}

/// Read and validate a versions manifest. An absent or empty path keeps the
/// single-CPL path.
fn load_version_specs(
    path: Option<&str>,
) -> Result<Vec<dcpwizard_core::versions::VersionSpec>, String> {
    match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => dcpwizard_core::versions::load_versions(std::path::Path::new(p)),
        None => Ok(Vec::new()),
    }
}

/// Reel boundaries in frames: the panel's timecodes, or the source's chapter
/// marks when the panel asked to split at chapters.
fn resolve_reel_splits(job: &JobConfig, fps: u32) -> Result<Vec<u64>, String> {
    if !job.split_chapters {
        return Ok(job.reel_split_frames.clone());
    }
    let probe = std::process::Command::new("ffprobe")
        .args(["-v", "quiet", "-print_format", "json", "-show_chapters"])
        .arg(&job.video_path)
        .output()
        .map_err(|e| format!("failed to run ffprobe: {e}"))?;
    if !probe.status.success() {
        return Err("ffprobe failed to read chapters".into());
    }
    dcpwizard_core::reel::parse_chapter_starts(&String::from_utf8_lossy(&probe.stdout), fps)
}

// Frame rate drives both the J2K encode (video demux rate) and the CPL.
fn frame_rate_of(framerate: &str) -> (u32, u32) {
    let numerator = framerate.parse().unwrap_or(DEFAULT_FRAME_RATE.1);
    (numerator, FRAME_RATE_DENOMINATOR)
}

// Auto packages at the DCP rate the source's own rate maps to, as create does
fn framerate_from_source(framerate: String, source_rate: Option<(u32, u32)>) -> String {
    match source_rate {
        Some((fps_num, fps_den)) if framerate == AUTO_FRAME_RATE => {
            dcpwizard_core::hfr::source_rate_to_dcp(fps_num, fps_den)
                .0
                .to_string()
        }
        _ => framerate,
    }
}

fn count_frames(j2k_dir: &std::path::Path) -> u64 {
    std::fs::read_dir(j2k_dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .count() as u64
        })
        .unwrap_or(0)
}

/// Create-time audio processing: filename channel routing of mono WAVs, then
/// stereo-to-5.1 upmix, then the picture/sound delay, then loudness
/// normalization, then the 1000/1001 pull-up the conform asks for.
/// Same order as the CLI create path. Intermediates go under `<output>/audio_work`.
fn prepare_audio(
    job: &JobConfig,
    conform: dcpwizard_core::hfr::SourceConform,
    output: &std::path::Path,
    log: impl Fn(&str),
) -> Result<Option<PathBuf>, String> {
    let work_dir = output.join("audio_work");
    let mut audio_path = job
        .audio_path
        .as_ref()
        .filter(|a| !a.is_empty())
        .map(PathBuf::from);

    // no sound named: the picture source's own track is the sound, and enters
    // here so everything below applies to it as it would to a named WAV
    if audio_path.is_none() && job.audio_channel_files.is_none() && !job.ignore_source_sound {
        log("[AUDIO] No sound file named: extracting the source's own audio");
        if let Some(extracted) =
            dcpwizard_core::audio_fallback::extract_embedded_audio(&job.video_path, &work_dir)?
        {
            log("[AUDIO] Using the source's own audio");
            audio_path = Some(extracted);
        }
    }

    // the map places every channel by hand, so it runs before anything that
    // moves channels for it
    if let (Some(spec), Some(input), None) = (
        job.audio_map.as_deref(),
        &audio_path,
        &job.audio_channel_files,
    ) {
        audio_path = Some(map_audio(spec, input, &work_dir, &log)?);
    }

    if let Some(files) = job.audio_channel_files.as_deref() {
        std::fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;
        let routed = work_dir.join("routed.wav");
        let applied =
            dcpwizard_core::audio_route::mix_channel_set(files, job.audio_map.as_deref(), &routed)?;
        log("[AUDIO] Routed the channel set by filename");
        log_clipped_samples(&applied.report, &log);
        audio_path = Some(routed);
    }

    if let (Some(variant), Some(input)) = (job.upmix, &audio_path) {
        std::fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;
        let out = work_dir.join("upmix.wav");
        postkit::upmix::upmix_wav(variant, input, &out).map_err(|e| e.to_string())?;
        log("[AUDIO] Upmixed stereo to 5.1");
        audio_path = Some(out);
    }

    if let (true, Some(input)) = (job.audio_delay_ms != 0, &audio_path) {
        std::fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;
        let out = work_dir.join("delayed.wav");
        audio_path = Some(dcpwizard_core::audio_adjust::apply_delay(
            input,
            &out,
            job.audio_delay_ms,
        )?);
        log(&format!(
            "[AUDIO] Delayed the sound by {}ms against the picture",
            job.audio_delay_ms
        ));
    }

    if let (true, Some(input)) = (conform.audio_pull_up, &audio_path) {
        std::fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;
        let out = work_dir.join("pullup.wav");
        dcpwizard_core::hfr::audio_pull_up(input, &out)?;
        log("[AUDIO] Applied the 1000/1001 audio pull-up");
        audio_path = Some(out);
    }

    Ok(audio_path)
}

fn map_audio(
    spec: &str,
    input: &Path,
    work_dir: &Path,
    log: &impl Fn(&str),
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(work_dir).map_err(|e| e.to_string())?;
    let mapped = work_dir.join("mapped.wav");
    let applied = dcpwizard_core::audio_map::apply_audio_map(spec, input, &mapped)?;
    log(&format!(
        "[AUDIO] Map: {} channels to {} over {} frames{}",
        applied.report.input_channels,
        applied.report.output_channels,
        applied.report.frames,
        if applied.pure_routing {
            ", bit-exact routing"
        } else {
            ""
        }
    ));
    log_clipped_samples(&applied.report, log);
    Ok(mapped)
}

fn log_clipped_samples(report: &postkit::audio_mix_matrix::MixReport, log: &impl Fn(&str)) {
    if report.clipped_samples > 0 {
        log(&format!(
            "[AUDIO] Map clipped {} sample(s): lower the cell gains",
            report.clipped_samples
        ));
    }
}

fn job_source_rate(job: &JobConfig) -> Option<(u32, u32)> {
    match &job.timeline {
        Some(timeline) => Some((timeline.fps.numerator, timeline.fps.denominator)),
        None => job.source.as_ref().map(|info| (info.fps_num, info.fps_den)),
    }
}

fn job_conform(job: &JobConfig) -> dcpwizard_core::hfr::SourceConform {
    let (fps_num, _) = frame_rate_of(&job.framerate);
    job_source_rate(job)
        .map(|(numerator, denominator)| {
            dcpwizard_core::hfr::conform_source_to_dcp(numerator, denominator, fps_num)
        })
        .unwrap_or_default()
}

// the timeline's joined sound goes through the sound steps where a picked sound file would
fn job_with_timeline_sound(job: &JobConfig, sound: Option<PathBuf>) -> JobConfig {
    JobConfig {
        audio_path: sound.map(|path| path.to_string_lossy().into_owned()),
        ignore_source_sound: true,
        ..job.clone()
    }
}

// a channel set stands in for the timeline's sound track, cut or filled to the timeline's length
fn prepare_timeline_channel_set(
    job: &JobConfig,
    timeline: &postkit::timeline::Timeline,
    conform: dcpwizard_core::hfr::SourceConform,
    output: &Path,
    log: impl Fn(&str),
) -> Result<Option<PathBuf>, String> {
    let (fps_num, _) = frame_rate_of(&job.framerate);
    prepare_audio(&job_with_timeline_sound(job, None), conform, output, log)?
        .map(|sound| trim_sound(job, &sound, output, timeline.total_frames(), fps_num))
        .transpose()
}

// with a window the fade runs after its cut, without one the codestreams are trimmed afterwards
fn job_video_fade_filter(
    job: &JobConfig,
    window: Option<postkit::encode::FrameRange>,
    fps: postkit::encode::FrameRate,
) -> Result<Option<String>, String> {
    if job.still_length_frames > 0 || !job.fades_picture() {
        return Ok(None);
    }
    let source_frames = job
        .source
        .as_ref()
        .map(|info| u64::from(info.total_frames))
        .filter(|total| *total > 0)
        .ok_or("Video fades need the length of the picture, which could not be read")?;
    let position = match window {
        Some(_) => dcpwizard_core::audio_adjust::FadeFilterPosition::AfterTrim,
        None => dcpwizard_core::audio_adjust::FadeFilterPosition::BeforeTrim,
    };
    dcpwizard_core::audio_adjust::video_fade_filter(
        job.video_fade_in_seconds,
        job.video_fade_out_seconds,
        &dcpwizard_core::audio_adjust::TrimmedPicture {
            source_frames,
            trim_start_frames: job.trim_start_frames,
            trim_end_frames: job.trim_end_frames,
            fps: fps.as_f64(),
        },
        position,
    )
}

/// The burn a job asks for, rebuilt from the cue file. `submit_job` already
/// proved the file parses, so a failure here is a file that changed underneath.
fn job_subtitle_burn(
    job: &JobConfig,
    fps: postkit::encode::FrameRate,
) -> Result<Option<std::sync::Arc<postkit::subtitle_raster::SubtitleBurn>>, String> {
    let Some(path) = job.burn_subtitle.as_deref() else {
        return Ok(None);
    };
    dcpwizard_core::subtitle::prepare_subtitle_burn(
        Path::new(path),
        job.burn_subtitle_font.as_deref().map(Path::new),
        fps,
        &job.burn_style,
    )
    .map(Some)
}

/// Build a still's frame directory, linking frames wherever the picture holds.
#[allow(clippy::too_many_arguments)]
fn encode_still(
    job: &JobConfig,
    fps: postkit::encode::FrameRate,
    picture: &dcpwizard_core::source_picture::ResolvedPicture,
    encode_threads: u32,
    cancel: &Arc<AtomicBool>,
    pause: &AtomicBool,
    on_progress: impl Fn(&postkit::pipeline::PipelineProgress),
    log: impl Fn(&str),
) -> Result<postkit::pipeline::EncodeResult, String> {
    let started = std::time::Instant::now();
    let j2k_dir = job.output_dir.join("j2k");
    let route = dcpwizard_core::encode::xyz_route(job.source_colourspace)?;
    postkit::still::build_still_frames_with_fades(
        &postkit::still::StillHold {
            image: &job.video_path,
            frames: job.still_length_frames,
            fps,
            width: picture.encode_width,
            height: picture.encode_height,
            filters: &picture.plan.filters,
            xyz_source_gamma: route.compressor_xyz_source_gamma(),
            rsiz: postkit::encode::default_rsiz(),
            encode_threads,
            colour_transform: route.frame_transform()?,
            burn: job_subtitle_burn(job, fps)?,
            watermark: None,
            out_dir: &j2k_dir,
        },
        postkit::still::StillFades {
            fade_in_seconds: job.video_fade_in_seconds,
            fade_out_seconds: job.video_fade_out_seconds,
        },
        cancel,
        pause,
        |progress| on_progress(&progress.into()),
    )?;
    log(&format!(
        "[ENCODE] Still held for {} frame(s) at {}x{}",
        job.still_length_frames, picture.encode_width, picture.encode_height
    ));
    Ok(postkit::pipeline::EncodeResult {
        j2k_dir,
        frames_encoded: job.still_length_frames,
        elapsed_secs: started.elapsed().as_secs_f64(),
        picture_findings: postkit::picture_findings::PictureFindings::default(),
    })
}

fn encode_job_timeline(
    job: &JobConfig,
    timeline: &postkit::timeline::Timeline,
    options: &postkit::pipeline::EncodeRunOptions,
    cancel: &Arc<AtomicBool>,
    pause: &Arc<AtomicBool>,
    on_progress: impl Fn(&postkit::pipeline::PipelineProgress),
    on_log: impl Fn(&str),
) -> Result<dcpwizard_core::timeline_build::MaterialisedTimeline, String> {
    let composition = dcpwizard_core::timeline_build::CompositionPicture::resolve(
        timeline,
        &job.picture,
        &job_geometry(job),
    )?;
    on_log(&format!(
        "[ENCODE] {} clips onto {}x{}",
        timeline.clips.len(),
        composition.raster.0,
        composition.raster.1
    ));
    let sound = match job.audio_channel_files {
        Some(_) => dcpwizard_core::timeline_build::TimelineSound::FromChannelSet,
        None => dcpwizard_core::timeline_build::TimelineSound::FromSoundTrack,
    };
    dcpwizard_core::timeline_build::materialise(
        timeline,
        sound,
        &job.output_dir,
        options,
        &composition,
        cancel,
        pause,
        on_progress,
        &on_log,
    )
}

/// The window the encode is given so only the kept frames are ever compressed,
/// or None when nothing is trimmed, the picture is not encoded here, or the
/// source was never probed for a length.
fn job_encode_window(
    job: &JobConfig,
    encode_input: &std::path::Path,
) -> Result<Option<postkit::encode::FrameRange>, String> {
    if job.trim_start_frames + job.trim_end_frames == 0 {
        return Ok(None);
    }
    // without a probed length the kept frames are counted off the encode, the
    // way they always were
    let Some(total) = job
        .source
        .as_ref()
        .map(|info| u64::from(info.total_frames))
        .filter(|total| *total > 0)
    else {
        return Ok(None);
    };
    let kept =
        dcpwizard_core::trim::kept_frames(total, job.trim_start_frames, job.trim_end_frames)?;
    Ok(dcpwizard_core::trim::encode_window(
        encode_input,
        job.trim_start_frames,
        kept,
    ))
}

/// Trim the sound to the kept window, and the encoded frames too when `window`
/// says the encoder was not given it. Hands both back unchanged when no trim was
/// asked for.
fn apply_trim(
    job: &JobConfig,
    j2k_dir: &std::path::Path,
    output: &std::path::Path,
    audio: Option<PathBuf>,
    fps: u32,
    window: Option<postkit::encode::FrameRange>,
) -> Result<(PathBuf, Option<PathBuf>), String> {
    if job.trim_start_frames + job.trim_end_frames == 0 {
        return Ok((j2k_dir.to_path_buf(), audio));
    }
    let (picture, kept) = match window {
        Some(window) => (j2k_dir.to_path_buf(), window.frame_count),
        None => {
            let trimmed = output.join("j2k_trimmed");
            let kept = dcpwizard_core::trim::link_trimmed_frames(
                j2k_dir,
                job.trim_start_frames,
                job.trim_end_frames,
                &trimmed,
            )?;
            (trimmed, kept)
        }
    };
    let audio = audio
        .map(|input| trim_sound(job, &input, output, kept, fps))
        .transpose()?;
    Ok((picture, audio))
}

fn trim_sound(
    job: &JobConfig,
    input: &Path,
    output: &Path,
    kept: u64,
    fps: u32,
) -> Result<PathBuf, String> {
    let out = output.join("audio_work").join("trimmed.wav");
    std::fs::create_dir_all(out.parent().unwrap()).map_err(|e| e.to_string())?;
    dcpwizard_core::trim::trim_wav(input, job.trim_start_frames, kept, fps, &out)?;
    Ok(out)
}

// the loudness target or the gain, then the fades, after the trim
fn finish_sound(
    job: &JobConfig,
    input: &Path,
    output: &Path,
    log: impl Fn(&str),
) -> Result<PathBuf, String> {
    let finish = postkit::audio_adjust::SoundFinish::from_typed(
        job.audio_adjust(),
        job.loudness_target.as_deref(),
        job.true_peak_ceiling,
    )?;
    postkit::audio_adjust::finish_kept_sound(input, &output.join("audio_work"), &finish, |line| {
        log(&format!("[AUDIO] {line}"))
    })
}

fn build_dcp_config(
    job: &JobConfig,
    j2k_dir: PathBuf,
    right_eye_dir: Option<PathBuf>,
    audio_path: Option<PathBuf>,
    sound_layout: Option<dcpwizard_core::sound_layout::SoundLayout>,
    reel_split_frames: Vec<u64>,
) -> dcpwizard_core::dcp::DcpConfig {
    let standard = standard_of(&job.standard);
    let (container_width, container_height) = container_of(&job.resolution);
    let resolution = if container_width == 0 && container_height == 0 {
        dcpwizard_core::cpl::picture_geometry(&j2k_dir, 0, 0)
            .map(|geometry| {
                dcpwizard_core::Resolution::for_raster(
                    geometry.stored_width,
                    geometry.stored_height,
                )
            })
            .unwrap_or_else(|_| resolution_of(&job.resolution))
    } else {
        resolution_of(&job.resolution)
    };
    let content_type = content_type_of(&job.content_kind);

    let (frame_rate_num, frame_rate_den) = frame_rate_of(&job.framerate);

    // after a trim, j2k_dir holds exactly the frames that survived it, which is
    // the window the timed text has to be clamped to
    let kept_after_trim = if job.trim_start_frames + job.trim_end_frames > 0 {
        dcpwizard_core::trim::frame_count(&j2k_dir)
    } else {
        0
    };

    dcpwizard_core::dcp::DcpConfig {
        title: job.title.clone(),
        standard,
        resolution,
        container_width,
        container_height,
        content_type,
        output_dir: job.output_dir.clone(),
        frame_rate_num,
        frame_rate_den,
        max_bitrate_mbps: job.bandwidth,
        encrypt: job.encrypt,
        key_out: job.key_out.as_ref().map(PathBuf::from),
        stereo_3d: right_eye_dir.is_some(),
        right_eye_dir,
        j2k_dir: Some(j2k_dir),
        audio_path,
        audio_input_order: job.audio_input_order,
        audio_channels: job.audio_channels,
        atmos_path: job.atmos.as_ref().map(PathBuf::from),
        subtitle_path: job.subtitle.as_ref().map(PathBuf::from),
        subtitle_language: job.subtitle_language.clone(),
        additional_subtitle_languages: job.additional_subtitle_languages.clone(),
        subtitle_opts: job_subtitle_options(job),
        ccap_path: job.ccap.as_ref().map(PathBuf::from),
        ccap_language: job.ccap_language.clone(),
        pad_head: job.pad_head.clone(),
        pad_tail: job.pad_tail.clone(),
        pad_color: job.pad_color.clone(),
        source_trim: if job.timed_text_ignores_trim {
            dcpwizard_core::subtitle::SourceTrim::default()
        } else {
            dcpwizard_core::subtitle::SourceTrim {
                start_frames: job.trim_start_frames,
                kept_frames: kept_after_trim,
            }
        },
        reel_length_minutes: job.reel_length_minutes,
        reel_split_frames,
        markers: job.markers.clone(),
        sign_language_lang: job.sign_language_tag.clone(),
        sound_layout,
        hdr_dci: job.hdr_dci,
        version_number: job.composition_metadata.version_number,
        chain: job.composition_metadata.chain.clone(),
        distributor: job.composition_metadata.distributor.clone(),
        // a blank facility name keeps writing the ISDCF facility code from Settings
        facility: job
            .composition_metadata
            .facility
            .clone()
            .or_else(|| job.facility.clone()),
        luminance: job.composition_metadata.luminance.clone(),
        audio_language: job
            .naming
            .audio_language
            .clone()
            .filter(|tag| !tag.is_empty()),
        ratings: ratings_of(&job.naming.ratings),
        content_versions: content_versions_of(job.naming.content_versions.as_deref()),
        head_items: job.head_items.clone(),
        tail_items: job.tail_items.clone(),
        signer: job_signer(job),
        ..Default::default()
    }
}

struct JobCodestreamBytes {
    target: Option<u64>,
    cap: u64,
}

fn job_codestream_bytes(job: &JobConfig) -> JobCodestreamBytes {
    let (fps_num, _) = frame_rate_of(&job.framerate);
    let stereoscopic = job.right_eye.is_some();
    let bandwidth_bytes =
        dcpwizard_core::encode::video_codestream_byte_cap(fps_num, job.bandwidth, stereoscopic);
    let dci_cap =
        dcpwizard_core::encode::dci_codestream_byte_cap_per_eye(fps_num, job.hdr_dci, stereoscopic);
    JobCodestreamBytes {
        // only video input carries a bandwidth, an image or J2K sequence has none
        target: job.source.as_ref().map(|_| bandwidth_bytes),
        // under a PSNR target the bandwidth is a ceiling per frame rather than what
        // the allocation aims at
        cap: match job.quality_psnr {
            Some(_) => dci_cap.min(bandwidth_bytes),
            None => dci_cap,
        },
    }
}

fn timeline_encode_options(
    job: &JobConfig,
    preferences: &dcpwizard_core::preferences::Preferences,
) -> postkit::pipeline::EncodeRunOptions {
    let (fps_num, fps_den) = frame_rate_of(&job.framerate);
    let codestream_bytes = job_codestream_bytes(job);
    postkit::pipeline::EncodeRunOptions {
        compression_ratio: dcpwizard_core::encode::DEFAULT_COMPRESSION_RATIO,
        target_codestream_bytes: codestream_bytes.target,
        quality_psnr: job.quality_psnr,
        fps: postkit::encode::FrameRate::new(fps_num, fps_den),
        read_source_at: job_conform(job).read_source_at,
        source_colour: job.source_colour.clone(),
        codestream_byte_cap: Some(codestream_bytes.cap),
        rsiz: postkit::encode::default_rsiz(),
        encode_threads: preferences.encode_threads,
        detect_picture_findings: preferences.detect_picture_findings,
        ..Default::default()
    }
}

fn run_job(app: &AppHandle, job: &JobConfig) -> Result<String, String> {
    let queue = app.state::<JobQueue>();
    run_with_job_log(
        &job.output_dir,
        || queue.is_cancelled(),
        |log_file, log_path| run_logged_job(app, job, log_file, log_path),
    )
}

fn run_with_job_log(
    output: &Path,
    cancelled: impl Fn() -> bool,
    run: impl FnOnce(Arc<Mutex<std::fs::File>>, &Path) -> Result<String, String>,
) -> Result<String, String> {
    let log_path = postkit::job_log::job_log_path(output)?;
    std::fs::create_dir_all(output)
        .map_err(|e| format!("Cannot create the output folder {}: {e}", output.display()))?;
    let log = std::fs::File::create(&log_path)
        .map_err(|e| format!("Cannot create the job log {}: {e}", log_path.display()))?;
    let running_job_log = crate::crash_log::RunningJobLog::open(&log).map_err(|e| {
        format!(
            "Cannot open the job log {} for crash lines: {e}",
            log_path.display()
        )
    })?;
    let log_file = Arc::new(Mutex::new(log));

    // a panic still gets its Finished line before it is passed on
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(log_file.clone(), &log_path)
    }));
    let outcome = match &result {
        Ok(Ok(_)) => dcpwizard_core::job_log::JobOutcome::Done,
        Ok(Err(_)) if cancelled() => dcpwizard_core::job_log::JobOutcome::Cancelled,
        Ok(Err(error)) => dcpwizard_core::job_log::JobOutcome::Failed(error),
        Err(_) => dcpwizard_core::job_log::JobOutcome::Failed("panicked"),
    };
    log_to(
        &log_file,
        &dcpwizard_core::job_log::finished_line(&postkit::job_log::log_timestamp(), &outcome),
    );
    drop(running_job_log);
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn run_logged_job(
    app: &AppHandle,
    job: &JobConfig,
    log_file: Arc<Mutex<std::fs::File>>,
    log_path: &Path,
) -> Result<String, String> {
    let job_started = Instant::now();
    let queue = app.state::<JobQueue>();
    let cancel = queue.cancel_flag();
    let pause = queue.pause_flag();
    let output = &job.output_dir;

    log_to(&log_file, "=== DCP Wizard Pipeline ===");
    for component in
        guikit::component_versions::installed_components("DCP Wizard", env!("CARGO_PKG_VERSION"))
    {
        log_to(
            &log_file,
            &format!("{}: {}", component.name, component.version),
        );
    }
    log_to(&log_file, &format!("Job ID: {}", job.id));
    log_to(&log_file, &format!("Title: {}", job.title));
    log_to(&log_file, &format!("Input: {}", job.video_path.display()));
    log_to(&log_file, &format!("Output: {}", output.display()));
    let preferences = dcpwizard_core::preferences::load_preferences()
        .map_err(|e| format!("Cannot load the preferences: {e}"))?;
    let encode_threads = preferences.encode_threads;
    let detect_picture_findings = preferences.detect_picture_findings;
    log_to(
        &log_file,
        &format!("Accelerator: {}", guikit::gpu::accelerator_status()),
    );
    log_to(
        &log_file,
        &format!(
            "Encode threads: {}",
            postkit::job_log::encode_threads_status(encode_threads)
        ),
    );
    log_to(
        &log_file,
        &format!(
            "Picture findings: {}",
            postkit::job_log::picture_findings_status(detect_picture_findings)
        ),
    );
    log_to(
        &log_file,
        &format!("Started: {}", postkit::job_log::log_timestamp()),
    );
    for line in
        postkit::machine_info::machine_info_lines(guikit::gpu::accelerator_status().requested)
    {
        log_to(&log_file, &line);
    }
    let source_line = match &job.source {
        Some(source) => dcpwizard_core::job_log::source_line(source),
        None => "Source: not probed".to_string(),
    };
    log_to(&log_file, &source_line);
    log_to(&log_file, &dcpwizard_core::job_log::settings_line(job)?);

    let (fps_num, fps_den) = frame_rate_of(&job.framerate);
    let encode_fps = postkit::encode::FrameRate::new(fps_num, fps_den);
    let conform = job_conform(job);
    let preflight_started = Instant::now();

    // reel boundaries before the encode: a source with no chapter marks should
    // fail now, not after an hour of J2K.
    let reel_split_frames = resolve_reel_splits(job, fps_num)?;
    if !reel_split_frames.is_empty() {
        log_to(
            &log_file,
            &format!("[PACKAGE] Reel boundaries: {reel_split_frames:?}"),
        );
    }

    let JobCodestreamBytes {
        target: target_codestream_bytes,
        cap: codestream_byte_cap,
    } = job_codestream_bytes(job);
    match (job.quality_psnr, target_codestream_bytes) {
        (Some(db), _) => log_to(
            &log_file,
            &format!(
                "[ENCODE] PSNR {db} dB (bandwidth {} Mbit/s, at most {codestream_byte_cap} bytes a frame)",
                job.bandwidth
            ),
        ),
        (None, Some(target)) => log_to(
            &log_file,
            &format!(
                "[ENCODE] Target: {target} bytes a frame ({} Mbit/s), cap {codestream_byte_cap} bytes",
                job.bandwidth
            ),
        ),
        (None, None) => {}
    }

    let job_id = job.id;
    let app_ref = app.clone();
    let log_ref = log_file.clone();
    let encode_breakdown: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let encode_breakdown_ref = encode_breakdown.clone();
    let on_progress = |p: &postkit::pipeline::PipelineProgress| {
        emit_progress(
            &app_ref,
            job_id,
            &p.stage,
            &p.message,
            p.frame,
            p.total_frames,
            p.fps,
            job_started.elapsed().as_secs_f64(),
            Some(p.percent),
        );
        if let Some(line) = format_encode_breakdown(p) {
            *encode_breakdown_ref.lock().unwrap() = Some(line);
        }
    };
    let on_log = |msg: &str| log_to(&log_ref, msg);
    let log_device_frames = |device_frames_before: u64, frames_encoded: u64| {
        let device_frames =
            postkit::grok_encoder::accelerated_frames().saturating_sub(device_frames_before);
        for line in dcpwizard_core::job_log::device_frames_lines(
            device_frames,
            frames_encoded,
            guikit::gpu::accelerator_status().requested,
        ) {
            log_to(&log_file, &line);
        }
    };

    let encode_started;
    let mut encode_window = None;
    let mut picture_mxf = None;
    let mut right_eye_dir = None;
    let mut materialised = None;
    let encoded_j2k_dir = match &job.timeline {
        Some(timeline) => {
            for hint in &job.hints {
                log_to(&log_file, &format!("[HINT] {hint}"));
            }
            log_to(
                &log_file,
                &format_stage_timing("preflight", preflight_started.elapsed()),
            );
            let encode_options = timeline_encode_options(job, &preferences);
            encode_started = Instant::now();
            let device_frames_before = postkit::grok_encoder::accelerated_frames();
            let built = encode_job_timeline(
                job,
                timeline,
                &encode_options,
                &cancel,
                &pause,
                on_progress,
                on_log,
            )?;
            log_device_frames(device_frames_before, built.frames);
            for finding in built.picture_findings.describe(encode_fps.as_f64()) {
                log_to(&log_file, &format!("[ENCODE] {finding}"));
            }
            let j2k_dir = built.j2k_dir.clone();
            materialised = Some(built);
            j2k_dir
        }
        None => {
            // HDR source handling before the encode: the LUT and already-PQ paths reach
            // the encoder untransformed, everything else needs the tone map opt-in.
            let encode_input = prepare_hdr_input(
                &job.video_path,
                job,
                output.join("hdr_tonemap.mov"),
                |msg| log_to(&log_file, msg),
            )?;

            // the crop and the fit are planned before the encode, so a source they
            // cannot land on the raster fails now rather than after an hour of J2K
            let resolved_picture = resolve_job_picture(job, &encode_input)?;
            log_to(
                &log_file,
                &format!("[ENCODE] Picture: {}", resolved_picture.plan.describe()),
            );
            for hint in &job.hints {
                log_to(&log_file, &format!("[HINT] {hint}"));
            }

            log_to(
                &log_file,
                &format_stage_timing("preflight", preflight_started.elapsed()),
            );

            // only the kept frames are compressed, so a trim never pays for the encoder
            // time it then throws away. Both eyes take the same window.
            encode_window = job_encode_window(job, &encode_input)?;
            if let Some(window) = encode_window {
                log_to(
                    &log_file,
                    &format!(
                        "[ENCODE] Encoding frames {}..{} of the source",
                        window.first_frame,
                        window.end_frame()
                    ),
                );
            }

            let video_fade_filter = job_video_fade_filter(job, encode_window, encode_fps)?;
            let encode_options = postkit::pipeline::EncodeRunOptions {
                compression_ratio: dcpwizard_core::encode::DEFAULT_COMPRESSION_RATIO,
                target_codestream_bytes,
                quality_psnr: job.quality_psnr,
                fps: encode_fps,
                read_source_at: conform.read_source_at,
                frame_range: encode_window,
                source_colour: job.source_colour.clone(),
                codestream_byte_cap: Some(codestream_byte_cap),
                subtitle_burn: job_subtitle_burn(job, encode_fps)?,
                picture: resolved_picture.processing.clone(),
                extra_picture_filter: video_fade_filter,
                rsiz: postkit::encode::default_rsiz(),
                encode_threads,
                detect_picture_findings,
            };

            // the picture MXF is written as the frames finish where the job allows it, so
            // packaging no longer reads the whole J2K directory back to wrap it
            let overlap_refusal = dcpwizard_core::overlapped_picture::overlap_refusal(
                &dcpwizard_core::overlapped_picture::PictureSource {
                    input_type: postkit::encode::detect_input_type(&encode_input),
                    still_hold: job.still_length_frames > 0,
                },
                &dcpwizard_core::overlapped_picture::PackageShape {
                    stereoscopic: job.right_eye.is_some(),
                    pads: job.pad_head.is_some() || job.pad_tail.is_some(),
                    splits_reels: job.reel_length_minutes > 0 || !reel_split_frames.is_empty(),
                    multiple_versions: !job.versions.is_empty(),
                    encrypts: job.encrypt,
                },
            );
            let wrap_target = match overlap_refusal {
                Some(reason) => {
                    log_to(
                        &log_file,
                        &format!("[ENCODE] Wrapping the picture MXF after the encode: {reason}"),
                    );
                    None
                }
                None => Some(dcpwizard_core::overlapped_picture::PictureWrapTarget {
                    dcp_dir: job.output_dir.clone(),
                    fps: fps_num,
                    hdr_dci: job.hdr_dci,
                }),
            };

            encode_started = Instant::now();
            let device_frames_before = postkit::grok_encoder::accelerated_frames();
            let encode_result = if job.still_length_frames > 0 {
                encode_still(
                    job,
                    encode_fps,
                    &resolved_picture,
                    encode_threads,
                    &cancel,
                    &pause,
                    on_progress,
                    |msg| log_to(&log_ref, msg),
                )?
            } else {
                match wrap_target {
                    Some(target) => {
                        let (encode, wrapped) =
                            dcpwizard_core::overlapped_picture::encode_and_wrap_picture(
                                &encode_input,
                                output,
                                &encode_options,
                                target,
                                &cancel,
                                &pause,
                                on_progress,
                                on_log,
                            )?;
                        log_to(
                            &log_file,
                            &format!(
                                "[ENCODE] Picture MXF written during the encode: {} ({} frames)",
                                wrapped.mxf_name(),
                                wrapped.duration
                            ),
                        );
                        picture_mxf = Some(wrapped);
                        encode
                    }
                    None => postkit::pipeline::run_encode_with_options(
                        &encode_input,
                        output,
                        &encode_options,
                        &cancel,
                        &pause,
                        on_progress,
                        on_log,
                    )?,
                }
            };
            // The still's frame count includes linked codestreams.
            if job.still_length_frames == 0 {
                log_device_frames(device_frames_before, encode_result.frames_encoded);
            }

            for finding in encode_result.picture_findings.describe(encode_fps.as_f64()) {
                log_to(&log_file, &format!("[ENCODE] {finding}"));
            }

            // Stereoscopic 3D: encode the right eye into its own subdir at the same
            // ratio/fps (the main input is the left eye).
            if let Some(re) = job.right_eye.as_deref() {
                log_to(&log_file, &format!("[ENCODE] Right eye: {re}"));
                let re_out = output.join("right");
                let re_input = prepare_hdr_input(
                    std::path::Path::new(re),
                    job,
                    re_out.join("hdr_tonemap.mov"),
                    |msg| log_to(&log_file, msg),
                )?;
                let log_ref = log_file.clone();
                let re_result = postkit::pipeline::run_encode_with_options(
                    &re_input,
                    &re_out,
                    &encode_options,
                    &cancel,
                    &pause,
                    |_p| {},
                    |msg| log_to(&log_ref, msg),
                )?;
                for finding in re_result.picture_findings.describe(encode_fps.as_f64()) {
                    log_to(&log_file, &format!("[ENCODE] right eye: {finding}"));
                }
                right_eye_dir = Some(re_result.j2k_dir);
            }
            encode_result.j2k_dir
        }
    };

    log_to(
        &log_file,
        &format_stage_timing("encode", encode_started.elapsed()),
    );
    if let Some(breakdown) = encode_breakdown.lock().unwrap().as_deref() {
        log_to(&log_file, breakdown);
    }

    emit_progress(
        app,
        job.id,
        "audio",
        "preparing the sound track",
        0,
        0,
        0.0,
        job_started.elapsed().as_secs_f64(),
        None,
    );
    let audio_started = Instant::now();
    let log = |msg: &str| log_to(&log_file, msg);
    let audio_path = match (&job.timeline, &materialised) {
        (Some(timeline), _) if job.audio_channel_files.is_some() => {
            prepare_timeline_channel_set(job, timeline, conform, output, log)?
        }
        // the timeline's sound is pulled up as it is rendered
        (_, Some(materialised)) => prepare_audio(
            &job_with_timeline_sound(job, materialised.audio.clone()),
            dcpwizard_core::hfr::SourceConform::default(),
            output,
            log,
        )?,
        _ => prepare_audio(job, conform, output, log)?,
    };
    log_to(
        &log_file,
        &format_stage_timing("audio", audio_started.elapsed()),
    );

    // trim before sign language, which is packed to cover the picture the
    // package actually carries
    let (j2k_dir, audio_path) = apply_trim(
        job,
        &encoded_j2k_dir,
        output,
        audio_path,
        fps_num,
        encode_window,
    )
    .map_err(|e| {
        log_to(&log_file, &format!("[TRIM] {e}"));
        e
    })?;
    let audio_path = audio_path
        .map(|sound| finish_sound(job, &sound, output, |msg| log_to(&log_file, msg)))
        .transpose()?;

    // sign-language video (ISDCF Doc 13): pack VP9 onto channel 15, replacing
    // the sound track with the combined 16-channel WAV.
    let sound_layout = job_plan(job).sound_layout()?;
    let (audio_path, sound_layout) = match job.sign_language_video.as_deref() {
        Some(video) => {
            log_to(&log_file, &format!("[AUDIO] Sign language: {video}"));
            let frames = count_frames(&j2k_dir);
            let combined = output.join("slvs_sound.wav");
            let combined_layout = dcpwizard_core::sign_language::build_slvs_sound(
                std::path::Path::new(video),
                audio_path.as_deref().zip(sound_layout.as_ref()),
                frames,
                fps_num,
                &combined,
            )?;
            (Some(combined), Some(combined_layout))
        }
        None => (audio_path, sound_layout),
    };

    // Package DCP
    let package_progress = PackageProgress::new(app.clone(), job.id, job_started, cancel.clone());
    emit_progress(
        app,
        job.id,
        "package",
        "creating the package",
        0,
        0,
        0.0,
        job_started.elapsed().as_secs_f64(),
        None,
    );
    log_to(&log_file, "[PACKAGE] Creating DCP...");
    let package_started = Instant::now();

    let mut config = build_dcp_config(
        job,
        j2k_dir,
        right_eye_dir,
        audio_path,
        sound_layout,
        reel_split_frames,
    );
    config.picture_mxf = picture_mxf;
    if let Some(subtitle) = materialised.and_then(|materialised| materialised.subtitle) {
        config.subtitle_path = Some(subtitle);
    }
    config.encode_threads = encode_threads;
    config.detect_picture_findings = detect_picture_findings;

    if job.versions.is_empty() {
        if let Err(message) =
            dcpwizard_core::dcp::create_dcp_with_progress(&config, &package_progress)
        {
            log_to(&log_file, &format!("[PACKAGE] FAILED: {message}"));
            return Err(message);
        }
    } else {
        log_to(
            &log_file,
            &format!(
                "[PACKAGE] {} versions over shared essence",
                job.versions.len()
            ),
        );
        let rc = dcpwizard_core::versions::create_versioned_dcp(&config, &job.versions);
        if rc != 0 {
            log_to(&log_file, &format!("[PACKAGE] FAILED (rc={rc})"));
            return Err(format!(
                "DCP packaging failed (rc={rc}), see {}",
                log_path.display()
            ));
        }
    }
    log_to(&log_file, "[PACKAGE] Done");
    log_to(
        &log_file,
        &format_stage_timing("package", package_started.elapsed()),
    );

    emit_progress(
        app,
        job.id,
        "package",
        "removing intermediate frames",
        0,
        0,
        0.0,
        job_started.elapsed().as_secs_f64(),
        None,
    );
    let handed_in: Vec<&Path> = match &job.timeline {
        Some(timeline) => timeline
            .clips
            .iter()
            .map(|clip| clip.picture.as_path())
            .collect(),
        None => vec![job.video_path.as_path()],
    };
    dcpwizard_core::intermediates::remove_intermediates(output, &handed_in);

    // Optional validation
    if job.validate {
        emit_progress(
            app,
            job.id,
            "validate",
            "validating",
            0,
            0,
            0.0,
            job_started.elapsed().as_secs_f64(),
            None,
        );
        log_to(&log_file, "[VALIDATE] Running validation...");
        log_to(
            &log_file,
            "[VALIDATE] Asset hashes were taken from the finished files at wrap time and every \
             codestream was held under the byte cap as it was written, so validation recomputes \
             neither",
        );
        let validate_started = Instant::now();

        let result = dcpwizard_core::verify::verify_dcp_with_options(
            &job.output_dir,
            &dcpwizard_core::verify::VerifyCliOptions {
                skip_hash_check: true,
                skip_bitrate_measurement: true,
                ..Default::default()
            },
        );

        for err in &result.errors {
            log_to(&log_file, &format!("[VALIDATE] ERROR: {err}"));
        }
        for warn in &result.warnings {
            log_to(&log_file, &format!("[VALIDATE] WARNING: {warn}"));
        }

        let _ = app.emit(
            "validation-result",
            serde_json::json!({
                "job_id": job.id,
                "valid": result.valid,
                "errors": result.errors,
                "warnings": result.warnings,
                "info": result.info,
            }),
        );

        let summary = if result.valid {
            "DCP is valid ✓".to_string()
        } else {
            format!(
                "Validation: {} error(s), {} warning(s)",
                result.errors.len(),
                result.warnings.len()
            )
        };
        log_to(&log_file, &format!("[VALIDATE] {summary}"));
        log_to(
            &log_file,
            &format_stage_timing("validate", validate_started.elapsed()),
        );
        emit_progress(
            app,
            job.id,
            "validate",
            &summary,
            0,
            0,
            0.0,
            job_started.elapsed().as_secs_f64(),
            Some(100.0),
        );
    }

    log_to(
        &log_file,
        &format_stage_timing("total", job_started.elapsed()),
    );

    let job_secs = job_started.elapsed().as_secs_f64();
    log_to(
        &log_file,
        &format!("=== Pipeline finished in {job_secs:.1}s ==="),
    );
    Ok(format!("DCP created in {job_secs:.1}s"))
}

// ─── Helpers ───────────────────────────────────────────────────────────────

// matches the stage percents create_dcp_with_progress reports around the wrap
const PICTURE_WRAP_PERCENT_START: f64 = 15.0;
const PICTURE_WRAP_PERCENT_SPAN: f64 = 40.0;
const PICTURE_WRAP_EMIT_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
struct PictureWrapRate {
    started: Option<Instant>,
    last_emit: Option<Instant>,
    frames_done: u64,
}

struct PackageProgress {
    app: AppHandle,
    job_id: u64,
    job_started: Instant,
    cancel: Arc<AtomicBool>,
    wrap: Mutex<PictureWrapRate>,
}

impl PackageProgress {
    fn new(app: AppHandle, job_id: u64, job_started: Instant, cancel: Arc<AtomicBool>) -> Self {
        Self {
            app,
            job_id,
            job_started,
            cancel,
            wrap: Mutex::new(PictureWrapRate::default()),
        }
    }
}

impl dcpwizard_core::dcp::ProgressSink for PackageProgress {
    fn stage(&self, percent: u32, message: &str) {
        emit_progress(
            &self.app,
            self.job_id,
            "package",
            message,
            0,
            0,
            0.0,
            self.job_started.elapsed().as_secs_f64(),
            Some(percent as f64),
        );
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn frames(&self, done: u64, total: u64) {
        let now = Instant::now();
        let mut wrap = self.wrap.lock().unwrap();
        if done <= wrap.frames_done {
            *wrap = PictureWrapRate::default();
        }
        let started = *wrap.started.get_or_insert(now);
        wrap.frames_done = done;
        let due = wrap
            .last_emit
            .is_none_or(|last| now.duration_since(last) >= PICTURE_WRAP_EMIT_INTERVAL);
        if !due && done < total {
            return;
        }
        wrap.last_emit = Some(now);
        drop(wrap);

        let wrapping_secs = now.duration_since(started).as_secs_f64();
        let fps = if wrapping_secs > 0.0 {
            done as f64 / wrapping_secs
        } else {
            0.0
        };
        let percent = PICTURE_WRAP_PERCENT_START
            + PICTURE_WRAP_PERCENT_SPAN * (done as f64) / (total.max(1) as f64);
        emit_progress(
            &self.app,
            self.job_id,
            "package",
            "wrapping the picture",
            done,
            total,
            fps,
            self.job_started.elapsed().as_secs_f64(),
            Some(percent),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_progress(
    app: &AppHandle,
    job_id: u64,
    stage: &str,
    message: &str,
    frame: u64,
    total_frames: u64,
    fps: f64,
    elapsed_secs: f64,
    percent: Option<f64>,
) {
    let _ = app.emit(
        "pipeline-progress",
        PipelineProgress {
            job_id,
            stage: stage.to_string(),
            message: message.to_string(),
            frame,
            total_frames,
            fps,
            elapsed_secs,
            percent,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use dcpwizard_core::hfr::SourceConform;
    use dcpwizard_core::mxf_wrap::AudioInputOrder;
    use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
    use std::time::Duration;

    #[test]
    fn a_job_that_names_no_choice_is_verified_after_the_build() {
        assert!(verify_after_build(None));
        assert!(verify_after_build(Some(true)));
        assert!(!verify_after_build(Some(false)));
    }

    fn finished_line_after(
        cancelled: bool,
        run: impl FnOnce(Arc<Mutex<std::fs::File>>, &Path) -> Result<String, String>,
    ) -> String {
        let _turn = crate::crash_log::RUNNING_JOB_LOG_TEST_TURN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("dcp");
        let _ = run_with_job_log(&output, || cancelled, run);
        let log = std::fs::read_to_string(directory.path().join("dcp.log")).unwrap();
        log.lines().last().unwrap_or_default().to_string()
    }

    #[test]
    fn the_log_ends_with_a_finished_line_however_the_job_ends() {
        let done = finished_line_after(false, |log_file, _| {
            log_to(&log_file, "[PACKAGE] Done");
            Ok("DCP created".to_string())
        });
        assert!(
            done.starts_with("Finished: ") && done.ends_with(", done"),
            "{done}"
        );
        let failed = finished_line_after(false, |_, _| Err("ffmpeg exited with 1".to_string()));
        assert!(
            failed.ends_with(", failed: ffmpeg exited with 1"),
            "{failed}"
        );
        let cancelled = finished_line_after(true, |_, _| Err("Cancelled".to_string()));
        assert!(cancelled.ends_with(", cancelled"), "{cancelled}");
    }

    #[test]
    fn a_panicking_job_still_ends_its_log_and_the_panic_reaches_the_caller() {
        let _turn = crate::crash_log::RUNNING_JOB_LOG_TEST_TURN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("dcp");
        let panicked = std::panic::catch_unwind(|| {
            run_with_job_log(&output, || false, |_, _| panic!("the encoder gave up"))
        });
        assert!(panicked.is_err(), "the panic is passed on");
        let log = std::fs::read_to_string(directory.path().join("dcp.log")).unwrap();
        let finished = log.lines().last().unwrap_or_default();
        assert!(finished.ends_with(", failed: panicked"), "{log}");
    }

    #[test]
    fn stage_timing_reads_as_minutes_and_seconds() {
        assert_eq!(
            format_stage_timing("encode", Duration::from_secs(192)),
            "[TIMING] encode took 3m12s"
        );
        assert_eq!(
            format_stage_timing("package", Duration::from_millis(1900)),
            "[TIMING] package took 0m1s"
        );
        assert_eq!(
            format_stage_timing("total", Duration::from_secs(3600)),
            "[TIMING] total took 60m0s"
        );
    }

    #[test]
    fn the_encode_breakdown_is_one_timing_line_and_absent_when_nothing_was_measured() {
        let measured = postkit::pipeline::PipelineProgress {
            stage: "encode".into(),
            message: "Frame 100/200".into(),
            frame: 100,
            total_frames: 200,
            fps: 12.0,
            elapsed_secs: 300.0,
            percent: 50.0,
            decode_wait_secs: 12.0,
            prepare_secs: 30.4,
            encode_secs: 250.0,
            write_secs: 7.6,
        };
        assert_eq!(
            format_encode_breakdown(&measured).as_deref(),
            Some(
                "[TIMING] encode breakdown: decoder wait 12s, frame prep 30s, j2k 4m10s, write 8s"
            )
        );

        let unmeasured = postkit::pipeline::PipelineProgress {
            decode_wait_secs: 0.0,
            prepare_secs: 0.0,
            encode_secs: 0.0,
            write_secs: 0.0,
            ..measured
        };
        assert_eq!(format_encode_breakdown(&unmeasured), None);
    }

    fn test_source() -> postkit::probe::VideoInfo {
        postkit::probe::VideoInfo {
            codec_name: "h264".to_string(),
            width: 1920,
            height: 1080,
            fps_num: 24,
            fps_den: 1,
            has_audio: true,
            total_frames: 48,
            pix_fmt: "yuv422p10le".into(),
            color_space: "bt709".into(),
            color_range: "tv".into(),
            color_transfer: "bt709".into(),
            color_primaries: "bt709".into(),
            bit_rate: None,
            pixel_aspect: postkit::picture_processing::PixelAspect::SQUARE,
        }
    }

    fn test_job() -> JobConfig {
        JobConfig {
            id: 1,
            video_path: PathBuf::from("/in/movie.mov"),
            title: "Test".into(),
            output_dir: PathBuf::from("/out"),
            audio_path: None,
            audio_map: None,
            picture: dcpwizard_core::source_picture::SourcePictureOptions::default(),
            validate: false,
            standard: "smpte".into(),
            resolution: "2k-flat".into(),
            framerate: "24".into(),
            bandwidth: 250,
            quality_psnr: None,
            colour: "xyz".into(),
            content_kind: "feature".into(),
            encrypt: false,
            key_out: None,
            signing_cert: None,
            signing_key: None,
            signing_chain: Vec::new(),
            channels: "5.1".into(),
            right_eye: None,
            atmos: None,
            subtitle: None,
            subtitle_language: "en".into(),
            additional_subtitle_languages: Vec::new(),
            burn_subtitle: None,
            burn_subtitle_font: None,
            subtitles_burnt_in: false,
            burn_style: postkit::subtitle_raster::BurnStyleOverrides::default(),
            subtitle_appearance: dcpwizard_core::subtitle::TimedTextAppearance::default(),
            subtitle_halign: None,
            subtitle_valign: None,
            subtitle_vposition: None,
            subtitle_zposition: None,
            subtitle_rtl: dcpwizard_core::subtitle::RtlMode::Auto,
            subtitle_wrap: None,
            subtitle_font: None,
            subtitle_no_subset: false,
            ccap: None,
            ccap_language: "en".into(),
            loudness_target: None,
            true_peak_ceiling: None,
            audio_channel_files: None,
            audio_input_order: AudioInputOrder::Canonical51,
            audio_channels: None,
            sign_language_video: None,
            sign_language_tag: None,
            pad_head: None,
            pad_tail: None,
            pad_color: None,
            audio_delay_ms: 0,
            trim_start_frames: 0,
            trim_end_frames: 0,
            still_length_frames: 0,
            source_colourspace: postkit::colour::ColourSpace::Rec709,
            upmix: None,
            reel_length_minutes: 0,
            reel_split_frames: Vec::new(),
            split_chapters: false,
            versions: Vec::new(),
            markers: Vec::new(),
            hdr_dci: false,
            source_colour: postkit::encode::SourceColour::DisplayRgb,
            allow_generic_hdr_tonemap: false,
            facility: None,
            naming: NamingMetadata::default(),
            composition_metadata: CompositionMetadata::default(),
            source: None,
            hints: Vec::new(),
            head_items: Vec::new(),
            tail_items: Vec::new(),
            audio_gain_db: None,
            audio_fade_in_seconds: None,
            audio_fade_out_seconds: None,
            video_fade_in_seconds: None,
            video_fade_out_seconds: None,
            timeline: None,
            ignore_source_sound: false,
            timed_text_ignores_trim: false,
        }
    }

    fn placed_subtitle_job() -> JobConfig {
        JobConfig {
            subtitle: Some("/in/subs.srt".into()),
            subtitle_halign: Some("left".into()),
            subtitle_valign: Some("top".into()),
            subtitle_vposition: Some(12.5),
            subtitle_zposition: Some(-3.0),
            subtitle_rtl: dcpwizard_core::subtitle::RtlMode::On,
            subtitle_wrap: Some(40),
            subtitle_font: Some("/fonts/Subtitles.ttf".into()),
            subtitle_no_subset: true,
            ..test_job()
        }
    }

    #[test]
    fn each_subtitle_placement_setting_reaches_the_packaged_track() {
        let options = build_dcp_config(
            &placed_subtitle_job(),
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        )
        .subtitle_opts;
        assert_eq!(options.halign.as_deref(), Some("left"));
        assert_eq!(options.valign.as_deref(), Some("top"));
        assert_eq!(options.vposition, Some(12.5));
        assert_eq!(options.zposition, Some(-3.0));
        assert_eq!(options.rtl, dcpwizard_core::subtitle::RtlMode::On);
        assert_eq!(options.wrap_cols, Some(40));
        assert_eq!(
            options.font_path,
            Some(PathBuf::from("/fonts/Subtitles.ttf"))
        );
        assert!(options.no_subset);
    }

    #[test]
    fn the_plan_the_hints_read_carries_the_subtitle_font_and_alignment() {
        let plan = job_plan(&placed_subtitle_job());
        assert_eq!(
            plan.subtitle_options.font_path,
            Some(PathBuf::from("/fonts/Subtitles.ttf"))
        );
        assert_eq!(plan.subtitle_options.valign.as_deref(), Some("top"));
    }

    #[test]
    fn a_named_signer_makes_the_plan_signed_and_the_config_carry_it() {
        let job = JobConfig {
            encrypt: true,
            key_out: Some("/out/keys.xml".into()),
            signing_cert: Some("/certs/signer.pem".into()),
            signing_key: Some("/certs/signer.key".into()),
            signing_chain: vec!["/certs/intermediate.pem".into(), "/certs/root.pem".into()],
            ..test_job()
        };
        assert!(
            job_plan(&job).signed,
            "a named signer makes the plan signed"
        );
        let config = build_dcp_config(
            &job,
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        );
        let signer = config.signer.expect("the config must carry the signer");
        assert_eq!(signer.signer_cert, PathBuf::from("/certs/signer.pem"));
        assert_eq!(signer.signer_key, PathBuf::from("/certs/signer.key"));
        assert_eq!(signer.signer_chain.len(), 2);
    }

    #[test]
    fn an_empty_or_missing_cert_or_key_names_no_signer() {
        assert!(
            job_signer(&test_job()).is_none(),
            "test_job names no signer"
        );

        let empty = JobConfig {
            signing_cert: Some(String::new()),
            signing_key: Some(String::new()),
            ..test_job()
        };
        assert!(
            job_signer(&empty).is_none(),
            "empty strings are the unset default"
        );

        let cert_only = JobConfig {
            signing_cert: Some("/certs/signer.pem".into()),
            signing_key: None,
            ..test_job()
        };
        assert!(
            job_signer(&cert_only).is_none(),
            "a cert with no key names no signer"
        );
        assert!(
            !job_plan(&cert_only).signed,
            "an incomplete signer leaves the plan unsigned"
        );

        let key_only = JobConfig {
            signing_key: Some("/certs/signer.key".into()),
            ..test_job()
        };
        assert!(
            job_signer(&key_only).is_none(),
            "a key with no cert names no signer"
        );
    }

    #[test]
    fn a_wired_signer_reaches_a_usable_package_signer() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            postkit::certificate::generate_chain("Acme", dir.path()),
            0,
            "chain generation failed"
        );
        let at = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let job = JobConfig {
            signing_cert: Some(at("signer.pem")),
            signing_key: Some(at("signer.key")),
            signing_chain: vec![at("intermediate.pem"), at("root.pem")],
            ..test_job()
        };
        job_signer(&job)
            .expect("a wired cert and key must build a signer")
            .check_usable()
            .expect("the wired signer must be usable end to end");
    }

    fn attached(name: &str) -> dcpwizard_core::library::AttachedItem {
        dcpwizard_core::library::AttachedItem {
            item: dcpwizard_core::library::LibraryItem {
                name: name.into(),
                kind: dcpwizard_core::library::LibraryItemKind::HeadIdent,
                file: format!("{name}.mov"),
                seconds: 8.0,
                width: 1920,
                height: 1080,
                has_audio: true,
            },
            media: PathBuf::from(format!("/library/media/{name}.mov")),
        }
    }

    #[test]
    fn the_panels_library_items_reach_the_build_in_order() {
        let job = JobConfig {
            head_items: vec![attached("Ident"), attached("Rating")],
            tail_items: vec![attached("Anti Piracy")],
            ..test_job()
        };
        let config = build_dcp_config(
            &job,
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        );
        let head: Vec<&str> = config
            .head_items
            .iter()
            .map(|a| a.item.name.as_str())
            .collect();
        assert_eq!(head, ["Ident", "Rating"]);
        assert_eq!(config.tail_items.len(), 1);
        assert_eq!(config.tail_items[0].item.name, "Anti Piracy");
        // and the pre-build check counts them, so the refusals fire before the encode
        assert_eq!(job_plan(&job).library_items, 3);
    }

    #[test]
    fn the_package_goes_in_a_folder_named_by_the_title_inside_the_chosen_folder() {
        let mut job = JobConfig {
            title: "My Film".into(),
            output_dir: PathBuf::from("/out/deliveries"),
            ..test_job()
        };
        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();
        assert_eq!(job.title, "My Film");
        assert_eq!(job.output_dir, PathBuf::from("/out/deliveries/My Film"));
    }

    #[test]
    fn the_plan_the_hints_read_is_written_into_the_package_folder() {
        let mut job = JobConfig {
            title: "My Film".into(),
            output_dir: PathBuf::from("/out/deliveries"),
            ..test_job()
        };
        let mut plan = job_plan(&job);
        apply_package_name_to_job_and_plan(&mut job, &mut plan, Some((1998, 1080))).unwrap();
        assert_eq!(plan.output, PathBuf::from("/out/deliveries/My Film"));
    }

    #[test]
    fn the_package_folder_takes_the_isdcf_name_when_isdcf_naming_is_on() {
        let mut job = JobConfig {
            title: "My Film".into(),
            output_dir: PathBuf::from("/out/deliveries"),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..test_job()
        };
        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();
        assert!(job.title.starts_with("MyFilm_"), "{}", job.title);
        assert_eq!(
            job.output_dir,
            Path::new("/out/deliveries").join(&job.title)
        );
    }

    #[test]
    fn the_previewed_folder_is_the_folder_the_build_writes_into() {
        let mut job = JobConfig {
            title: "A: B?".into(),
            output_dir: PathBuf::from("/out/deliveries"),
            ..test_job()
        };
        let request = IsdcfNameRequest {
            title: "A: B?".into(),
            ..Default::default()
        };
        let preview = package_name_for(&request).unwrap();
        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();
        assert_eq!(preview.folder_name, "A_ B_");
        assert_eq!(
            job.output_dir,
            Path::new("/out/deliveries").join(&preview.folder_name)
        );
    }

    #[test]
    fn the_previewed_isdcf_folder_is_the_folder_the_build_writes_into() {
        let fields = CompositionMetadataFields {
            chain: Some("Odeon/Vue".into()),
            ..Default::default()
        };
        let naming = NamingMetadata {
            isdcf_naming: true,
            ..Default::default()
        };
        let mut job = JobConfig {
            title: "My Film".into(),
            output_dir: PathBuf::from("/out/deliveries"),
            composition_metadata: composition_metadata_of(&fields).unwrap(),
            naming: naming.clone(),
            ..test_job()
        };
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            resolution: Some("2k-flat".into()),
            composition_metadata: fields,
            naming,
            ..Default::default()
        };
        let preview = package_name_for(&request).unwrap();
        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();
        assert!(
            preview.folder_name.contains("-Odeon_Vue_"),
            "{}",
            preview.folder_name
        );
        assert_eq!(
            job.output_dir,
            Path::new("/out/deliveries").join(&preview.folder_name)
        );
    }

    #[test]
    fn the_isdcf_name_spells_the_composition_metadata_the_cpl_carries() {
        let fields = CompositionMetadataFields {
            version_number: Some("3".into()),
            chain: Some("Odeon".into()),
            facility: Some("Post House".into()),
            ..Default::default()
        };
        let mut job = JobConfig {
            title: "My Film".into(),
            composition_metadata: composition_metadata_of(&fields).unwrap(),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..test_job()
        };
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            resolution: Some("2k-flat".into()),
            composition_metadata: fields,
            naming: job.naming.clone(),
            ..Default::default()
        };
        let preview = package_name_for(&request).unwrap().title;
        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();
        assert!(
            job.title.starts_with("MyFilm_FTR-3-Odeon_"),
            "{}",
            job.title
        );
        assert!(job.title.ends_with("_POS_SMPTE_OV"), "{}", job.title);
        assert_eq!(preview, job.title);
    }

    #[test]
    fn subtitles_already_burnt_into_the_source_are_named_in_lower_case() {
        let naming = NamingMetadata {
            audio_language: Some("ar".into()),
            isdcf_naming: true,
            ..Default::default()
        };
        let mut job = JobConfig {
            title: "My Film".into(),
            subtitles_burnt_in: true,
            naming: naming.clone(),
            ..test_job()
        };
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            resolution: Some("2k-flat".into()),
            subtitle_language: Some("en".into()),
            subtitles_burnt_in: true,
            naming,
            ..Default::default()
        };
        let preview = package_name_for(&request).unwrap().title;
        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();
        assert!(preview.contains("_AR-en_"), "{preview}");
        assert_eq!(preview, job.title);
    }

    #[test]
    fn an_existing_isdcf_named_package_is_refused_by_its_folder() {
        let output = tempfile::tempdir().unwrap();
        let job = JobConfig {
            title: "My Film".into(),
            output_dir: output.path().to_path_buf(),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..test_job()
        };
        let mut first = job.clone();
        apply_package_name_to_job(&mut first, Some((1998, 1080))).unwrap();
        std::fs::create_dir_all(&first.output_dir).unwrap();
        std::fs::write(first.output_dir.join("ASSETMAP.xml"), b"x").unwrap();
        let mut second = job;
        let error = apply_package_name_to_job(&mut second, Some((1998, 1080))).unwrap_err();
        assert!(
            error.starts_with(&format!(
                "A DCP already exists at {}.",
                first.output_dir.display()
            )),
            "{error}"
        );
    }

    fn source_with_five_one_sound(dir: &Path) -> PathBuf {
        let path = dir.join("source.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=24",
            ])
            .args([
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=5.1:sample_rate=48000",
            ])
            .args(["-t", "1", "-c:a", "aac"])
            .arg(&path)
            .output()
            .expect("ffmpeg has to run");
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
        path
    }

    fn clip_at_rate(dir: &Path, rate: &str) -> PathBuf {
        let path = dir.join(format!("source-{}.mp4", rate.replace('/', "-")));
        test_pattern_clip(path, "320x240", rate)
    }

    fn clip_of_size(dir: &Path, width: u32, height: u32) -> PathBuf {
        let path = dir.join(format!("source-{width}x{height}.mp4"));
        test_pattern_clip(path, &format!("{width}x{height}"), "24")
    }

    fn test_pattern_clip(path: PathBuf, size: &str, rate: &str) -> PathBuf {
        let made = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("testsrc=size={size}:rate={rate}"))
            .args(["-frames:v", "6"])
            .arg(&path)
            .output()
            .expect("ffmpeg has to run");
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
        path
    }

    #[test]
    fn an_auto_frame_rate_packages_at_the_rate_the_source_maps_to() {
        let dir = tempfile::tempdir().unwrap();
        for (source_rate, packaged_rate) in [("25", "25"), ("30000/1001", "30"), ("60", "60")] {
            let job = job_config_of(
                1,
                SubmitRequest {
                    video_path: clip_at_rate(dir.path(), source_rate)
                        .to_string_lossy()
                        .into_owned(),
                    framerate: Some(AUTO_FRAME_RATE.into()),
                    ..SubmitRequest::default()
                },
            )
            .unwrap();
            assert_eq!(job.framerate, packaged_rate, "{source_rate} fps source");
        }

        let chosen = job_config_of(
            1,
            SubmitRequest {
                video_path: clip_at_rate(dir.path(), "30000/1001")
                    .to_string_lossy()
                    .into_owned(),
                framerate: Some("24".into()),
                ..SubmitRequest::default()
            },
        )
        .unwrap();
        assert_eq!(chosen.framerate, "24", "a chosen rate is kept");
    }

    #[test]
    fn the_pull_up_hint_is_given_only_when_the_build_pulls_the_source_up() {
        let dir = tempfile::tempdir().unwrap();
        let ntsc = clip_at_rate(dir.path(), "30000/1001");
        let pal = clip_at_rate(dir.path(), "25");
        let hint_for = |video: &Path, framerate: &str| {
            job_pull_up_hint(SubmitRequest {
                video_path: video.to_string_lossy().into_owned(),
                framerate: Some(framerate.into()),
                ..SubmitRequest::default()
            })
            .unwrap()
        };
        let pulled_up = hint_for(&ntsc, "30").expect("a 29.97 fps source at 30 fps is pulled up");
        assert!(
            pulled_up.starts_with("The 29.970 fps source will play at 30 fps, 0.1% faster"),
            "{pulled_up}"
        );
        assert_eq!(
            pulled_up,
            dcpwizard_core::hints::pull_up_text(30000.0 / 1001.0, 30)
        );
        assert_eq!(hint_for(&ntsc, AUTO_FRAME_RATE), Some(pulled_up.clone()));
        assert_eq!(hint_for(&ntsc, "24"), None);
        assert_eq!(hint_for(&pal, "25"), None);

        let mut timeline = timeline_of(vec![
            timeline_clip(&ntsc, 0, 0, 6),
            timeline_clip(&ntsc, 6, 0, 6),
        ]);
        timeline.fps = postkit::encode::FrameRate::new(30000, 1001);
        let from_timeline = job_pull_up_hint(SubmitRequest {
            timeline: Some(timeline),
            framerate: Some("30".into()),
            ..SubmitRequest::default()
        })
        .unwrap();
        assert_eq!(from_timeline, Some(pulled_up));
    }

    #[test]
    fn the_timeline_check_names_a_clip_at_another_frame_rate() {
        let dir = tempfile::tempdir().unwrap();
        let pal = clip_at_rate(dir.path(), "25");
        let ntsc = clip_at_rate(dir.path(), "30000/1001");
        let mut timeline = timeline_of(vec![
            timeline_clip(&pal, 0, 0, 6),
            timeline_clip(&ntsc, 6, 0, 6),
        ]);
        timeline.fps = postkit::encode::FrameRate::whole(25);
        let refused = tauri::async_runtime::block_on(check_timeline(timeline.clone())).unwrap_err();
        assert_eq!(
            refused,
            format!(
                "clip 2 ({}) runs at 30000/1001 fps and the timeline at 25/1 fps",
                ntsc.display()
            )
        );

        timeline.clips[1] = timeline_clip(&pal, 6, 0, 6);
        assert_eq!(
            tauri::async_runtime::block_on(check_timeline(timeline)),
            Ok(())
        );
    }

    fn timeline_clip(
        picture: &Path,
        start: u64,
        in_frame: u64,
        out_frame: u64,
    ) -> postkit::timeline::Clip {
        postkit::timeline::Clip {
            picture: picture.to_path_buf(),
            start,
            layer: 0,
            opacity: 1.0,
            in_frame,
            out_frame,
            sound: postkit::timeline::ClipSound::Embedded,
            subtitle: None,
            source_colour: Default::default(),
            picture_processing: Default::default(),
        }
    }

    fn timeline_of(clips: Vec<postkit::timeline::Clip>) -> postkit::timeline::Timeline {
        postkit::timeline::Timeline {
            version: postkit::timeline::TIMELINE_FORMAT_VERSION,
            fps: postkit::encode::FrameRate::whole(24),
            clips,
            sound: postkit::timeline::SoundTrack::PerClip,
            subtitle: None,
            reel_starts: Vec::new(),
        }
    }

    #[test]
    fn a_one_clip_timeline_builds_the_job_the_trimmed_video_builds() {
        let dir = tempfile::tempdir().unwrap();
        let picture = clip_at_rate(dir.path(), "24");
        let subtitle = dir.path().join("clip.srt");
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:00,100\nHello\n").unwrap();
        let mut timeline = timeline_of(vec![postkit::timeline::Clip {
            subtitle: Some(subtitle.clone()),
            ..timeline_clip(&picture, 0, 1, 5)
        }]);
        timeline.reel_starts = vec![2];

        let from_timeline = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline),
                ..SubmitRequest::default()
            },
        )
        .unwrap();
        let from_video = job_config_of(
            1,
            SubmitRequest {
                video_path: picture.to_string_lossy().into_owned(),
                trim_start: Some("1f".into()),
                trim_end: Some("1f".into()),
                subtitle: Some(subtitle.to_string_lossy().into_owned()),
                split_at: Some("00:00:00:02".into()),
                ..SubmitRequest::default()
            },
        )
        .unwrap();

        assert_eq!(
            serde_json::to_value(&from_timeline).unwrap(),
            serde_json::to_value(&from_video).unwrap()
        );
    }

    fn still_image(dir: &Path) -> PathBuf {
        let path = dir.join("card.png");
        let made = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=320x240",
            ])
            .args(["-frames:v", "1"])
            .arg(&path)
            .output()
            .expect("ffmpeg has to run");
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
        path
    }

    #[test]
    fn a_one_clip_still_timeline_builds_the_job_the_held_still_builds() {
        let dir = tempfile::tempdir().unwrap();
        let card = still_image(dir.path());
        let subtitle = dir.path().join("card.srt");
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:00,100\nHello\n").unwrap();

        let from_timeline = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline_of(vec![postkit::timeline::Clip {
                    subtitle: Some(subtitle.clone()),
                    ..timeline_clip(&card, 0, 0, 48)
                }])),
                ..SubmitRequest::default()
            },
        )
        .unwrap();
        let from_still = job_config_of(
            1,
            SubmitRequest {
                video_path: card.to_string_lossy().into_owned(),
                still_length: Some("48f".into()),
                subtitle: Some(subtitle.to_string_lossy().into_owned()),
                ..SubmitRequest::default()
            },
        )
        .unwrap();

        assert_eq!(from_timeline.still_length_frames, 48);
        assert_eq!(
            serde_json::to_value(&from_timeline).unwrap(),
            serde_json::to_value(&from_still).unwrap()
        );
    }

    #[test]
    fn a_layer_0_video_timeline_previews_without_build_options() {
        let dir = tempfile::tempdir().unwrap();
        let video = clip_at_rate(dir.path(), "24");
        let timeline = timeline_of(vec![
            timeline_clip(&video, 0, 0, 6),
            timeline_clip(&video, 6, 0, 6),
        ]);

        let (previewed, options) = timeline_preview_input(
            timeline.clone(),
            SubmitRequest {
                timeline: Some(timeline.clone()),
                ..SubmitRequest::default()
            },
            &dcpwizard_core::preferences::Preferences::default(),
        )
        .unwrap();

        assert!(options.is_none());
        assert_eq!(previewed, timeline);
    }

    #[test]
    fn a_clip_above_layer_0_previews_fitted_and_encoded_the_way_the_build_does() {
        const BANDWIDTH_MBPS: u32 = 100;
        let dir = tempfile::tempdir().unwrap();
        let video = clip_at_rate(dir.path(), "24");
        let card = still_image(dir.path());
        let timeline = timeline_of(vec![
            timeline_clip(&video, 0, 0, 6),
            postkit::timeline::Clip {
                layer: 1,
                sound: postkit::timeline::ClipSound::None,
                ..timeline_clip(&card, 2, 0, 3)
            },
        ]);
        let request = || SubmitRequest {
            timeline: Some(timeline.clone()),
            resolution: Some("2k-flat".into()),
            bandwidth: Some(BANDWIDTH_MBPS),
            picture_scale_percent: Some(50.0),
            picture_offset_x: Some(100),
            ..SubmitRequest::default()
        };
        let job = job_config_of(0, request()).unwrap();

        let (previewed, options) = timeline_preview_input(
            timeline.clone(),
            request(),
            &dcpwizard_core::preferences::Preferences::default(),
        )
        .unwrap();

        let options = options.expect("a clip above layer 0 is rendered with build options");
        assert_eq!(
            options.target_codestream_bytes,
            Some(dcpwizard_core::encode::video_codestream_byte_cap(
                24,
                BANDWIDTH_MBPS,
                false
            ))
        );
        for (index, clip) in previewed.clips.iter().enumerate() {
            let placed = timeline_clip_picture(&job, &timeline, index).unwrap();
            assert_eq!(clip.picture_processing, placed.processing, "clip {index}");
        }
        let fit = previewed.clips[1].picture_processing.fit.unwrap();
        assert_eq!((fit.raster_width, fit.raster_height), (1998, 1080));
        assert_eq!(
            (fit.placement.scale_percent, fit.placement.offset_x),
            (50.0, 100)
        );
    }

    #[test]
    fn a_still_on_layer_0_previews_with_build_options() {
        let dir = tempfile::tempdir().unwrap();
        let card = still_image(dir.path());
        let timeline = timeline_of(vec![postkit::timeline::Clip {
            sound: postkit::timeline::ClipSound::None,
            ..timeline_clip(&card, 0, 0, 48)
        }]);

        let (previewed, options) = timeline_preview_input(
            timeline.clone(),
            SubmitRequest {
                video_path: card.to_string_lossy().into_owned(),
                still_length: Some("48f".into()),
                ..SubmitRequest::default()
            },
            &dcpwizard_core::preferences::Preferences::default(),
        )
        .unwrap();

        assert!(options.is_some());
        assert!(previewed.clips[0].picture_processing.fit.is_some());
    }

    #[test]
    fn a_timeline_opening_on_a_still_takes_no_frame_rate_from_it() {
        let dir = tempfile::tempdir().unwrap();
        let card = still_image(dir.path());
        let video = clip_at_rate(dir.path(), "30");
        let mut timeline = timeline_of(vec![
            postkit::timeline::Clip {
                sound: postkit::timeline::ClipSound::None,
                ..timeline_clip(&card, 0, 0, 30)
            },
            timeline_clip(&video, 30, 0, 6),
        ]);
        timeline.fps = postkit::encode::FrameRate::whole(30);
        let job = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline),
                framerate: Some(AUTO_FRAME_RATE.into()),
                ..SubmitRequest::default()
            },
        )
        .unwrap();

        let hints = dcpwizard_core::hints::gather_hints(&job_plan(&job));
        assert_eq!(job.framerate, "30");
        assert!(
            hints
                .iter()
                .all(|hint| !hint.text.starts_with("The source runs at")),
            "{hints:?}"
        );
    }

    #[test]
    fn a_timeline_opening_on_a_still_is_named_for_the_sound_its_clips_carry() {
        let dir = tempfile::tempdir().unwrap();
        let card = still_image(dir.path());
        let surround = source_with_five_one_sound(dir.path());
        let mut job = job_config_of(
            1,
            SubmitRequest {
                title: "MyFilm".into(),
                output_dir: dir.path().to_string_lossy().into_owned(),
                timeline: Some(timeline_of(vec![
                    postkit::timeline::Clip {
                        sound: postkit::timeline::ClipSound::None,
                        ..timeline_clip(&card, 0, 0, 24)
                    },
                    timeline_clip(&surround, 24, 0, 24),
                ])),
                naming: Some(NamingMetadata {
                    isdcf_naming: true,
                    ..Default::default()
                }),
                ..SubmitRequest::default()
            },
        )
        .unwrap();

        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();

        assert!(job.title.contains("_51_"), "{}", job.title);
    }

    const CHANNEL_SET_SECONDS: usize = 1;
    const SAMPLE_RATE: usize = 48000;

    fn left_and_right_channel_files(dir: &Path) -> Vec<String> {
        ["L", "R"]
            .into_iter()
            .map(|lane| {
                let file = dir.join(format!("mix_{lane}.wav"));
                write_mono(&file, 1 << 20, CHANNEL_SET_SECONDS * SAMPLE_RATE);
                file.to_string_lossy().into_owned()
            })
            .collect()
    }

    #[test]
    fn a_channel_set_sounds_a_multi_clip_timeline_cut_to_its_frames() {
        let dir = tempfile::tempdir().unwrap();
        let picture = clip_at_rate(dir.path(), "24");
        let job = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline_of(vec![
                    timeline_clip(&picture, 0, 0, 6),
                    timeline_clip(&picture, 6, 0, 6),
                ])),
                audio_channel_files: Some(left_and_right_channel_files(dir.path())),
                ..SubmitRequest::default()
            },
        )
        .unwrap();
        let timeline = job.timeline.clone().expect("two clips build as a timeline");

        let sound = prepare_timeline_channel_set(
            &job,
            &timeline,
            job_conform(&job),
            &dir.path().join("out"),
            |_| {},
        )
        .unwrap()
        .expect("the channel set is the sound");

        let reader = WavReader::open(&sound).unwrap();
        assert_eq!(reader.spec().channels, 2);
        // the 12 frames of the two clips at 24 fps
        assert_eq!(reader.duration() as usize, SAMPLE_RATE / 2);
    }

    #[test]
    fn a_one_clip_timeline_with_a_channel_set_builds_the_job_the_trimmed_video_builds() {
        let dir = tempfile::tempdir().unwrap();
        let picture = clip_at_rate(dir.path(), "24");
        let channel_files = left_and_right_channel_files(dir.path());

        let from_timeline = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline_of(vec![timeline_clip(&picture, 0, 1, 5)])),
                audio_channel_files: Some(channel_files.clone()),
                ..SubmitRequest::default()
            },
        )
        .unwrap();
        let from_video = job_config_of(
            1,
            SubmitRequest {
                video_path: picture.to_string_lossy().into_owned(),
                trim_start: Some("1f".into()),
                trim_end: Some("1f".into()),
                audio_channel_files: Some(channel_files),
                ..SubmitRequest::default()
            },
        )
        .unwrap();

        let sound_and_picture = |job: &JobConfig| {
            (
                job.video_path.clone(),
                job.trim_start_frames,
                job.trim_end_frames,
                job.audio_path.clone(),
                job.audio_channel_files.clone(),
                job.ignore_source_sound,
                job.timeline.is_some(),
            )
        };
        assert!(from_timeline.audio_channel_files.is_some());
        assert_eq!(
            sound_and_picture(&from_timeline),
            sound_and_picture(&from_video)
        );
    }

    #[test]
    fn a_channel_set_beside_a_timeline_with_its_own_sound_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let picture = clip_at_rate(dir.path(), "24");
        let mut timeline = timeline_of(vec![
            timeline_clip(&picture, 0, 0, 6),
            timeline_clip(&picture, 6, 0, 6),
        ]);
        timeline.sound = postkit::timeline::SoundTrack::Override(dir.path().join("mix.wav"));

        let Err(refusal) = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline),
                audio_channel_files: Some(left_and_right_channel_files(dir.path())),
                ..SubmitRequest::default()
            },
        ) else {
            panic!("two sounds for one track have to be refused");
        };
        assert!(
            refusal.starts_with("A sound channel set and the timeline's own sound file"),
            "{refusal}"
        );
    }

    #[test]
    fn a_later_clip_of_another_size_is_placed_on_the_first_clips_raster_under_auto() {
        let dir = tempfile::tempdir().unwrap();
        let four_by_three = clip_of_size(dir.path(), 320, 240);
        let scope_shaped = clip_of_size(dir.path(), 640, 272);
        let placement_of = |clips, clip_index| {
            job_picture_placement(
                SubmitRequest {
                    resolution: Some(DEFAULT_RESOLUTION.into()),
                    timeline: Some(timeline_of(clips)),
                    ..SubmitRequest::default()
                },
                clip_index,
            )
            .unwrap()
        };

        let first = placement_of(vec![timeline_clip(&four_by_three, 0, 0, 6)], 0);
        let alone = placement_of(vec![timeline_clip(&scope_shaped, 0, 0, 6)], 0);
        let second = placement_of(
            vec![
                timeline_clip(&four_by_three, 0, 0, 6),
                timeline_clip(&scope_shaped, 6, 0, 6),
            ],
            1,
        );

        let raster =
            |placement: &PicturePlacement| (placement.raster_width, placement.raster_height);
        assert_ne!(
            raster(&alone),
            raster(&first),
            "the sizes have to resolve apart"
        );
        assert_eq!(raster(&second), raster(&first));
        assert_eq!(second.picture_width, raster(&first).0);
        let listed_first_on_layer_1 = placement_of(
            vec![
                postkit::timeline::Clip {
                    layer: 1,
                    sound: postkit::timeline::ClipSound::None,
                    ..timeline_clip(&scope_shaped, 0, 0, 6)
                },
                timeline_clip(&four_by_three, 0, 0, 6),
            ],
            0,
        );
        assert_eq!(
            raster(&listed_first_on_layer_1),
            raster(&first),
            "the raster comes from the first layer 0 clip"
        );
    }

    #[test]
    fn a_picture_fade_on_a_multi_clip_timeline_is_refused_by_its_field() {
        let dir = tempfile::tempdir().unwrap();
        let picture = clip_at_rate(dir.path(), "24");
        let request = SubmitRequest {
            timeline: Some(timeline_of(vec![
                timeline_clip(&picture, 0, 0, 6),
                timeline_clip(&picture, 6, 0, 6),
            ])),
            video_fade_in_seconds: Some(1.0),
            ..SubmitRequest::default()
        };

        let Err(refusal) = job_config_of(1, request) else {
            panic!("a fade over more than one clip has to be refused");
        };
        assert!(
            refusal.starts_with("Picture fade in is not supported"),
            "{refusal}"
        );
    }

    #[test]
    fn a_clip_at_another_rate_is_refused_before_the_job_is_queued() {
        let dir = tempfile::tempdir().unwrap();
        let at_24 = clip_at_rate(dir.path(), "24");
        let at_25 = clip_at_rate(dir.path(), "25");
        let job = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline_of(vec![
                    timeline_clip(&at_24, 0, 0, 6),
                    timeline_clip(&at_25, 6, 0, 6),
                ])),
                ..SubmitRequest::default()
            },
        )
        .unwrap();

        let Err(refusal) = checked_job_plan(&job) else {
            panic!("a 25 fps clip on a 24 fps timeline has to be refused");
        };
        assert!(
            refusal.contains("clip 2") && refusal.contains("25/1 fps"),
            "{refusal}"
        );
    }

    #[test]
    fn a_multi_clip_job_measures_the_joined_sound() {
        const QUIET: f64 = 0.1;
        const LOUD: f64 = 0.5;
        let dir = tempfile::tempdir().unwrap();
        let picture = source_with_five_one_sound(dir.path());
        let quiet = dir.path().join("quiet.wav");
        let loud = dir.path().join("loud.wav");
        write_tone(&quiet, QUIET, 1.0);
        write_tone(&loud, LOUD, 1.0);
        let request = SubmitRequest {
            timeline: Some(timeline_of(vec![
                postkit::timeline::Clip {
                    sound: postkit::timeline::ClipSound::File(quiet),
                    ..timeline_clip(&picture, 0, 0, 24)
                },
                postkit::timeline::Clip {
                    sound: postkit::timeline::ClipSound::File(loud),
                    ..timeline_clip(&picture, 24, 0, 24)
                },
            ])),
            ..SubmitRequest::default()
        };
        let job = job_config_of(0, request).unwrap();

        let measured = measure_job_sound(&job, &dir.path().join("scratch"), |_| {}).unwrap();

        // the second clip's tone sets the peak, the first alone would peak 14 dB lower
        let loud_peak_dbfs = 20.0 * LOUD.log10();
        assert!(
            (measured.before.true_peak_dbtp - loud_peak_dbfs).abs() < 0.5,
            "peak {} dBTP, the second clip's tone peaks at {loud_peak_dbfs} dBFS",
            measured.before.true_peak_dbtp
        );
    }

    #[test]
    fn the_auto_name_preview_carries_the_rate_the_source_maps_to() {
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            framerate: Some(AUTO_FRAME_RATE.into()),
            source_fps: Some("60000/1001".into()),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let name = package_name_for(&request).unwrap().title;
        assert!(name.contains("-60_"), "{name}");
    }

    #[test]
    fn the_picture_placement_follows_the_scale_and_offset_in_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let source = source_with_five_one_sound(dir.path());
        let placement = job_picture_placement(
            SubmitRequest {
                video_path: source.to_string_lossy().into_owned(),
                resolution: Some("2k-flat".into()),
                picture_scale_percent: Some(50.0),
                picture_offset_x: Some(100),
                picture_offset_y: Some(-20),
                ..SubmitRequest::default()
            },
            0,
        )
        .unwrap();
        assert_eq!(
            (placement.raster_width, placement.raster_height),
            (1998, 1080)
        );
        assert_eq!(
            (placement.container_width, placement.container_height),
            (1998, 1080)
        );
        assert_eq!(
            (
                placement.picture_x,
                placement.picture_y,
                placement.picture_width,
                placement.picture_height
            ),
            (738, 250, 720, 540)
        );
        assert_eq!(
            placement.filters.last().unwrap(),
            "pad=w=1998:h=1080:x=738:y=250:color=black"
        );
        assert!(
            placement.description.contains("at 50%, ")
                && placement.description.ends_with("offset (100,-20)"),
            "{}",
            placement.description
        );
    }

    #[test]
    fn a_flat_picture_in_scope_is_outlined_where_the_pad_puts_it() {
        let dir = tempfile::tempdir().unwrap();
        let source = clip_of_size(dir.path(), 1920, 1080);
        let placement = job_picture_placement(
            SubmitRequest {
                video_path: source.to_string_lossy().into_owned(),
                resolution: Some("2k-scope".into()),
                ..SubmitRequest::default()
            },
            0,
        )
        .unwrap();
        assert_eq!(
            (
                placement.picture_x,
                placement.picture_y,
                placement.picture_width,
                placement.picture_height
            ),
            (262, 0, 1524, 858)
        );
        assert_eq!(
            placement.filters,
            [
                "scale=w=1524:h=858:flags=lanczos",
                "pad=w=2048:h=858:x=262:y=0:color=black"
            ]
        );
    }

    #[test]
    fn the_preview_names_the_sources_own_five_one_sound_when_no_wav_is_picked() {
        let dir = tempfile::tempdir().unwrap();
        let source = source_with_five_one_sound(dir.path());
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            resolution: Some("2k-flat".into()),
            video_path: Some(source.to_string_lossy().into_owned()),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let name = package_name_for(&request).unwrap().title;
        assert!(name.contains("_XX-XX_51_2K_"), "{name}");
    }

    #[test]
    fn the_build_names_the_sources_own_five_one_sound_when_no_wav_is_picked() {
        let dir = tempfile::tempdir().unwrap();
        let source = source_with_five_one_sound(dir.path());
        let mut job = JobConfig {
            title: "My Film".into(),
            video_path: source,
            output_dir: dir.path().to_path_buf(),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..test_job()
        };
        apply_package_name_to_job(&mut job, Some((1998, 1080))).unwrap();
        assert!(job.title.contains("_XX-XX_51_2K_"), "{}", job.title);
    }

    #[test]
    fn the_panel_builds_the_name_from_what_it_holds() {
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            standard: Some("smpte".into()),
            resolution: Some("2k-flat".into()),
            framerate: Some("24".into()),
            content_kind: Some("test".into()),
            facility: Some("PPF".into()),
            naming: NamingMetadata {
                audio_language: Some("en".into()),
                content_versions: Some("Final Cut, ".into()),
                isdcf_naming: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let name = package_name_for(&request).unwrap().title;
        assert!(name.starts_with("MyFilm_TST-1_F_EN-XX_MOS_2K_"), "{name}");
        assert!(name.ends_with("_PPF_SMPTE_OV"), "{name}");
    }

    #[test]
    fn the_auto_name_preview_uses_the_cropped_source_raster() {
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            resolution: Some("auto".into()),
            source_width: Some(4096),
            source_height: Some(2160),
            crop_top: Some(222),
            crop_bottom: Some(222),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let name = package_name_for(&request).unwrap().title;
        assert!(name.contains("_S_"), "{name}");
        assert!(name.contains("_4K_"), "{name}");
    }

    #[test]
    fn the_submitted_auto_name_uses_the_planned_raster() {
        let mut job = JobConfig {
            title: "My Film".into(),
            resolution: "auto".into(),
            naming: NamingMetadata {
                isdcf_naming: true,
                ..Default::default()
            },
            ..test_job()
        };
        apply_package_name_to_job(&mut job, Some((4096, 1716))).unwrap();
        assert!(job.title.contains("_S_"), "{}", job.title);
        assert!(job.title.contains("_4K_"), "{}", job.title);
    }

    #[test]
    fn auto_four_k_uses_the_four_k_frame_rate_limit() {
        let job = JobConfig {
            resolution: "auto".into(),
            framerate: "48".into(),
            source: Some(postkit::probe::VideoInfo {
                width: 4096,
                height: 2160,
                fps_num: 48,
                has_audio: false,
                ..test_source()
            }),
            ..test_job()
        };
        let error = checked_job_plan(&job).expect_err("48 fps 4K must fail");
        assert!(error.contains("4K"), "{error}");
    }

    const PICTURE_MXF_FRAMES: usize = 4;
    const PICTURE_MXF_FRAME_RATE: u32 = 24;

    fn picture_mxf_job(directory: &Path, framerate: &str) -> JobConfig {
        let codestream = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../extern/postkit/tests/fixtures/cinema2k_64x64.j2c"),
        )
        .unwrap();
        let input_files = (0..PICTURE_MXF_FRAMES)
            .map(|frame| {
                let path = directory.join(format!("frame_{frame}.j2c"));
                std::fs::write(&path, &codestream).unwrap();
                path
            })
            .collect();
        let mxf = directory.join("picture.mxf");
        let track = postkit::mxf_wrap::mxf_wrap(&postkit::mxf_wrap::MxfWrapOptions {
            input_files,
            output: mxf.clone(),
            essence_type: postkit::mxf_wrap::EssenceType::J2k,
            standard: postkit::mxf_wrap::MxfStandard::AsDcp,
            fps_num: PICTURE_MXF_FRAME_RATE,
            fps_den: 1,
            partition_size: 0,
            encryption: None,
            mca_config: None,
            resource_ids: Vec::new(),
            hdr: None,
            asset_uuid: None,
            timed_text_duration_frames: None,
        });
        assert!(track.success, "wrap failed: {}", track.error);
        JobConfig {
            video_path: mxf.clone(),
            framerate: framerate.into(),
            source: probe_job_source(&mxf, false),
            output_dir: directory.to_path_buf(),
            resolution: "auto".into(),
            ..test_job()
        }
    }

    #[test]
    fn a_picture_mxf_is_planned_as_codestreams_at_its_raster() {
        let directory = tempfile::tempdir().unwrap();
        let job = picture_mxf_job(directory.path(), "24");
        assert_eq!(
            job_plan(&job).picture_kind,
            dcpwizard_core::preflight::PictureKind::Codestreams
        );
        let (_, planned_picture) = checked_job_plan(&job).expect("a 24 fps picture MXF passes");
        assert_eq!(
            planned_picture.expect("the picture is planned").raster,
            (64, 64)
        );
    }

    #[test]
    fn a_job_rate_other_than_the_picture_mxf_edit_rate_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let job = picture_mxf_job(directory.path(), "25");
        let error = checked_job_plan(&job).expect_err("25 fps against a 24 fps MXF must fail");
        assert!(
            error.contains("runs at 24 fps, the job asks for 25 fps"),
            "{error}"
        );
    }

    #[test]
    fn an_unknown_territory_type_is_refused() {
        let request = IsdcfNameRequest {
            title: "My Film".into(),
            naming: NamingMetadata {
                territory_type: Some("worldwide".into()),
                isdcf_naming: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(package_name_for(&request).is_err());
    }

    // the LUT and already-PQ paths never open the master, so nothing reads this
    fn unread_master() -> &'static Path {
        Path::new("master.mov")
    }

    fn hdr_panel() -> HdrPanelOptions {
        HdrPanelOptions {
            dci: true,
            source: None,
            peak_nits: None,
            lut: None,
            already_pq: true,
            allow_generic_tonemap: false,
        }
    }

    fn write_mono(path: &std::path::Path, value: i32, frames: usize) {
        let spec = WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec).unwrap();
        for _ in 0..frames {
            writer.write_sample(value).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn a_retitle_renames_a_folder_named_after_the_old_title_by_folder_name_rules() {
        assert_eq!(
            retitled_package_dir(Path::new("/out/My_ Film"), "My: Film.", "Next: Film."),
            Some(PathBuf::from("/out/Next_ Film"))
        );
    }

    #[test]
    fn a_retitle_with_isdcf_naming_on_renames_to_the_new_isdcf_name() {
        let old_name = "MyFilm_FTR-1_F_EN-XX_51_2K_20260901_SMPTE_OV";
        let title = retitled_content_title(old_name, "Next Film".into(), true);
        assert_eq!(title, "NextFilm_FTR-1_F_EN-XX_51_2K_20260901_SMPTE_OV");
        assert_eq!(
            retitled_package_dir(&Path::new("/out").join(old_name), old_name, &title),
            Some(Path::new("/out").join(&title))
        );
        assert_eq!(
            retitled_content_title(old_name, "Next Film".into(), false),
            "Next Film"
        );
    }

    #[test]
    fn a_retitle_leaves_a_folder_the_user_named_alone() {
        assert_eq!(
            retitled_package_dir(Path::new("/out/Delivery"), "My Film", "Next Film"),
            None
        );
    }

    #[test]
    fn a_retitle_to_a_title_with_no_usable_folder_name_keeps_the_folder() {
        assert_eq!(
            retitled_package_dir(Path::new("/out/My Film"), "My Film", ".."),
            None
        );
    }

    #[test]
    fn audio_input_order_maps_to_core() {
        assert_eq!(
            parse_audio_input_order(Some("lrc-ls-rs-lfe")).unwrap(),
            AudioInputOrder::LrcLsRsLfe
        );
        assert_eq!(
            parse_audio_input_order(Some("dcp")).unwrap(),
            AudioInputOrder::Canonical51
        );
        assert_eq!(
            parse_audio_input_order(None).unwrap(),
            AudioInputOrder::Canonical51
        );
        assert!(parse_audio_input_order(Some("smpte")).is_err());
    }

    #[test]
    fn channel_set_is_routed_to_one_interleaved_wav() {
        let dir = tempfile::tempdir().unwrap();
        let channels = dir.path().join("channels");
        std::fs::create_dir_all(&channels).unwrap();
        let full_scale = 1i32 << 23;
        let values = [
            ("Rs", (full_scale / 3) * 2),
            ("L", full_scale / 10),
            ("Ls", full_scale / 2),
            ("R", full_scale / 5),
            ("LFE", full_scale / 3),
            ("C", full_scale / 4),
        ];
        let mut files = Vec::new();
        for (lane, value) in values {
            let file = channels.join(format!("260810 DST_MIX_V2.3.2.{lane}.wav"));
            write_mono(&file, value, 64);
            files.push(file);
        }

        let mut job = test_job();
        job.audio_channel_files = Some(files);

        let routed = prepare_audio(&job, SourceConform::default(), dir.path(), |_| {})
            .unwrap()
            .unwrap();
        assert_eq!(routed, dir.path().join("audio_work").join("routed.wav"));

        let mut reader = WavReader::open(&routed).unwrap();
        assert_eq!(reader.spec().channels, 6);
        let samples: Vec<i32> = reader.samples::<i32>().map(|s| s.unwrap()).collect();
        assert_eq!(
            &samples[..6],
            &[
                full_scale / 10,
                full_scale / 5,
                full_scale / 4,
                full_scale / 3,
                full_scale / 2,
                (full_scale / 3) * 2,
            ]
        );
    }

    #[test]
    fn a_channel_set_map_runs_on_the_routed_lanes() {
        let dir = tempfile::tempdir().unwrap();
        let full_scale = 1i32 << 23;
        let centre = full_scale / 4;
        let mut files = Vec::new();
        for (lane, value) in [
            ("L", full_scale / 10),
            ("R", full_scale / 5),
            ("C", centre),
            ("LFE", full_scale / 3),
            ("Ls", full_scale / 2),
            ("Rs", (full_scale / 3) * 2),
        ] {
            let file = dir.path().join(format!("260810 DST_MIX_V2.3.2.{lane}.wav"));
            write_mono(&file, value, 64);
            files.push(file);
        }

        let mut job = test_job();
        job.audio_channel_files = Some(files);
        // row 3 is the C file: kept on C and copied onto Lc 6 dB down
        job.audio_map = Some("1:L,2:R,3:C,3:Lc@-6,4:LFE,5:Ls,6:Rs".into());

        let mapped = prepare_audio(&job, SourceConform::default(), dir.path(), |_| {})
            .unwrap()
            .unwrap();
        let mut reader = WavReader::open(&mapped).unwrap();
        assert_eq!(reader.spec().channels, 16);
        let samples: Vec<i32> = reader.samples::<i32>().map(|s| s.unwrap()).collect();
        assert_eq!(
            &samples[..6],
            &[
                full_scale / 10,
                full_scale / 5,
                centre,
                full_scale / 3,
                full_scale / 2,
                (full_scale / 3) * 2,
            ]
        );
        let attenuated = f64::from(centre) * 10f64.powf(-6.0 / 20.0);
        assert!(
            (f64::from(samples[8]) - attenuated).abs() <= 2.0,
            "Lc {} against {attenuated}",
            samples[8]
        );
        assert_eq!(&samples[6..8], &[0, 0], "HI and VI silent");
        assert_eq!(samples[9], 0, "Rc silent");
    }

    #[test]
    fn mono_wavs_with_one_name_group_into_one_set_whatever_their_suffix() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for lane in ["Rs", "L", "LFE", "C", "Ls", "R", "dialogue"] {
            let file = dir.path().join(format!("260810 DST_MIX_V2.3.2.{lane}.wav"));
            write_mono(&file, 0, 4);
            paths.push(file.to_string_lossy().into_owned());
        }
        let stereo = dir.path().join("260810 DST_MIX_V2.3.2.HI.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        WavWriter::create(&stereo, spec)
            .unwrap()
            .finalize()
            .unwrap();
        let unreadable = dir.path().join("260810 DST_MIX_V2.3.2.VI.wav");
        std::fs::write(&unreadable, b"not a wav").unwrap();
        let no_separator = dir.path().join("dialogue.wav");
        write_mono(&no_separator, 0, 4);
        let second_left = dir.path().join("260810 DST_MIX_V2.3.2_L.wav");
        write_mono(&second_left, 0, 4);
        for extra in [&stereo, &unreadable, &no_separator, &second_left] {
            paths.push(extra.to_string_lossy().into_owned());
        }

        let groups = channel_groups(paths);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].prefix, "260810 DST_MIX_V2.3.2");
        let files: Vec<(&str, bool, String)> = groups[0]
            .files
            .iter()
            .map(|file| {
                (
                    file.lane.as_str(),
                    file.lane_in_name,
                    file_name_of(Path::new(&file.path)),
                )
            })
            .collect();
        let named = |lane: &'static str, name: &str| (lane, true, name.to_string());
        assert_eq!(
            files,
            [
                named("L", "260810 DST_MIX_V2.3.2.L.wav"),
                named("L", "260810 DST_MIX_V2.3.2_L.wav"),
                named("R", "260810 DST_MIX_V2.3.2.R.wav"),
                named("C", "260810 DST_MIX_V2.3.2.C.wav"),
                ("C", false, "260810 DST_MIX_V2.3.2.dialogue.wav".to_string()),
                named("LFE", "260810 DST_MIX_V2.3.2.LFE.wav"),
                named("Ls", "260810 DST_MIX_V2.3.2.Ls.wav"),
                named("Rs", "260810 DST_MIX_V2.3.2.Rs.wav"),
            ]
        );
    }

    #[test]
    fn bare_channel_names_group_into_one_set_named_empty() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["BSR", "FL", "SL", "LFE", "FR", "BSL", "SR", "FC"];
        let paths = names
            .map(|name| {
                let file = dir.path().join(format!("{name}.wav"));
                write_mono(&file, 0, 4);
                file.to_string_lossy().into_owned()
            })
            .to_vec();

        let groups = channel_groups(paths);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].prefix, "");
        let files: Vec<(&str, bool, String)> = groups[0]
            .files
            .iter()
            .map(|file| {
                (
                    file.lane.as_str(),
                    file.lane_in_name,
                    file_name_of(Path::new(&file.path)),
                )
            })
            .collect();
        let named = |lane: &'static str, name: &str| (lane, true, format!("{name}.wav"));
        assert_eq!(
            files,
            [
                named("L", "FL"),
                named("R", "FR"),
                named("C", "FC"),
                named("LFE", "LFE"),
                named("Ls", "SL"),
                named("Rs", "SR"),
                named("BsL", "BSL"),
                named("BsR", "BSR"),
            ]
        );
    }

    #[test]
    fn the_map_panel_names_a_set_by_its_files_and_a_wav_by_position() {
        let dir = tempfile::tempdir().unwrap();
        let right = dir.path().join("mix_R.wav");
        let left = dir.path().join("mix_L.wav");
        write_mono(&right, 0, 4);
        write_mono(&left, 0, 4);
        let set = audio_map_panel(
            MappedSound::ChannelSet(vec![
                right.to_string_lossy().into_owned(),
                left.to_string_lossy().into_owned(),
            ]),
            None,
            None,
        )
        .unwrap();
        assert_eq!(set.channels, 2);
        assert_eq!(set.channel_names, ["mix_L.wav", "mix_R.wav"]);
        assert_eq!(set.auto_routes, [Some("L".into()), Some("R".into())]);

        let unnamed = dir.path().join("mix_dialogue.wav");
        write_mono(&unnamed, 0, 4);
        let with_unnamed = audio_map_panel(
            MappedSound::ChannelSet(
                [&unnamed, &right, &left]
                    .map(|file| file.to_string_lossy().into_owned())
                    .to_vec(),
            ),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            with_unnamed.channel_names,
            ["mix_L.wav", "mix_R.wav", "mix_dialogue.wav"]
        );
        assert_eq!(with_unnamed.auto_routes[2], Some("C".into()));

        let wide = dir.path().join("wide.wav");
        let spec = WavSpec {
            channels: 16,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        WavWriter::create(&wide, spec).unwrap().finalize().unwrap();
        let interleaved = audio_map_panel(
            MappedSound::Wav(wide.to_string_lossy().into_owned()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(interleaved.channel_names[0], "Channel 1");
        assert_eq!(interleaved.auto_routes[3], Some("LFE".into()));
        assert_eq!(interleaved.auto_routes[12], None);
        assert_eq!(interleaved.auto_routes[6], Some("HI".into()));
    }

    #[test]
    fn the_map_panel_lists_the_channels_of_a_picture_with_its_own_sound() {
        let dir = tempfile::tempdir().unwrap();
        let picture = source_with_five_one_sound(dir.path());
        let panel = audio_map_panel(
            MappedSound::Embedded(picture.to_string_lossy().into_owned()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(panel.channels, 6);
        assert_eq!(panel.channel_names[5], "Channel 6");
        assert_eq!(
            panel.auto_routes,
            ["L", "R", "C", "LFE", "Ls", "Rs"].map(|lane| Some(lane.to_string()))
        );
    }

    fn write_channels(path: &std::path::Path, values: &[i32], frames: usize) {
        let spec = WavSpec {
            channels: values.len() as u16,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec).unwrap();
        for _ in 0..frames {
            for value in values {
                writer.write_sample(*value).unwrap();
            }
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn the_map_panel_puts_the_alternate_order_on_the_lanes_the_wrap_routes_to() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("six.wav");
        let values = [1000, 2000, 3000, 4000, 5000, 6000];
        write_channels(&source, &values, 4);
        let panel = audio_map_panel(
            MappedSound::Wav(source.to_string_lossy().into_owned()),
            Some("lrc-ls-rs-lfe"),
            None,
        )
        .unwrap();

        let wrapped = dir.path().join("wrapped.wav");
        dcpwizard_core::mxf_wrap::prepare_packaged_channels(
            &source,
            &wrapped,
            &dcpwizard_core::sound_layout::SoundLayout::of_source(
                values.len(),
                dcpwizard_core::mxf_wrap::AudioInputOrder::LrcLsRsLfe,
                None,
                None,
            )
            .unwrap(),
            None,
        )
        .unwrap();
        let mut reader = WavReader::open(&wrapped).unwrap();
        let slots = usize::from(reader.spec().channels);
        let first_frame: Vec<i32> = reader
            .samples::<i32>()
            .take(slots)
            .map(Result::unwrap)
            .collect();
        let wrapped_routes: Vec<Option<String>> = values
            .iter()
            .map(|value| {
                let slot = first_frame.iter().position(|sample| sample == value);
                slot.and_then(dcp_lane_name).map(str::to_string)
            })
            .collect();
        assert_eq!(panel.auto_routes, wrapped_routes);
        assert_eq!(
            panel.auto_routes,
            ["L", "R", "C", "Ls", "Rs", "LFE"].map(|lane| Some(lane.to_string()))
        );
        assert_eq!(
            panel.typed_gains_off.as_deref(),
            Some("Typed gains are off: the six-channel input order places the channels itself.")
        );
        assert!(
            panel
                .typed_map_refusal
                .as_deref()
                .is_some_and(|refusal| refusal.contains("the six-channel input order")),
            "{:?}",
            panel.typed_map_refusal
        );
    }

    #[test]
    fn the_map_panel_marks_the_lanes_the_upmix_writes_and_refuses_typed_gains() {
        let dir = tempfile::tempdir().unwrap();
        let stereo = dir.path().join("stereo.wav");
        write_channels(&stereo, &[1000, -1000], 4800);
        let panel = audio_map_panel(
            MappedSound::Wav(stereo.to_string_lossy().into_owned()),
            None,
            Some("a"),
        )
        .unwrap();

        let upmixed = dir.path().join("upmixed.wav");
        postkit::upmix::upmix_wav(postkit::upmix::Upmixer::A, &stereo, &upmixed).unwrap();
        let written = usize::from(WavReader::open(&upmixed).unwrap().spec().channels);
        let written_lanes: Vec<String> = (0..written)
            .map(|lane| dcp_lane_name(lane).unwrap().to_string())
            .collect();
        assert_eq!(panel.upmix_lanes, written_lanes);
        assert_eq!(panel.upmix_lanes, ["L", "R", "C", "LFE", "Ls", "Rs"]);
        assert_eq!(panel.auto_routes, [None, None]);
        assert!(
            panel
                .upmix_description
                .as_deref()
                .is_some_and(|text| text.starts_with("Variant A makes L and R")),
            "{:?}",
            panel.upmix_description
        );
        assert_eq!(
            panel.typed_gains_off.as_deref(),
            Some("Typed gains are off: the stereo upmix places the channels itself.")
        );
        assert!(
            panel
                .typed_map_refusal
                .as_deref()
                .is_some_and(|refusal| refusal.contains("the stereo upmix")),
            "{:?}",
            panel.typed_map_refusal
        );

        let six = dir.path().join("six.wav");
        write_channels(&six, &[0; 6], 4);
        let not_stereo = audio_map_panel(
            MappedSound::Wav(six.to_string_lossy().into_owned()),
            None,
            Some("b"),
        )
        .unwrap();
        assert_eq!(
            not_stereo.upmix_description.as_deref(),
            Some(
                "The upmix takes a stereo sound, and this one has 6 channels, so the build stops \
                 at the upmix."
            )
        );
        assert!(
            postkit::upmix::upmix_wav(postkit::upmix::Upmixer::B, &six, &upmixed).is_err(),
            "the build's upmix stops on a six-channel sound"
        );

        let plain = audio_map_panel(
            MappedSound::Wav(stereo.to_string_lossy().into_owned()),
            None,
            None,
        )
        .unwrap();
        assert!(plain.upmix_lanes.is_empty());
        assert_eq!(plain.typed_map_refusal, None);
        assert_eq!(plain.typed_gains_off, None);
        assert_eq!(plain.auto_routes, [Some("L".into()), Some("R".into())]);
    }

    #[test]
    fn a_scrambling_input_order_never_reaches_the_wrap() {
        let dir = tempfile::tempdir().unwrap();
        let video = clip_at_rate(dir.path(), "24")
            .to_string_lossy()
            .into_owned();
        let stereo = dir.path().join("stereo.wav");
        write_channels(&stereo, &[0, 0], 4);
        let left = dir.path().join("mix_L.wav");
        let right = dir.path().join("mix_R.wav");
        write_mono(&left, 0, 4);
        write_mono(&right, 0, 4);
        let alternate = || Some("lrc-ls-rs-lfe".to_string());

        let upmixed = job_config_of(
            1,
            SubmitRequest {
                video_path: video.clone(),
                audio_path: Some(stereo.to_string_lossy().into_owned()),
                audio_input_order: alternate(),
                upmix: Some("a".into()),
                ..SubmitRequest::default()
            },
        );
        assert_eq!(
            upmixed.err().as_deref(),
            Some(
                "The six-channel input order and the stereo upmix both decide which DCP lane \
                 each channel lands on: use one or the other"
            )
        );

        let channel_set = job_config_of(
            1,
            SubmitRequest {
                video_path: video,
                audio_channel_files: Some(vec![
                    left.to_string_lossy().into_owned(),
                    right.to_string_lossy().into_owned(),
                ]),
                audio_input_order: alternate(),
                ..SubmitRequest::default()
            },
        );
        assert!(channel_set
            .err()
            .is_some_and(|refusal| refusal.contains("input order and a channel set")),);

        let field = |upmix: &str, channel_set: bool, order: &str| {
            input_order_field(Some(upmix.into()), channel_set, Some(order.into())).unwrap()
        };
        assert_eq!(
            field("b", false, "dcp"),
            InputOrderField {
                disabled: true,
                hint: Some("Not used: the stereo upmix places the channels itself.".into()),
            }
        );
        assert_eq!(
            field("none", true, "dcp"),
            InputOrderField {
                disabled: true,
                hint: Some("Not used: a channel set places the channels itself.".into()),
            }
        );
        assert_eq!(
            field("a", false, "lrc-ls-rs-lfe"),
            InputOrderField {
                disabled: false,
                hint: Some(
                    "The six-channel input order and the stereo upmix both decide which DCP \
                     lane each channel lands on: use one or the other."
                        .into()
                ),
            }
        );
        assert_eq!(
            field("none", false, "lrc-ls-rs-lfe"),
            InputOrderField {
                disabled: false,
                hint: None,
            }
        );
    }

    /// A short clip with a sine track, false when ffmpeg cannot build one.
    fn clip_with_sound(path: &std::path::Path) -> bool {
        std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=24",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-ac",
                "2",
                "-frames:v",
                "24",
                "-shortest",
            ])
            .arg(path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
            && path.exists()
    }

    #[test]
    fn the_sources_own_audio_becomes_the_sound_when_none_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("movie.mp4");
        if !clip_with_sound(&clip) {
            eprintln!("skipping: ffmpeg could not build the source clip");
            return;
        }

        let mut job = test_job();
        job.video_path = clip;
        job.upmix = Some(postkit::upmix::Upmixer::A);

        let lines = std::sync::Mutex::new(Vec::new());
        let prepared = prepare_audio(&job, SourceConform::default(), dir.path(), |msg| {
            lines.lock().unwrap().push(msg.to_string())
        })
        .unwrap()
        .expect("the source's own audio");
        let lines = lines.into_inner().unwrap();

        // the extracted sound goes through the rest of the chain, so the upmix
        // that follows it is what the job actually packages
        assert_eq!(prepared, dir.path().join("audio_work").join("upmix.wav"));
        let reader = WavReader::open(&prepared).unwrap();
        assert_eq!(reader.spec().channels, 6, "the upmix ran on the extraction");
        assert!(
            lines.iter().any(|line| line.contains("source's own audio")),
            "{lines:?}"
        );
    }

    #[test]
    fn audio_file_is_untouched_without_routing_or_loudness() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("sound.wav");
        write_mono(&wav, 1234, 16);

        let mut job = test_job();
        job.audio_path = Some(wav.to_string_lossy().into_owned());

        let prepared = prepare_audio(&job, SourceConform::default(), dir.path(), |_| {}).unwrap();
        assert_eq!(prepared, Some(wav));
        assert!(!dir.path().join("audio_work").exists());
    }

    #[test]
    fn the_audio_delay_reaches_the_sound_and_keeps_its_length() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("sound.wav");
        write_mono(&wav, 1234, 48_000);

        let mut job = test_job();
        job.audio_path = Some(wav.to_string_lossy().into_owned());
        job.audio_delay_ms = 100;

        let delayed = prepare_audio(&job, SourceConform::default(), dir.path(), |_| {})
            .unwrap()
            .unwrap();
        assert_eq!(delayed, dir.path().join("audio_work").join("delayed.wav"));
        let reader = WavReader::open(&delayed).unwrap();
        assert_eq!(
            reader.duration(),
            48_000,
            "a delay must not change the running time"
        );
    }

    #[test]
    fn the_conform_pulls_the_sound_up_by_one_part_in_1001() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("sound.wav");
        write_mono(&wav, 1234, 48_000);

        let mut job = test_job();
        job.audio_path = Some(wav.to_string_lossy().into_owned());
        let conform = dcpwizard_core::hfr::conform_source_to_dcp(24_000, 1_001, 24);

        let pulled_up = prepare_audio(&job, conform, dir.path(), |_| {})
            .unwrap()
            .unwrap();
        assert_eq!(pulled_up, dir.path().join("audio_work").join("pullup.wav"));
        let reader = WavReader::open(&pulled_up).unwrap();
        let expected = 48_000 * 1_000 / 1_001;
        assert!(
            reader.duration().abs_diff(expected) <= 1,
            "{} samples, expected about {expected}",
            reader.duration()
        );
    }

    #[test]
    fn a_trim_reaches_the_frames_the_sound_and_the_cue_window() {
        let dir = tempfile::tempdir().unwrap();
        let j2k = dir.path().join("j2k");
        std::fs::create_dir_all(&j2k).unwrap();
        for i in 0..48u64 {
            std::fs::write(j2k.join(format!("frame_{i:08}.j2c")), [i as u8]).unwrap();
        }
        let wav = dir.path().join("sound.wav");
        write_mono(&wav, 1234, 96_000); // 48 frames at 24 fps

        let mut job = test_job();
        job.trim_start_frames = 12;
        job.trim_end_frames = 12;

        let (trimmed_dir, trimmed_audio) =
            apply_trim(&job, &j2k, dir.path(), Some(wav), 24, None).unwrap();
        assert_eq!(dcpwizard_core::trim::frame_count(&trimmed_dir), 24);
        let reader = WavReader::open(trimmed_audio.unwrap()).unwrap();
        assert_eq!(reader.duration(), 48_000, "24 frames at 24 fps");

        let config = build_dcp_config(&job, trimmed_dir, None, None, None, Vec::new());
        assert_eq!(
            config.source_trim,
            dcpwizard_core::subtitle::SourceTrim {
                start_frames: 12,
                kept_frames: 24,
            },
            "subtitles are clamped to the frames that survived"
        );
    }

    #[test]
    fn the_scratch_a_gui_job_writes_is_gone_once_the_dcp_is_packaged() {
        let dir = tempfile::tempdir().unwrap();
        let j2k = dir.path().join("j2k");
        std::fs::create_dir_all(&j2k).unwrap();
        for i in 0..48u64 {
            std::fs::write(j2k.join(format!("frame_{i:08}.j2c")), [i as u8]).unwrap();
        }
        let wav = dir.path().join("sound.wav");
        write_mono(&wav, 1234, 96_000);
        let mut job = test_job();
        job.trim_start_frames = 12;
        job.trim_end_frames = 12;
        let (trimmed_dir, trimmed_audio) =
            apply_trim(&job, &j2k, dir.path(), Some(wav), 24, None).unwrap();
        let right = dir.path().join("right");
        std::fs::create_dir_all(right.join("j2k")).unwrap();
        std::fs::write(dir.path().join("slvs_sound.wav"), [0u8]).unwrap();
        std::fs::write(dir.path().join("hdr_tonemap.mov"), [0u8]).unwrap();
        let assetmap = dir.path().join("ASSETMAP.xml");
        std::fs::write(&assetmap, b"<AssetMap/>").unwrap();

        dcpwizard_core::intermediates::remove_intermediates(dir.path(), &[]);

        assert!(!j2k.exists());
        assert!(!trimmed_dir.exists());
        assert!(!trimmed_audio.unwrap().exists());
        assert!(!dir.path().join("audio_work").exists());
        assert!(!right.exists());
        assert!(!dir.path().join("slvs_sound.wav").exists());
        assert!(!dir.path().join("hdr_tonemap.mov").exists());
        assert!(assetmap.exists(), "the package itself must survive");
    }

    #[test]
    fn no_trim_leaves_the_frames_and_the_cue_window_alone() {
        let dir = tempfile::tempdir().unwrap();
        let j2k = dir.path().join("j2k");
        std::fs::create_dir_all(&j2k).unwrap();
        std::fs::write(j2k.join("frame_00000000.j2c"), [0u8]).unwrap();

        let job = test_job();
        let (same, audio) = apply_trim(&job, &j2k, dir.path(), None, 24, None).unwrap();
        assert_eq!(same, j2k, "an untrimmed job must not relink a thing");
        assert!(audio.is_none());
        assert_eq!(
            build_dcp_config(&job, j2k, None, None, None, Vec::new()).source_trim,
            dcpwizard_core::subtitle::SourceTrim::default()
        );
    }

    #[test]
    fn a_windowed_encode_leaves_the_frames_where_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let j2k = dir.path().join("j2k");
        std::fs::create_dir_all(&j2k).unwrap();
        for i in 0..24u64 {
            std::fs::write(j2k.join(format!("frame_{i:08}.j2c")), [i as u8]).unwrap();
        }
        let wav = dir.path().join("sound.wav");
        write_mono(&wav, 1234, 96_000);

        let mut job = test_job();
        job.trim_start_frames = 12;
        job.trim_end_frames = 12;
        let window = postkit::encode::FrameRange {
            first_frame: 12,
            frame_count: 24,
        };

        let (picture, audio) =
            apply_trim(&job, &j2k, dir.path(), Some(wav), 24, Some(window)).unwrap();
        assert_eq!(
            picture, j2k,
            "the encode already wrote only the kept frames"
        );
        assert!(
            !dir.path().join("j2k_trimmed").exists(),
            "a windowed encode must not relink a second copy of the picture"
        );
        let reader = WavReader::open(audio.unwrap()).unwrap();
        assert_eq!(reader.duration(), 48_000, "24 frames at 24 fps");
    }

    #[test]
    fn a_probed_video_is_windowed_and_a_codestream_directory_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = test_job();
        job.trim_start_frames = 12;
        job.trim_end_frames = 12;
        job.source = Some(test_source());

        let window = job_encode_window(&job, std::path::Path::new("/in/movie.mov"))
            .unwrap()
            .expect("a probed video is encoded, so it takes a window");
        assert_eq!(window.first_frame, 12);
        assert_eq!(window.frame_count, 24);

        let codestreams = dir.path().join("j2k");
        std::fs::create_dir_all(&codestreams).unwrap();
        std::fs::write(codestreams.join("frame_00000000.j2c"), [0u8]).unwrap();
        assert!(job_encode_window(&job, &codestreams).unwrap().is_none());

        job.source = None;
        assert!(
            job_encode_window(&job, std::path::Path::new("/in/movie.mov"))
                .unwrap()
                .is_none(),
            "no probed length leaves the count to the relink"
        );
    }

    #[test]
    fn panel_options_reach_the_core_config() {
        let mut job = test_job();
        job.audio_input_order = AudioInputOrder::LrcLsRsLfe;
        job.pad_head = Some("48f".into());
        job.pad_tail = Some("2s".into());
        job.pad_color = Some("#101010".into());
        job.sign_language_tag = Some("sgn-ase".into());
        job.sign_language_video = Some("/in/signer.mov".into());

        let config = build_dcp_config(
            &job,
            PathBuf::from("/out/j2k"),
            None,
            Some(PathBuf::from("/out/slvs_sound.wav")),
            Some(dcpwizard_core::sound_layout::SoundLayout::of_packaged_count(16)),
            Vec::new(),
        );

        assert_eq!(config.audio_input_order, AudioInputOrder::LrcLsRsLfe);
        assert_eq!(config.pad_head.as_deref(), Some("48f"));
        assert_eq!(config.pad_tail.as_deref(), Some("2s"));
        assert_eq!(config.pad_color.as_deref(), Some("#101010"));
        assert_eq!(config.sign_language_lang.as_deref(), Some("sgn-ase"));
        assert_eq!(
            config.sound_layout,
            Some(dcpwizard_core::sound_layout::SoundLayout::of_packaged_count(16))
        );
        assert_eq!(
            config.audio_path,
            Some(PathBuf::from("/out/slvs_sound.wav"))
        );
    }

    #[test]
    fn omitted_options_leave_the_core_defaults() {
        let config = build_dcp_config(
            &test_job(),
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        );

        assert_eq!(config.audio_input_order, AudioInputOrder::Canonical51);
        assert_eq!(config.pad_head, None);
        assert_eq!(config.pad_tail, None);
        assert_eq!(config.pad_color, None);
        assert_eq!(config.sign_language_lang, None);
        assert_eq!(config.sound_layout, None);
        assert_eq!(config.container_width, 1998);
        assert_eq!(config.frame_rate_num, 24);
        assert_eq!(config.reel_length_minutes, 0);
        assert!(config.reel_split_frames.is_empty());
    }

    #[test]
    fn upmix_variant_parses() {
        assert!(matches!(
            parse_upmixer(Some("a")).unwrap(),
            Some(postkit::upmix::Upmixer::A)
        ));
        assert!(matches!(
            parse_upmixer(Some("b")).unwrap(),
            Some(postkit::upmix::Upmixer::B)
        ));
        assert!(parse_upmixer(Some("none")).unwrap().is_none());
        assert!(parse_upmixer(None).unwrap().is_none());
        assert!(parse_upmixer(Some("c")).is_err());
    }

    #[test]
    fn upmix_turns_a_stereo_file_into_five_one() {
        let dir = tempfile::tempdir().unwrap();
        let stereo = dir.path().join("stereo.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&stereo, spec).unwrap();
        for frame in 0..4800 {
            let value = ((frame % 48) - 24) * 10_000;
            writer.write_sample(value).unwrap();
            writer.write_sample(-value).unwrap();
        }
        writer.finalize().unwrap();

        let mut job = test_job();
        job.audio_path = Some(stereo.to_string_lossy().into_owned());
        job.upmix = Some(postkit::upmix::Upmixer::B);

        let upmixed = prepare_audio(&job, SourceConform::default(), dir.path(), |_| {})
            .unwrap()
            .unwrap();
        assert_eq!(upmixed, dir.path().join("audio_work").join("upmix.wav"));
        let reader = WavReader::open(&upmixed).unwrap();
        assert_eq!(reader.spec().channels, 6);
    }

    #[test]
    fn split_timecodes_become_reel_frames() {
        assert_eq!(
            parse_split_timecodes("00:00:10, 00:01:00:12", 24).unwrap(),
            vec![240, 1452]
        );
        assert!(parse_split_timecodes("10 minutes", 24).is_err());
        assert!(parse_split_timecodes(" , ", 24).is_err());
    }

    #[test]
    fn reel_splitting_reaches_the_core_config() {
        let mut job = test_job();
        job.reel_length_minutes = 20;

        let config = build_dcp_config(
            &job,
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            parse_split_timecodes("00:00:10", 24).unwrap(),
        );

        assert_eq!(config.reel_length_minutes, 20);
        assert_eq!(config.reel_split_frames, vec![240]);
    }

    #[test]
    fn the_panels_markers_reach_the_check_and_the_build_in_order() {
        let markers = vec!["FFEC=00:58:12:03".to_string(), "FFMC=84000".to_string()];
        let job = JobConfig {
            markers: markers.clone(),
            ..test_job()
        };
        let config = build_dcp_config(
            &job,
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        );
        assert_eq!(config.markers, markers);
        assert_eq!(job_plan(&job).markers, markers);
    }

    fn config_with_composition_metadata(
        fields: CompositionMetadataFields,
        facility_code: Option<&str>,
    ) -> dcpwizard_core::dcp::DcpConfig {
        let job = JobConfig {
            composition_metadata: composition_metadata_of(&fields).unwrap(),
            facility: facility_code.map(str::to_string),
            ..test_job()
        };
        build_dcp_config(
            &job,
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        )
    }

    #[test]
    fn the_panels_composition_metadata_reaches_the_build() {
        let config = config_with_composition_metadata(
            CompositionMetadataFields {
                version_number: Some("3".into()),
                chain: Some("Odeon".into()),
                distributor: Some("Film Distributors Ltd".into()),
                facility: Some("Post House".into()),
                luminance: Some("48 candela-per-square-metre".into()),
            },
            Some("PPF"),
        );

        assert_eq!(config.version_number, Some(3));
        assert_eq!(config.chain.as_deref(), Some("Odeon"));
        assert_eq!(config.distributor.as_deref(), Some("Film Distributors Ltd"));
        assert_eq!(config.facility.as_deref(), Some("Post House"));
        let luminance = config.luminance.unwrap();
        assert_eq!(luminance.value, 48.0);
        assert_eq!(
            luminance.units,
            dcpwizard_core::cpl::LuminanceUnits::CandelaPerSquareMetre
        );
    }

    #[test]
    fn blank_composition_metadata_sets_nothing_and_the_facility_code_stays() {
        let blank = CompositionMetadataFields {
            version_number: Some(String::new()),
            chain: Some(String::new()),
            distributor: None,
            facility: Some(String::new()),
            luminance: Some(String::new()),
        };
        let config = config_with_composition_metadata(blank, Some("PPF"));

        assert_eq!(config.version_number, None);
        assert_eq!(config.chain, None);
        assert_eq!(config.distributor, None);
        assert!(config.luminance.is_none());
        assert_eq!(config.facility.as_deref(), Some("PPF"));
        let without_code =
            config_with_composition_metadata(CompositionMetadataFields::default(), None);
        assert_eq!(without_code.facility, None);
    }

    #[test]
    fn a_bad_luminance_is_refused_with_the_clis_text() {
        for spec in ["14 nits", "0 foot-lambert", "fourteen foot-lambert", "14"] {
            let fields = CompositionMetadataFields {
                luminance: Some(spec.into()),
                ..Default::default()
            };
            let refusal = composition_metadata_of(&fields).err().unwrap();
            assert_eq!(
                refusal,
                dcpwizard_core::cpl::Luminance::parse(spec).unwrap_err()
            );
        }
    }

    #[test]
    fn a_version_number_that_is_not_a_whole_number_is_refused() {
        let fields = CompositionMetadataFields {
            version_number: Some("1.5".into()),
            ..Default::default()
        };
        assert_eq!(
            composition_metadata_of(&fields).err().unwrap(),
            "--version-number: 1.5 is not a number"
        );
    }

    #[test]
    fn versions_manifest_is_loaded_and_validated() {
        let dir = tempfile::tempdir().unwrap();
        let subtitle = dir.path().join("fr.srt");
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:01,000\nbonjour\n").unwrap();
        let manifest = dir.path().join("versions.json");
        std::fs::write(
            &manifest,
            serde_json::json!([
                { "title": "Feature OV" },
                { "title": "Feature FR", "subtitle": subtitle, "subtitle_language": "fr" },
            ])
            .to_string(),
        )
        .unwrap();

        let specs = load_version_specs(Some(manifest.to_str().unwrap())).unwrap();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[1].title, "Feature FR");
        assert_eq!(specs[1].subtitle.as_deref(), Some(subtitle.as_path()));

        assert!(load_version_specs(None).unwrap().is_empty());
        assert!(load_version_specs(Some("")).unwrap().is_empty());

        let missing = dir.path().join("missing.json");
        std::fs::write(
            &missing,
            r#"[{"title": "Gone", "subtitle": "/no/such/file.srt"}]"#,
        )
        .unwrap();
        assert!(load_version_specs(Some(missing.to_str().unwrap())).is_err());
    }

    // the matroska muxer writes the tags the frames carry, so setparams stamps them
    fn tagged_clip(dir: &Path, name: &str, setparams: &str) -> PathBuf {
        let clip = dir.join(name);
        let status = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
            .arg("color=c=black:s=64x64:r=24:d=0.084")
            .args(["-vf", setparams])
            .args(["-pix_fmt", "yuv420p10le", "-c:v", "ffv1"])
            .arg(&clip)
            .status()
            .expect("ffmpeg has to run");
        assert!(
            status.success(),
            "ffmpeg could not write {}",
            clip.display()
        );
        clip
    }

    #[test]
    fn dci_hdr_reads_the_masters_own_grade_and_refuses_an_sdr_one() {
        let dir = tempfile::tempdir().unwrap();
        let panel = HdrPanelOptions {
            dci: true,
            source: None,
            peak_nits: None,
            lut: None,
            already_pq: false,
            allow_generic_tonemap: false,
        };

        let hdr10 = tagged_clip(
            dir.path(),
            "hdr10.mkv",
            "setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc",
        );
        assert_eq!(
            resolve_hdr(&panel, &hdr10, 24, 250, false, false, false).unwrap(),
            postkit::encode::SourceColour::HdrDcdm {
                source: postkit::colour::HdrSource::Hdr10,
                source_peak_nits: postkit::colour::HdrSource::DEFAULT_PEAK_NITS,
            }
        );

        let sdr = tagged_clip(
            dir.path(),
            "sdr.mkv",
            "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709",
        );
        let error = resolve_hdr(&panel, &sdr, 24, 250, false, false, false).unwrap_err();
        assert!(error.contains("--hdr-source"), "{error}");

        assert_eq!(
            resolve_hdr(&hdr_panel(), unread_master(), 24, 250, false, false, false).unwrap(),
            postkit::encode::SourceColour::AlreadyPq
        );
    }

    #[test]
    fn an_hdr_grade_named_without_dci_hdr_is_refused() {
        let named = HdrPanelOptions {
            dci: false,
            source: Some("hdr10".into()),
            peak_nits: None,
            lut: None,
            already_pq: false,
            allow_generic_tonemap: false,
        };
        let error = resolve_hdr(&named, unread_master(), 24, 250, false, false, false).unwrap_err();
        assert!(error.contains("turn DCI HDR on"), "{error}");

        let tonemapped = HdrPanelOptions {
            dci: true,
            source: None,
            peak_nits: None,
            lut: None,
            already_pq: false,
            allow_generic_tonemap: true,
        };
        let error =
            resolve_hdr(&tonemapped, unread_master(), 24, 250, false, false, false).unwrap_err();
        assert!(error.contains("lands on SDR"), "{error}");
    }

    #[test]
    fn an_hdr_to_dci_lut_becomes_the_source_colour() {
        let dir = tempfile::tempdir().unwrap();
        let lut = dir.path().join("hdr_to_dci.cube");
        std::fs::write(&lut, "LUT_3D_SIZE 2\n").unwrap();

        let panel = HdrPanelOptions {
            dci: true,
            source: None,
            peak_nits: None,
            lut: Some(lut.to_string_lossy().into_owned()),
            already_pq: false,
            allow_generic_tonemap: false,
        };
        assert_eq!(
            resolve_hdr(&panel, unread_master(), 24, 250, false, false, false).unwrap(),
            postkit::encode::SourceColour::DciLut(lut)
        );

        let missing = HdrPanelOptions {
            lut: Some(dir.path().join("gone.cube").to_string_lossy().into_owned()),
            ..panel
        };
        assert!(
            resolve_hdr(&missing, unread_master(), 24, 250, false, false, false)
                .unwrap_err()
                .contains("LUT not found")
        );
    }

    #[test]
    fn dci_hdr_rejects_the_combinations_the_cli_rejects() {
        let over_cap =
            resolve_hdr(&hdr_panel(), unread_master(), 24, 500, false, false, false).unwrap_err();
        assert!(over_cap.contains("2343750 bytes/frame"), "{over_cap}");

        assert!(resolve_hdr(&hdr_panel(), unread_master(), 24, 250, true, false, false).is_err());
        assert!(resolve_hdr(&hdr_panel(), unread_master(), 24, 250, false, true, false).is_err());
        assert!(resolve_hdr(&hdr_panel(), unread_master(), 24, 250, false, false, true).is_err());

        let two_paths = HdrPanelOptions {
            allow_generic_tonemap: true,
            ..hdr_panel()
        };
        assert!(
            resolve_hdr(&two_paths, unread_master(), 24, 250, false, false, false)
                .unwrap_err()
                .contains("Choose one HDR source path")
        );
    }

    #[test]
    fn a_plain_job_keeps_display_rgb() {
        let panel = HdrPanelOptions {
            dci: false,
            source: None,
            peak_nits: None,
            lut: None,
            already_pq: false,
            allow_generic_tonemap: false,
        };
        assert_eq!(
            resolve_hdr(&panel, unread_master(), 24, 250, true, true, true).unwrap(),
            postkit::encode::SourceColour::DisplayRgb
        );
    }

    #[test]
    fn an_hdr_source_needs_a_path_to_dci() {
        use postkit::dolby_vision::HdrType;
        use postkit::encode::SourceColour;

        assert_eq!(
            plan_hdr_source(HdrType::Sdr, &SourceColour::DisplayRgb, false).unwrap(),
            HdrSourceStep::EncodeDirectly
        );
        assert_eq!(
            plan_hdr_source(HdrType::Hdr10, &SourceColour::AlreadyPq, false).unwrap(),
            HdrSourceStep::EncodeDirectly
        );
        assert_eq!(
            plan_hdr_source(
                HdrType::Hlg,
                &SourceColour::DciLut(PathBuf::from("/luts/hdr_to_dci.cube")),
                false,
            )
            .unwrap(),
            HdrSourceStep::EncodeDirectly
        );
        assert_eq!(
            plan_hdr_source(HdrType::Hdr10, &SourceColour::DisplayRgb, true).unwrap(),
            HdrSourceStep::TonemapToSdr
        );
        assert!(plan_hdr_source(HdrType::Hdr10, &SourceColour::DisplayRgb, false).is_err());
        assert!(plan_hdr_source(HdrType::Hdr10, &SourceColour::DisplayRgbBt1886, false).is_err());
        // a P3 source is display RGB, so an HDR file labelled P3 must still say
        // how it reaches DCI instead of being matrixed straight through
        assert!(plan_hdr_source(
            HdrType::Hdr10,
            &SourceColour::DisplayRgbIn(postkit::colour::ColourSpace::P3),
            false,
        )
        .is_err());
    }

    #[test]
    fn dci_hdr_reaches_the_core_config() {
        let mut job = test_job();
        job.hdr_dci = true;
        job.source_colour = postkit::encode::SourceColour::AlreadyPq;

        let config = build_dcp_config(
            &job,
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        );
        assert!(config.hdr_dci);

        let plain = build_dcp_config(
            &test_job(),
            PathBuf::from("/out/j2k"),
            None,
            None,
            None,
            Vec::new(),
        );
        assert!(!plain.hdr_dci);
    }

    #[test]
    fn profiles_map_to_panel_controls() {
        let profiles = profile_panel_list();
        assert_eq!(profiles.len(), 4);

        let four_k = profiles.iter().find(|p| p.name == "cinema_4k").unwrap();
        assert_eq!(four_k.resolution.as_deref(), Some("4k-full"));
        assert_eq!(four_k.framerate, "24");
        assert_eq!(four_k.bandwidth, 500);
        assert_eq!(four_k.content_kind, "feature");
        assert_eq!(four_k.standard.as_deref(), Some("smpte"));

        let trailer = profiles.iter().find(|p| p.name == "trailer").unwrap();
        assert_eq!(trailer.resolution.as_deref(), Some("2k-scope"));
        assert_eq!(trailer.content_kind, "trailer");

        // the panel controls a profile names must drive the same containers the
        // job path maps back to.
        for profile in &profiles {
            let key = profile.resolution.as_deref().unwrap();
            let core = dcpwizard_core::profiles::get_profile(&profile.name).unwrap();
            assert_eq!(
                container_of(key),
                (core.resolution_width, core.resolution_height)
            );
        }
    }

    #[test]
    fn a_named_resolution_is_the_coded_raster_the_encode_lands_on() {
        let scope = geometry_for_resolution("2k-scope");
        assert_eq!(scope.forced_raster, Some((2048, 858)));
        assert_eq!(scope.container, Some((2048, 858)));

        let auto = geometry_for_resolution("auto");
        assert_eq!(auto.forced_raster, None);
        assert_eq!(auto.container, None);
    }

    #[test]
    fn the_default_resolution_keeps_the_source_raster() {
        let default = geometry_for_resolution(DEFAULT_RESOLUTION);
        assert_eq!(default.forced_raster, None);
        assert_eq!(default.container, None);
    }

    #[test]
    fn a_queued_job_comes_back_from_the_jobs_file() {
        use postkit::job_queue::{load, record, JobState};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state").join("gui-jobs.jsonl");

        let mut queued = test_job();
        queued.id = 4;
        queued.title = "Restored".into();
        queued.upmix = Some(postkit::upmix::Upmixer::A);
        queued.burn_style.colour = Some(postkit::subtitle_formats::Rgba {
            r: 1,
            g: 2,
            b: 3,
            a: 4,
        });
        queued.burn_style.effect = Some(postkit::subtitle_raster::BurnEffect::Outline);
        queued.source = Some(postkit::probe::VideoInfo {
            total_frames: 100,
            ..test_source()
        });

        record(&path, JobState::Queued, "", &queued);

        let queue = JobQueue::new(path.clone());
        assert_eq!(queue.load_jobs_file(), 0);

        let restored = queue.take_next().unwrap();
        assert_eq!(restored.id, 4);
        assert_eq!(restored.title, "Restored");
        assert_eq!(restored.burn_style, queued.burn_style);
        assert_eq!(restored.source.as_ref().unwrap().width, 1920);
        assert!(matches!(restored.upmix, Some(postkit::upmix::Upmixer::A)));

        let saved = load::<JobConfig>(&path);
        assert_eq!(saved.jobs.len(), 1);
        assert_eq!(saved.jobs[0].state, JobState::Queued);
    }

    fn write_tone(path: &Path, amplitude: f64, seconds: f64) -> Vec<i32> {
        let spec = WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        let full_scale = f64::from(1i32 << 23);
        let frames = (seconds * 48000.0) as usize;
        let samples: Vec<i32> = (0..frames)
            .map(|frame| {
                let phase = 2.0 * std::f64::consts::PI * 1000.0 * frame as f64 / 48000.0;
                (amplitude * full_scale * phase.sin()).round() as i32
            })
            .collect();
        let mut writer = WavWriter::create(path, spec).unwrap();
        for sample in &samples {
            writer.write_sample(*sample).unwrap();
        }
        writer.finalize().unwrap();
        samples
    }

    fn read_samples(path: &Path) -> Vec<i32> {
        WavReader::open(path)
            .unwrap()
            .samples::<i32>()
            .map(|sample| sample.unwrap())
            .collect()
    }

    #[test]
    fn a_gain_beside_a_loudness_target_is_applied_alone() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("tone.wav");
        let source = write_tone(&wav, 0.9, 0.5);
        let mut job = test_job();
        job.audio_gain_db = Some(-20.0 * 2f64.log10());
        job.loudness_target = Some("lufs=-20".into());

        let lines = std::sync::Mutex::new(Vec::new());
        let adjusted = finish_sound(&job, &wav, dir.path(), |line| {
            lines.lock().unwrap().push(line.to_string())
        })
        .unwrap();
        let halved = read_samples(&adjusted);
        assert_eq!(halved.len(), source.len());
        for (index, (before, after)) in source.iter().zip(&halved).enumerate() {
            let half = f64::from(*before) / 2.0;
            assert!(
                (f64::from(*after) - half).abs() <= 1.0,
                "sample {index}: {before} became {after}, not half"
            );
        }
        assert_eq!(
            lines.into_inner().unwrap(),
            vec![
                "[AUDIO] Loudness target lufs=-20 not applied: the gain sets the level",
                "[AUDIO] Applied gain/fades",
            ]
        );
    }

    #[test]
    fn a_sound_fade_in_starts_silent_and_leaves_the_tail_alone() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("tone.wav");
        let source = write_tone(&wav, 0.5, 2.0);
        let mut job = test_job();
        job.audio_fade_in_seconds = Some(1.0);

        let faded = finish_sound(&job, &wav, dir.path(), |_| {}).unwrap();
        let faded = read_samples(&faded);
        assert_eq!(faded.len(), source.len());
        assert_eq!(faded[0], 0, "the fade starts from silence");
        let tail = source.len() - 4800;
        assert_eq!(
            &faded[tail..],
            &source[tail..],
            "the second after the fade is untouched"
        );
        assert!(faded[..4800].iter().all(|sample| sample.abs() < (1 << 21)));
    }

    #[test]
    fn picture_fades_are_checked_against_the_still_hold() {
        let dir = tempfile::tempdir().unwrap();
        let card = still_image(dir.path());
        let mut job = job_config_of(
            1,
            SubmitRequest {
                timeline: Some(timeline_of(vec![timeline_clip(&card, 0, 0, 120)])),
                video_fade_in_seconds: Some(1.5),
                video_fade_out_seconds: Some(1.5),
                ..SubmitRequest::default()
            },
        )
        .unwrap();
        assert_eq!(job.still_length_frames, 120);
        assert!(checked_job_plan(&job).is_ok());
        job.video_fade_out_seconds = Some(5.5);
        let refusal = checked_job_plan(&job).err().unwrap();
        assert!(refusal.contains("video fade-out of 5.5s is longer than the 5s it fades"));
    }

    #[test]
    fn a_picture_fade_counts_from_the_first_kept_frame() {
        let mut job = test_job();
        job.video_fade_in_seconds = Some(1.0);
        job.video_fade_out_seconds = Some(1.0);
        job.source = Some(postkit::probe::VideoInfo {
            total_frames: 240,
            ..test_source()
        });
        job.trim_start_frames = 48;
        job.trim_end_frames = 96;
        let window = postkit::encode::FrameRange {
            first_frame: 48,
            frame_count: 96,
        };
        let fps = postkit::encode::FrameRate::whole(24);
        assert_eq!(
            job_video_fade_filter(&job, Some(window), fps)
                .unwrap()
                .as_deref(),
            Some("fade=t=in:st=0:d=1,fade=t=out:st=3:d=1")
        );
        assert_eq!(
            job_video_fade_filter(&job, None, fps).unwrap().as_deref(),
            Some("fade=t=in:st=2:d=1,fade=t=out:st=5:d=1"),
            "codestreams trimmed after the encode take the fade in source time"
        );
        job.video_fade_in_seconds = None;
        job.video_fade_out_seconds = None;
        assert_eq!(job_video_fade_filter(&job, Some(window), fps), Ok(None));
    }

    #[test]
    fn a_channel_set_is_measured_after_routing_and_after_the_gain() {
        const GAIN_DB: f64 = -6.0;
        let dir = tempfile::tempdir().unwrap();
        let channels = dir.path().join("channels");
        std::fs::create_dir_all(&channels).unwrap();
        let mut files = Vec::new();
        for (lane, amplitude) in [
            ("Rs", 0.1),
            ("L", 0.5),
            ("Ls", 0.1),
            ("R", 0.5),
            ("LFE", 0.05),
            ("C", 0.3),
        ] {
            let file = channels.join(format!("260810 DST_MIX_V2.3.2.{lane}.wav"));
            // past the 3 s short term window, so each channel has a curve
            write_tone(&file, amplitude, 4.0);
            files.push(file);
        }
        let routed_directly = dir.path().join("routed.wav");
        dcpwizard_core::audio_route::mix_channel_set(&files, None, &routed_directly).unwrap();
        let expected = postkit::loudness::measure_loudness(&routed_directly);
        assert!(expected.success, "{}", expected.error);

        let request = SubmitRequest {
            audio_channel_files: Some(
                files
                    .iter()
                    .map(|file| file.to_string_lossy().into_owned())
                    .collect(),
            ),
            audio_gain_db: Some(GAIN_DB),
            ..SubmitRequest::default()
        };
        let job = job_config_of(0, request).unwrap();
        let scratch_parent = dir.path().join("scratch");
        let measured = measure_job_sound(&job, &scratch_parent, |_| {}).unwrap();

        assert!(
            (measured.before.integrated_lufs - expected.integrated_lufs).abs() < 0.05,
            "measured {} LUFS, the routed track is {} LUFS",
            measured.before.integrated_lufs,
            expected.integrated_lufs
        );
        assert!(
            (measured.delivered.integrated_lufs - measured.before.integrated_lufs - GAIN_DB).abs()
                < 0.05,
            "delivered {} LUFS against {} LUFS before a {GAIN_DB} dB gain",
            measured.delivered.integrated_lufs,
            measured.before.integrated_lufs
        );
        assert!(measured.delivered.leq_m_db.is_finite() && measured.delivered.true_peak_dbtp < 0.0);
        assert_eq!(
            measured.steps,
            vec!["Routed the channel set by filename", "Applied gain/fades"]
        );
        assert_eq!(
            measured.channel_labels[..6],
            ["L", "R", "C", "LFE", "Ls", "Rs"]
        );
        let last_short_term = |channel: usize| {
            measured.delivered.channel_short_term_lufs[channel]
                .last()
                .copied()
                .flatten()
                .unwrap()
        };
        // L carries a 0.5 tone and Ls a 0.1 tone, 14 dB apart
        let left_over_left_surround = last_short_term(0) - last_short_term(4);
        assert!(
            (left_over_left_surround - 14.0).abs() < 0.2,
            "L is {left_over_left_surround} dB above Ls"
        );
        assert_eq!(
            std::fs::read_dir(&scratch_parent).unwrap().count(),
            0,
            "the scratch folder is removed"
        );
    }
}
