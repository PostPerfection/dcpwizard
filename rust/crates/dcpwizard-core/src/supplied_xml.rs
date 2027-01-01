use crate::subtitle::SubtitleOptions;
use postkit::subtitle_formats::{StyledCue, StyledRun};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const SMPTE_ROOT: &str = "SubtitleReel";
const PLACEHOLDER_RATE: u32 = 24;
const OPEN_TYPE_CFF_SIGNATURE: &[u8] = b"OTTO";

struct EmbeddedResource {
    id: Uuid,
    extension: &'static str,
    bytes: Vec<u8>,
}

// asdcp-unwrap names an extracted resource by its uuid with no extension
fn file_named_by_id(xml: &Path, id: Uuid, extensions: &[&str]) -> Result<Option<PathBuf>, String> {
    let directory = match xml.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let cannot_list =
        |error: std::io::Error| format!("cannot list {}: {error}", directory.display());
    for entry in std::fs::read_dir(directory).map_err(cannot_list)? {
        let path = entry.map_err(cannot_list)?.path();
        let named_by_id = path
            .file_stem()
            .and_then(|stem| Uuid::try_parse(stem.to_str()?).ok())
            == Some(id);
        let extension_fits = path.extension().is_none_or(|extension| {
            extensions
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        });
        if named_by_id && extension_fits && path.is_file() {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn read_resource(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn font_bytes(xml: &Path, id: Uuid, options: &SubtitleOptions) -> Result<Vec<u8>, String> {
    if let Some(font) = file_named_by_id(xml, id, &["ttf", "otf"])? {
        let bytes = read_resource(&font)?;
        crate::subtitle::check_font_size(&bytes)?;
        return Ok(bytes);
    }
    let mut cues: Vec<StyledCue> = crate::subtitle_extract::read_subtitle_asset(xml)?
        .into_iter()
        .map(|cue| StyledCue::text(cue.start_ms, cue.end_ms, vec![StyledRun::plain(&cue.text)]))
        .collect();
    // a font subset needs a character, and a document with only images has none
    if cues.is_empty() {
        cues = crate::subtitle::placeholder_styled_cues(PLACEHOLDER_RATE);
    }
    let font = match &options.font_path {
        Some(path) => path.clone(),
        None => crate::subtitle::system_font()?,
    };
    crate::subtitle::font_bytes_to_embed(&font, &cues, options.no_subset)
}

fn read_resources(xml: &Path, options: &SubtitleOptions) -> Result<Vec<EmbeddedResource>, String> {
    let text = std::fs::read_to_string(xml)
        .map_err(|error| format!("cannot read {}: {error}", xml.display()))?;
    let document = roxmltree::Document::parse(&text)
        .map_err(|error| format!("cannot read {}: {error}", xml.display()))?;
    if !document.root_element().has_tag_name(SMPTE_ROOT) {
        return Ok(Vec::new());
    }
    let mut resources: Vec<EmbeddedResource> = Vec::new();
    for node in document.descendants() {
        let is_font = node.has_tag_name("LoadFont");
        if !is_font && !node.has_tag_name("Image") {
            continue;
        }
        let name = node.text().unwrap_or_default().trim();
        let id = Uuid::try_parse(name).map_err(|_| {
            format!(
                "{} has a {} that is no urn:uuid: '{name}'",
                xml.display(),
                node.tag_name().name()
            )
        })?;
        if resources.iter().any(|resource| resource.id == id) {
            continue;
        }
        resources.push(if is_font {
            let bytes = font_bytes(xml, id, options)?;
            let extension = if bytes.starts_with(OPEN_TYPE_CFF_SIGNATURE) {
                "otf"
            } else {
                "ttf"
            };
            EmbeddedResource {
                id,
                extension,
                bytes,
            }
        } else {
            let image = file_named_by_id(xml, id, &["png"])?.ok_or_else(|| {
                format!(
                    "{} shows the image {id}, and no file beside it has that name: put it there \
                     as {id}.png",
                    xml.display()
                )
            })?;
            EmbeddedResource {
                id,
                extension: "png",
                bytes: read_resource(&image)?,
            }
        });
    }
    Ok(resources)
}

pub(crate) fn check_resources(xml: &Path, options: &SubtitleOptions) -> Result<(), String> {
    read_resources(xml, options).map(|_| ())
}

pub(crate) fn stage_resources(
    xml: &Path,
    options: &SubtitleOptions,
    directory: &Path,
) -> Result<Vec<(PathBuf, [u8; 16])>, String> {
    read_resources(xml, options)?
        .into_iter()
        .map(|resource| {
            let staged = directory.join(format!(
                "resource_{}.{}",
                Uuid::new_v4(),
                resource.extension
            ));
            std::fs::write(&staged, &resource.bytes)
                .map_err(|error| format!("cannot write {}: {error}", staged.display()))?;
            Ok((staged, resource.id.into_bytes()))
        })
        .collect()
}

pub(crate) fn wrap_supplied_xml(
    xml: &Path,
    options: &SubtitleOptions,
    output_mxf: &Path,
    frame_rate: u32,
    asset_uuid: Option<[u8; 16]>,
    reel_frames: u64,
    encryption: Option<postkit::mxf_wrap::MxfEncryption>,
) -> Result<postkit::mxf_wrap::MxfTrackFile, String> {
    let staging = tempfile::tempdir()
        .map_err(|error| format!("cannot make a folder for the timed-text resources: {error}"))?;
    let resources = stage_resources(xml, options, staging.path())?;
    crate::mxf_wrap::wrap_timed_text_resources(
        xml,
        &resources,
        output_mxf,
        frame_rate,
        asset_uuid,
        reel_frames,
        encryption,
    )
    .ok_or_else(|| format!("Failed to wrap {} into an MXF", xml.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT_ID: &str = "11111111-2222-4333-8444-555555555555";
    const IMAGE_ID: &str = "66666666-7777-4888-9999-aaaaaaaaaaaa";

    fn write_document(directory: &Path, content: &str) -> PathBuf {
        let xml = directory.join("captions.xml");
        std::fs::write(
            &xml,
            format!(
                "<dcst:SubtitleReel xmlns:dcst=\"http://www.smpte-ra.org/schemas/428-7/2010/DCST\">\
                 <dcst:LoadFont ID=\"font1\">urn:uuid:{FONT_ID}</dcst:LoadFont><dcst:SubtitleList>\
                 <dcst:Font ID=\"font1\"><dcst:Subtitle TimeIn=\"00:00:00:00\" \
                 TimeOut=\"00:00:01:00\">{content}</dcst:Subtitle></dcst:Font>\
                 </dcst:SubtitleList></dcst:SubtitleReel>"
            ),
        )
        .unwrap();
        xml
    }

    #[test]
    fn a_font_named_by_its_uuid_beside_the_xml_is_embedded_unchanged() {
        const FONT_DATA: &[u8] = b"OTTO supplied font";
        for name in [
            FONT_ID.to_string(),
            format!("{}.OTF", FONT_ID.to_uppercase()),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let xml = write_document(dir.path(), "<dcst:Text>hi</dcst:Text>");
            std::fs::write(dir.path().join(&name), FONT_DATA).unwrap();
            let resources = read_resources(&xml, &SubtitleOptions::default()).unwrap();
            assert_eq!(resources.len(), 1, "{name}");
            assert_eq!(resources[0].id.to_string(), FONT_ID);
            assert_eq!(resources[0].extension, "otf");
            assert_eq!(resources[0].bytes, FONT_DATA);
        }
    }

    #[test]
    fn the_subtitle_font_stands_in_for_a_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        let xml = write_document(dir.path(), "<dcst:Text>hi</dcst:Text>");
        let font = crate::subtitle::tests::fixture_font();
        let options = SubtitleOptions {
            font_path: Some(font.clone()),
            no_subset: true,
            ..Default::default()
        };
        let resources = read_resources(&xml, &options).unwrap();
        assert_eq!(resources[0].id.to_string(), FONT_ID);
        assert_eq!(resources[0].bytes, std::fs::read(font).unwrap());
    }

    #[test]
    fn an_image_comes_from_beside_the_xml_or_the_xml_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let xml = write_document(
            dir.path(),
            &format!("<dcst:Image>urn:uuid:{IMAGE_ID}</dcst:Image>"),
        );
        let options = SubtitleOptions {
            font_path: Some(crate::subtitle::tests::fixture_font()),
            ..Default::default()
        };
        let error = check_resources(&xml, &options).unwrap_err();
        assert!(error.contains(&format!("{IMAGE_ID}.png")), "{error}");

        std::fs::write(dir.path().join(format!("{IMAGE_ID}.png")), b"image").unwrap();
        let resources = read_resources(&xml, &options).unwrap();
        assert_eq!(resources[1].id.to_string(), IMAGE_ID);
        assert_eq!(resources[1].bytes, b"image");
    }
}
