//! `create --audio-map 1:L,2:R,1:C@-6`: the mapped WAV carries the source
//! channels where the map put them, at the gains it asked for, and packages into
//! a DCP.

use std::path::{Path, PathBuf};

use dcpwizard_core::audio_map::apply_audio_map;
use dcpwizard_core::dcp::{DcpConfig, create_dcp};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

const SAMPLE_RATE: u32 = 48_000;
const BITS_PER_SAMPLE: u16 = 24;
const FPS: u32 = 24;
const FRAMES: u64 = 6;
const WIDTH: u32 = 2048;
const HEIGHT: u32 = 1080;

const LEFT_SAMPLE: i32 = 1 << 22;
const RIGHT_SAMPLE: i32 = 1 << 20;
/// -6 dB as an amplitude factor.
const HALF_GAIN: f64 = 0.501_187_233_627_272_3;

const FIVE_ONE_CHANNELS: usize = 6;

const MAP: &str = "1:L,2:R,1:C@-6";

fn write_stereo(path: &Path, frames: usize) -> PathBuf {
    let spec = WavSpec {
        channels: 2,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: BITS_PER_SAMPLE,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(path, spec).unwrap();
    for _ in 0..frames {
        writer.write_sample(LEFT_SAMPLE).unwrap();
        writer.write_sample(RIGHT_SAMPLE).unwrap();
    }
    writer.finalize().unwrap();
    path.to_path_buf()
}

fn make_frames(dir: &Path, count: u64) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let seed = dir.join("seed.j2c");
    dcpwizard_core::pad::generate_black_frame(WIDTH, HEIGHT, FPS, &seed).expect("encode frame");
    for index in 0..count {
        std::fs::copy(&seed, dir.join(format!("frame_{index:05}.j2c"))).unwrap();
    }
    std::fs::remove_file(&seed).unwrap();
    dir.to_path_buf()
}

#[test]
fn a_mapped_stereo_source_lands_on_the_named_lanes_at_the_named_gains() {
    let dir = tempfile::tempdir().unwrap();
    let frames = (FRAMES * SAMPLE_RATE as u64 / FPS as u64) as usize;
    let source = write_stereo(&dir.path().join("stereo.wav"), frames);
    let mapped = dir.path().join("mapped.wav");

    let applied = apply_audio_map(MAP, &source, &mapped).expect("the map applies");
    assert_eq!(applied.report.input_channels, 2);
    assert_eq!(
        applied.report.output_channels, FIVE_ONE_CHANNELS,
        "the centre lane widens the track to 5.1"
    );
    assert_eq!(applied.report.frames, frames);
    assert_eq!(applied.report.clipped_samples, 0);
    assert!(
        !applied.pure_routing,
        "a -6 dB cell means the samples were scaled, not just moved"
    );

    let mut reader = WavReader::open(&mapped).unwrap();
    assert_eq!(reader.spec().channels as usize, FIVE_ONE_CHANNELS);
    assert_eq!(reader.spec().bits_per_sample, BITS_PER_SAMPLE);
    let first: Vec<i32> = reader
        .samples::<i32>()
        .take(FIVE_ONE_CHANNELS)
        .map(|sample| sample.unwrap())
        .collect();
    assert_eq!(first[0], LEFT_SAMPLE, "L is the first source channel");
    assert_eq!(first[1], RIGHT_SAMPLE, "R is the second source channel");
    let want_centre = (LEFT_SAMPLE as f64 * HALF_GAIN).round() as i32;
    assert_eq!(
        first[2], want_centre,
        "C is L at -6 dB, which is half its amplitude within rounding"
    );
    assert_eq!(
        &first[3..],
        &[0, 0, 0],
        "the lanes the map named nothing for are silent"
    );

    let out = dir.path().join("dcp");
    let config = DcpConfig {
        title: "Mapping".into(),
        standard: dcpwizard_core::Standard::Smpte,
        resolution: dcpwizard_core::Resolution::TwoK,
        content_type: dcpwizard_core::ContentType::Test,
        frame_rate_num: FPS,
        frame_rate_den: 1,
        output_dir: out.clone(),
        j2k_dir: Some(make_frames(&dir.path().join("j2k"), FRAMES)),
        audio_path: Some(mapped),
        ..Default::default()
    };
    assert_eq!(create_dcp(&config), 0, "the mapped sound must package");
    assert!(
        std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().starts_with("CPL_")),
        "a mapped create must produce a package"
    );
}

const TWO_REEL_FRAMES: u64 = 2 * FPS as u64;

const SEVEN_ONE_AND_ACCESSIBILITY: &str = "1:L,2:R,3:C,4:LFE,5:Ls,6:Rs,7:BsL,8:BsR,9:HI,10:VI";

fn write_numbered_channels(path: &Path, channels: u16, frames: usize) -> PathBuf {
    let spec = WavSpec {
        channels,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: BITS_PER_SAMPLE,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(path, spec).unwrap();
    for _ in 0..frames {
        for channel in 1..=i32::from(channels) {
            writer.write_sample(channel * 1000).unwrap();
        }
    }
    writer.finalize().unwrap();
    path.to_path_buf()
}

fn file_starting_with(package: &Path, prefix: &str) -> PathBuf {
    std::fs::read_dir(package)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(prefix))
        })
        .unwrap_or_else(|| panic!("no {prefix} file in {}", package.display()))
}

#[test]
fn a_mapped_seven_one_with_hi_and_vi_is_labelled_the_same_in_the_mxf_and_the_cpl() {
    let dir = tempfile::tempdir().unwrap();
    let frames = (TWO_REEL_FRAMES * SAMPLE_RATE as u64 / FPS as u64) as usize;
    let source = write_numbered_channels(&dir.path().join("ten.wav"), 10, frames);
    let mapped = dir.path().join("mapped.wav");
    apply_audio_map(SEVEN_ONE_AND_ACCESSIBILITY, &source, &mapped).unwrap();
    let plan = dcpwizard_core::preflight::CreatePlan {
        audio: Some(source),
        audio_map: Some(SEVEN_ONE_AND_ACCESSIBILITY.into()),
        ..Default::default()
    };
    let sound_layout = plan.sound_layout().unwrap();
    let j2k_dir = make_frames(&dir.path().join("j2k"), TWO_REEL_FRAMES);

    for reel_split_frames in [vec![], vec![TWO_REEL_FRAMES / 2]] {
        let split = !reel_split_frames.is_empty();
        let out = dir.path().join(format!("dcp_split_{split}"));
        let config = DcpConfig {
            title: "Seven One".into(),
            standard: dcpwizard_core::Standard::Smpte,
            resolution: dcpwizard_core::Resolution::TwoK,
            content_type: dcpwizard_core::ContentType::Test,
            frame_rate_num: FPS,
            frame_rate_den: 1,
            output_dir: out.clone(),
            j2k_dir: Some(j2k_dir.clone()),
            audio_path: Some(mapped.clone()),
            sound_layout: sound_layout.clone(),
            reel_split_frames,
            ..Default::default()
        };
        assert_eq!(create_dcp(&config), 0);
        let result = dcpwizard_core::verify::verify_dcp(&out);
        assert!(result.valid, "split {split}: {:?}", result.errors);

        let cpl = std::fs::read_to_string(file_starting_with(&out, "CPL_")).unwrap();
        assert!(
            cpl.contains("71/L,R,C,LFE,Lss,Rss,HI,VIN,-,-,Lrs,Rrs,-,-,-,-"),
            "split {split}: {cpl}"
        );

        let mut reader = asdcplib::pcm::MxfReader::new();
        reader
            .open_read(file_starting_with(&out, "sound_").to_str().unwrap())
            .unwrap();
        assert_eq!(reader.mca_labels().unwrap().soundfield_groups, 1);
        let mut channel_tags: Vec<(u32, String)> = reader
            .mca_label_subdescriptors()
            .unwrap()
            .into_iter()
            .filter_map(|label| Some((label.channel_id?, label.tag_symbol)))
            .collect();
        channel_tags.sort();
        assert_eq!(
            channel_tags,
            [
                (1, "chL"),
                (2, "chR"),
                (3, "chC"),
                (4, "chLFE"),
                (5, "chLss"),
                (6, "chRss"),
                (7, "chHI"),
                (8, "chVIN"),
                (11, "chLrs"),
                (12, "chRrs"),
            ]
            .map(|(channel, tag)| (channel, tag.to_string())),
            "split {split}"
        );

        let bytes_per_frame = 16 * SAMPLE_RATE as usize / FPS as usize * 3;
        let mut frame = vec![0u8; bytes_per_frame];
        reader.read_frame(0, &mut frame, None, None).unwrap();
        let samples: Vec<i32> = frame[..16 * 3]
            .chunks(3)
            .map(|bytes| i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8)
            .collect();
        assert_eq!(
            samples,
            [1, 2, 3, 4, 5, 6, 9, 10, 0, 0, 7, 8, 0, 0, 0, 0].map(|channel| channel * 1000),
            "split {split}"
        );
    }
}

#[test]
fn the_accessibility_channel_flags_are_refused_beside_a_map() {
    let dir = tempfile::tempdir().unwrap();
    let plan = dcpwizard_core::preflight::CreatePlan {
        audio: Some(write_numbered_channels(&dir.path().join("ten.wav"), 10, 1)),
        audio_map: Some(SEVEN_ONE_AND_ACCESSIBILITY.into()),
        hi_channel: Some(8),
        ..Default::default()
    };
    let error = plan.sound_layout().unwrap_err();
    assert!(error.contains("--hi-channel"), "{error}");
}
