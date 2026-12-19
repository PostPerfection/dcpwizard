mod common;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use common::{FPS, H, W, encode_solid};
use dcpwizard_core::encode::xyz_route;
use dcpwizard_core::export::{ExportConfig, ExportFormat, export_dcp};
use postkit::colour::ColourSpace;

const REC709_GAMMA: f64 = 2.2;
const BT1886_GAMMA: f64 = 2.4;

fn wrap_picture(codestreams: Vec<std::path::PathBuf>, mxf: &Path) {
    let track = postkit::mxf_wrap::mxf_wrap(&postkit::mxf_wrap::MxfWrapOptions {
        input_files: codestreams,
        output: mxf.to_path_buf(),
        essence_type: postkit::mxf_wrap::EssenceType::J2k,
        standard: postkit::mxf_wrap::MxfStandard::AsDcp,
        fps_num: FPS,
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
}

fn decoded_centre_pixels(movie: &Path) -> Vec<[u16; 3]> {
    let output = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(movie)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb48le", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(
        output.status.success(),
        "ffmpeg could not decode {}: {}",
        movie.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let frame_bytes = (W * H * 6) as usize;
    let centre = ((H / 2 * W + W / 2) * 6) as usize;
    output
        .stdout
        .chunks_exact(frame_bytes)
        .map(|frame| {
            let sample = |offset: usize| {
                u16::from_le_bytes([frame[centre + offset], frame[centre + offset + 1]])
            };
            [sample(0), sample(2), sample(4)]
        })
        .collect()
}

#[test]
fn a_prores_export_gives_back_the_rec709_master_the_dcp_was_made_from() {
    assert_export_gives_back_the_master(ColourSpace::Rec709, REC709_GAMMA);
}

#[test]
fn a_prores_export_gives_back_the_bt1886_master_the_dcp_was_made_from() {
    assert_export_gives_back_the_master(ColourSpace::Rec1886, BT1886_GAMMA);
}

fn assert_export_gives_back_the_master(space: ColourSpace, gamma: f64) {
    let linear = |code16: u16| (f64::from(code16) / 65535.0).powf(gamma);
    let directory = tempfile::tempdir().unwrap();
    let route = xyz_route(space).unwrap();
    let masters = [
        [65535u16, 65535, 65535],
        [30000, 30000, 30000],
        [50000, 20000, 10000],
    ];
    let codestreams = masters
        .iter()
        .enumerate()
        .map(|(index, rgb16)| {
            encode_solid(
                *rgb16,
                route,
                &directory.path().join(format!("frame_{index}")),
            )
        })
        .collect();
    let picture = directory.path().join("picture.mxf");
    wrap_picture(codestreams, &picture);
    let movie = directory.path().join("master.mov");

    export_dcp(
        &ExportConfig {
            input: picture,
            output_path: movie.clone(),
            format: ExportFormat::ProRes,
            master_colourspace: space,
            quality_crf: 0,
            audio_mxf: None,
            kdm: None,
            recipient_key: None,
            keys: None,
        },
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap();

    // the J2K encode, the 12-bit X'Y'Z' step and ProRes at 10 bits, measured at 0.001 on white
    const TOLERANCE_LINEAR: f64 = 0.002;
    let decoded = decoded_centre_pixels(&movie);
    assert_eq!(decoded.len(), masters.len());
    for (master, exported) in masters.iter().zip(&decoded) {
        for channel in 0..3 {
            let error = (linear(exported[channel]) - linear(master[channel])).abs();
            assert!(
                error <= TOLERANCE_LINEAR,
                "{space:?}: {master:?} exported as {exported:?}, channel {channel} is {error} off in linear light"
            );
        }
    }
}
