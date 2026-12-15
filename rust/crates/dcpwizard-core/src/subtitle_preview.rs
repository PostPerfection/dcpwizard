//! The subtitle file the embedded preview hands g2g-player or the grok player.
//!
//! g2g-player reads SRT, ASS/SSA and WebVTT as they stand, so every other format
//! the job takes, and the timed text a built DCP packages, is written out as SRT
//! before the preview can show it. Times stay source-relative for a source file
//! and composition-relative for a package, which is what the preview plays.

use std::path::{Path, PathBuf};

use postkit::subtitle_formats::ass::format_ass;
use postkit::subtitle_formats::load::load_styled_cues;

use crate::subtitle_extract::{Cue, PackagedTrack, extract_track_cues, to_srt};

/// What g2g-player reads as it stands, so the preview opens the file the job
/// packages rather than a copy of it.
const PLAYABLE_EXTENSIONS: [&str; 5] = ["srt", "ass", "ssa", "vtt", "webvtt"];

/// What `subtitle_extract` reads: ST 428-7 DCST or Interop DCSubtitle, loose or
/// MXF wrapped.
pub(crate) const PACKAGED_EXTENSIONS: [&str; 2] = ["xml", "mxf"];

/// One file per preview slot, so a second preview replaces the track it wrote
/// last time instead of filling the work dir.
const SUBTITLE_PREVIEW_FILE: &str = "preview-subtitle";
const CAPTION_PREVIEW_FILE: &str = "preview-closed-caption";

fn preview_path(work_dir: &Path, track: PackagedTrack, extension: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(work_dir)
        .map_err(|e| format!("cannot create {}: {e}", work_dir.display()))?;
    let name = match track {
        PackagedTrack::Subtitle => SUBTITLE_PREVIEW_FILE,
        PackagedTrack::ClosedCaption => CAPTION_PREVIEW_FILE,
    };
    Ok(work_dir.join(name).with_extension(extension))
}

/// A subtitle file the preview player can render. A file g2g-player reads is handed
/// over as it stands, a packaged track is written out as SRT and any other
/// source as ASS, which keeps its styling and placement, under `work_dir`.
///
/// `input` is a subtitle file the job packages or a built DCP directory, and
/// `track` picks which timed-text track of a DCP is read. `frame_rate` reads the
/// frame counts of Spruce STL.
pub fn playable_subtitle_file(
    input: &Path,
    track: PackagedTrack,
    frame_rate: f64,
    work_dir: &Path,
) -> Result<PathBuf, String> {
    let extension = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if input.is_dir() || PACKAGED_EXTENSIONS.contains(&extension.as_str()) {
        return packaged_track_as_srt(input, track, work_dir);
    }
    if input.is_file() && PLAYABLE_EXTENSIONS.contains(&extension.as_str()) {
        return Ok(input.to_path_buf());
    }
    let cues = load_styled_cues(input, frame_rate)?.cues;
    let output = preview_path(work_dir, track, "ass")?;
    std::fs::write(&output, format_ass(&cues)?)
        .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    Ok(output)
}

pub fn packaged_track_as_srt(
    input: &Path,
    track: PackagedTrack,
    work_dir: &Path,
) -> Result<PathBuf, String> {
    let cues: Vec<Cue> = extract_track_cues(input, track)?
        .into_iter()
        .filter(|cue| !cue.text.trim().is_empty())
        .collect();
    if cues.is_empty() {
        return Err(format!(
            "no cues the preview can show in {}",
            input.display()
        ));
    }
    let output = preview_path(work_dir, track, "srt")?;
    std::fs::write(&output, to_srt(&cues))
        .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dcst_xml_becomes_srt_the_preview_can_show() {
        let dir = tempfile::tempdir().unwrap();
        let xml = dir.path().join("subs.xml");
        std::fs::write(
            &xml,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<dcst:SubtitleReel xmlns:dcst="http://www.smpte-ra.org/schemas/428-7/2010/DCST">
  <dcst:TimeCodeRate>24</dcst:TimeCodeRate>
  <dcst:SubtitleList>
    <dcst:Font>
      <dcst:Subtitle SpotNumber="1" TimeIn="00:00:01:12" TimeOut="00:00:03:00">
        <dcst:Text>First line</dcst:Text>
        <dcst:Text>second line</dcst:Text>
      </dcst:Subtitle>
    </dcst:Font>
  </dcst:SubtitleList>
</dcst:SubtitleReel>"#,
        )
        .unwrap();
        let work = dir.path().join("preview-subtitles");

        let output = playable_subtitle_file(&xml, PackagedTrack::Subtitle, 24.0, &work).unwrap();

        assert_eq!(output, work.join("preview-subtitle.srt"));
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            "1\n00:00:01,500 --> 00:00:03,000\nFirst line\nsecond line\n\n"
        );
    }

    #[test]
    fn a_file_g2g_player_reads_itself_is_handed_over_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("cues.SRT");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nhi\n").unwrap();

        let output = playable_subtitle_file(
            &srt,
            PackagedTrack::Subtitle,
            24.0,
            &dir.path().join("work"),
        )
        .unwrap();

        assert_eq!(output, srt);
    }

    #[test]
    fn a_caption_track_is_written_beside_the_subtitle_one() {
        let dir = tempfile::tempdir().unwrap();
        let xml = dir.path().join("captions.xml");
        std::fs::write(
            &xml,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<dcst:SubtitleReel xmlns:dcst="http://www.smpte-ra.org/schemas/428-7/2010/DCST">
  <dcst:TimeCodeRate>24</dcst:TimeCodeRate>
  <dcst:SubtitleList>
    <dcst:Font>
      <dcst:Subtitle SpotNumber="1" TimeIn="00:00:02:00" TimeOut="00:00:04:00">
        <dcst:Text>A caption</dcst:Text>
      </dcst:Subtitle>
    </dcst:Font>
  </dcst:SubtitleList>
</dcst:SubtitleReel>"#,
        )
        .unwrap();
        let work = dir.path().join("preview-subtitles");

        let output =
            playable_subtitle_file(&xml, PackagedTrack::ClosedCaption, 24.0, &work).unwrap();

        assert_eq!(output, work.join("preview-closed-caption.srt"));
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            "1\n00:00:02,000 --> 00:00:04,000\nA caption\n\n"
        );
    }

    #[test]
    fn a_format_with_no_cue_reader_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let sbv = dir.path().join("captions.sbv");
        std::fs::write(&sbv, "0:00:01.000,0:00:02.000\nhi\n").unwrap();

        let error = playable_subtitle_file(
            &sbv,
            PackagedTrack::Subtitle,
            24.0,
            &dir.path().join("work"),
        )
        .expect_err("no reader");

        assert!(error.contains(".sbv"), "got: {error}");
    }

    #[test]
    fn a_styled_source_g2g_player_cannot_read_is_written_as_ass_with_its_styling() {
        let dir = tempfile::tempdir().unwrap();
        let spruce = dir.path().join("cues.stl");
        std::fs::write(&spruce, "00:00:01:12 , 00:00:02:00 , ^Ileaning^I\n").unwrap();

        let output = playable_subtitle_file(
            &spruce,
            PackagedTrack::Subtitle,
            24.0,
            &dir.path().join("work"),
        )
        .unwrap();

        assert_eq!(output.extension().unwrap(), "ass");
        let read =
            postkit::subtitle_formats::ass::parse_ass(&std::fs::read_to_string(&output).unwrap())
                .unwrap();
        assert_eq!(read.cues[0].start_ms, 1500);
        assert!(read.cues[0].runs[0].italic);
    }
}
