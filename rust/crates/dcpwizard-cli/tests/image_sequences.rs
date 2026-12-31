use assert_cmd::Command;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const WIDTH: u32 = 2048;
const HEIGHT: u32 = 1080;
const FRAME_RATE: u32 = 24;
const FRAMES: u32 = 24;
const DCI_PRECISION_BITS: u8 = 12;
const DCI_COMPONENTS: usize = 3;
const CODESTREAM_BUFFER_BYTES: usize = 4 * 1024 * 1024;

struct StillFormat {
    extension: &'static str,
    // ffmpeg's image encoders each take one of the source's pixel layouts
    pixel_format: &'static str,
}

const STILL_FORMATS: [StillFormat; 6] = [
    StillFormat {
        extension: "png",
        pixel_format: "rgb48be",
    },
    StillFormat {
        extension: "dpx",
        pixel_format: "rgb48le",
    },
    StillFormat {
        extension: "exr",
        pixel_format: "gbrpf32le",
    },
    StillFormat {
        extension: "bmp",
        pixel_format: "bgr24",
    },
    StillFormat {
        extension: "tiff",
        pixel_format: "rgb48le",
    },
    StillFormat {
        extension: "jpg",
        pixel_format: "yuvj420p",
    },
];

fn write_sequence(directory: &Path, format: &StillFormat) -> PathBuf {
    let sequence = directory.join(format.extension);
    std::fs::create_dir_all(&sequence).unwrap();
    let seconds = f64::from(FRAMES) / f64::from(FRAME_RATE);
    let made = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg(format!(
            "testsrc=size={WIDTH}x{HEIGHT}:rate={FRAME_RATE}:duration={seconds}"
        ))
        .args(["-pix_fmt", format.pixel_format])
        .arg(sequence.join(format!("frame_%03d.{}", format.extension)))
        .output()
        .expect("ffmpeg has to run");
    assert!(
        made.status.success(),
        "ffmpeg could not write the {} sequence: {}",
        format.extension,
        String::from_utf8_lossy(&made.stderr)
    );
    assert_eq!(
        std::fs::read_dir(&sequence).unwrap().count(),
        FRAMES as usize,
        "one still per frame"
    );
    sequence
}

fn only_file_starting_with(directory: &Path, prefix: &str) -> PathBuf {
    let mut found: Vec<PathBuf> = std::fs::read_dir(directory)
        .expect("the package directory has to be readable")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(prefix))
        })
        .collect();
    found.sort();
    assert_eq!(found.len(), 1, "one {prefix}* in {}", directory.display());
    found.remove(0)
}

fn assert_picture_decodes(picture_mxf: &Path, source: &str) {
    let mut reader = asdcplib::jp2k::MxfReader::new();
    reader
        .open_read(&picture_mxf.to_string_lossy())
        .expect("the picture MXF has to open");
    assert_eq!(
        reader
            .picture_descriptor()
            .expect("picture descriptor")
            .container_duration,
        FRAMES,
        "a {source} sequence packages one frame per still"
    );
    let mut buffer = vec![0u8; CODESTREAM_BUFFER_BYTES];
    for index in 0..FRAMES {
        let read = reader
            .read_frame(index, &mut buffer, None, None)
            .unwrap_or_else(|e| panic!("{source} frame {index} has to read: {e}"));
        let frame = postkit::grok_decoder::decode(buffer[..read].to_vec(), 0)
            .unwrap_or_else(|e| panic!("{source} frame {index} has to decode: {e}"));
        assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT), "{source}");
        assert_eq!(frame.precision, DCI_PRECISION_BITS, "{source}");
        assert_eq!(frame.components.len(), DCI_COMPONENTS, "{source}");
        assert!(
            frame.components[0].iter().any(|&code| code > 0),
            "{source} frame {index} decoded to an all-black picture"
        );
    }
}

#[test]
fn create_packages_every_image_sequence_format_the_readme_names() {
    let directory = TempDir::new().unwrap();
    let config_home = TempDir::new().unwrap();

    for format in &STILL_FORMATS {
        let sequence = write_sequence(directory.path(), format);
        let output = directory.path().join(format!("dcp_{}", format.extension));
        Command::cargo_bin("dcpwizard")
            .unwrap()
            .env("XDG_CONFIG_HOME", config_home.path())
            .args([
                "create",
                "--title",
                "Sequence",
                "--video",
                sequence.to_str().unwrap(),
                "-o",
                output.to_str().unwrap(),
                "--twok",
            ])
            .assert()
            .success();

        let out = output.join("Sequence");
        assert_picture_decodes(&only_file_starting_with(&out, "picture_"), format.extension);
        assert!(
            dcpwizard_core::verify::verify_dcp(&out).valid,
            "a {} sequence must package a valid DCP",
            format.extension
        );
        // the concat list and the codestreams are scratch, not part of the package
        for scratch in ["frames.ffconcat", "j2k"] {
            assert!(
                !out.join(scratch).exists(),
                "{scratch} was left inside the {} package",
                format.extension
            );
        }
    }
}

#[test]
fn an_isdcf_named_sequence_takes_its_aspect_from_the_images() {
    let directory = TempDir::new().unwrap();
    let config_home = TempDir::new().unwrap();
    let sequence = write_sequence(directory.path(), &STILL_FORMATS[0]);
    let output = directory.path().join("dcp");
    Command::cargo_bin("dcpwizard")
        .unwrap()
        .env("XDG_CONFIG_HOME", config_home.path())
        .args(["create", "--title", "Sequence", "--video"])
        .arg(&sequence)
        .arg("-o")
        .arg(&output)
        .args(["--twok", "--isdcf-name", "--isdcf-date", "2026-08-16"])
        .assert()
        .success();

    // 2048x1080 is the full container, where a name with no raster says flat
    let package = output.join("Sequence_FTR-1_C_XX-XX_MOS_2K_20260816_SMPTE_OV");
    assert!(
        dcpwizard_core::verify::verify_dcp(&package).valid,
        "{} has to hold the package",
        package.display()
    );
}

const TRANSCODE_FRAME_RATE: u32 = 25;
const TRANSCODE_FRAMES: u32 = 50;
const TRANSCODE_SIZE: &str = "64x64";

fn write_transcode_master(directory: &Path) -> PathBuf {
    let master = directory.join("master.mkv");
    let seconds = f64::from(TRANSCODE_FRAMES) / f64::from(TRANSCODE_FRAME_RATE);
    let made = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg(format!(
            "testsrc=size={TRANSCODE_SIZE}:rate={TRANSCODE_FRAME_RATE}:duration={seconds}"
        ))
        .args(["-c:v", "ffv1"])
        .arg(&master)
        .output()
        .expect("ffmpeg has to run");
    assert!(
        made.status.success(),
        "ffmpeg could not write the master: {}",
        String::from_utf8_lossy(&made.stderr)
    );
    master
}

#[test]
fn transcode_writes_one_still_per_source_frame_at_the_source_rate() {
    let directory = TempDir::new().unwrap();
    let master = write_transcode_master(directory.path());
    let stills = directory.path().join("stills");

    Command::cargo_bin("dcpwizard")
        .unwrap()
        .args(["transcode", "--input", master.to_str().unwrap()])
        .args(["--output", stills.to_str().unwrap()])
        .args(["--format", "png", "--bit-depth", "8"])
        .assert()
        .success();

    let written = std::fs::read_dir(&stills)
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "png"))
        .count();
    assert_eq!(
        written, TRANSCODE_FRAMES as usize,
        "a {TRANSCODE_FRAME_RATE} fps master was resampled"
    );
}

#[test]
fn transcode_with_progress_prints_lines_up_to_the_whole_master() {
    let directory = TempDir::new().unwrap();
    let master = write_transcode_master(directory.path());
    let stills = directory.path().join("stills");

    let run = Command::cargo_bin("dcpwizard")
        .unwrap()
        .args(["transcode", "--input", master.to_str().unwrap()])
        .args(["--output", stills.to_str().unwrap()])
        .args(["--format", "png", "--bit-depth", "8", "--progress"])
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{stderr}");
    let progress: Vec<(u64, u64)> = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("progress transcode "))
        .map(|counts| {
            let (done, total) = counts.split_once(' ').unwrap();
            (done.parse().unwrap(), total.parse().unwrap())
        })
        .collect();
    let (done, total) = *progress.last().expect("no progress line printed");
    assert!(total > 0);
    assert_eq!(done, total, "{stderr}");
}

#[test]
fn transcode_refuses_an_image_format_it_does_not_know() {
    let directory = TempDir::new().unwrap();
    let master = write_transcode_master(directory.path());
    let stills = directory.path().join("stills");

    Command::cargo_bin("dcpwizard")
        .unwrap()
        .args(["transcode", "--input", master.to_str().unwrap()])
        .args(["--output", stills.to_str().unwrap()])
        .args(["--format", "jpeg2000"])
        .assert()
        .failure();

    assert!(
        !stills.exists(),
        "a refused format still wrote {}",
        stills.display()
    );
}
