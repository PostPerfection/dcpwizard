pub use postkit::probe::*;

use postkit::encode::InputType;
use std::path::Path;

const JPEG_2000_CODEC_NAME: &str = "jpeg2000";

pub fn probe_video(path: &Path) -> Option<VideoInfo> {
    if postkit::encode::detect_input_type(path) != InputType::PictureMxf {
        return postkit::probe::probe_video(path);
    }
    let info = postkit::mxf_unwrap::probe_picture_mxf(path).ok()?;
    let untagged = PixelFormatInfo::default();
    Some(VideoInfo {
        codec_name: JPEG_2000_CODEC_NAME.to_string(),
        width: info.width,
        height: info.height,
        fps_num: info.edit_rate_num,
        fps_den: info.edit_rate_den,
        has_audio: false,
        total_frames: u32::try_from(info.frames).ok()?,
        pix_fmt: untagged.pix_fmt,
        color_space: untagged.color_space,
        color_range: untagged.color_range,
        color_transfer: untagged.color_transfer,
        color_primaries: untagged.color_primaries,
        bit_rate: None,
        pixel_aspect: postkit::picture_processing::PixelAspect::SQUARE,
    })
}

/// Whether the local ffmpeg build lists a given encoder (e.g. "libvpx-vp9").
pub fn ffmpeg_has_encoder(name: &str) -> bool {
    ffmpeg_lists("-encoders", name)
}

/// Whether the local ffmpeg build lists a given decoder (e.g. "apv").
pub fn ffmpeg_has_decoder(name: &str) -> bool {
    ffmpeg_lists("-decoders", name)
}

/// The source's primary video codec name via ffprobe (e.g. "apv", "h264").
pub fn source_video_codec(path: &Path) -> Result<String, String> {
    let probed = ffprobe_json(
        path,
        &[
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name",
        ],
    )?;
    ffprobe_text(&probed["streams"][0], "codec_name")
        .ok_or_else(|| format!("no video stream found in {}", path.display()))
}

/// Fail loud unless the local ffmpeg can decode the source's video codec. Admits
/// any format ffmpeg decodes (e.g. APV once ffmpeg gained the decoder).
pub fn ensure_video_decodable(path: &Path) -> Result<(), String> {
    let codec = source_video_codec(path)?;
    if !ffmpeg_has_decoder(&codec) {
        return Err(format!(
            "ffmpeg has no decoder for video codec '{codec}'; cannot decode {}",
            path.display()
        ));
    }
    Ok(())
}

/// Match `name` in the second column of `ffmpeg -encoders`/`-decoders` output.
fn ffmpeg_lists(flag: &str, name: &str) -> bool {
    let output = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", flag])
        .output();
    match output {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).lines().any(|line| {
            let mut cols = line.split_whitespace();
            let _flags = cols.next();
            cols.next() == Some(name)
        }),
        _ => false,
    }
}
