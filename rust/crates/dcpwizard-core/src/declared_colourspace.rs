use postkit::colour::ColourSpace;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredColourspace {
    // the --source-colourspace spelling, None when no tag names a space
    pub source_colourspace: Option<&'static str>,
    pub label: String,
}

pub const COLOUR_NOT_DECLARED: &str = "colour space not declared";

// ffprobe's spellings for a field the stream carries no value in
const UNDECLARED_COLOUR_TAGS: [&str; 3] = ["unknown", "unspecified", "reserved"];

// the p3 option is the DCI white point, not P3-D65
const SOURCE_COLOURSPACE_BY_PRIMARIES: [(&str, &str); 4] = [
    ("bt709", "rec709"),
    ("bt2020", "rec2020"),
    ("smpte431", "p3"),
    ("smpte428", "xyz"),
];
const SOURCE_COLOURSPACE_BY_MATRIX: [(&str, &str); 3] = [
    ("bt709", "rec709"),
    ("bt2020nc", "rec2020"),
    ("bt2020c", "rec2020"),
];
const SOURCE_COLOURSPACE_BY_TRANSFER: [(&str, &str); 4] = [
    ("bt709", "rec709"),
    ("bt2020-10", "rec2020"),
    ("bt2020-12", "rec2020"),
    ("smpte428", "xyz"),
];

pub fn declared_colourspace(primaries: &str, matrix: &str, transfer: &str) -> DeclaredColourspace {
    // prores clips can carry the matrix alone
    let deciding = [
        (primaries, &SOURCE_COLOURSPACE_BY_PRIMARIES[..]),
        (matrix, &SOURCE_COLOURSPACE_BY_MATRIX[..]),
        (transfer, &SOURCE_COLOURSPACE_BY_TRANSFER[..]),
    ]
    .into_iter()
    .find(|(tag, _)| !tag.is_empty() && !UNDECLARED_COLOUR_TAGS.contains(tag));
    let Some((tag, spellings)) = deciding else {
        return DeclaredColourspace {
            source_colourspace: None,
            label: COLOUR_NOT_DECLARED.to_string(),
        };
    };
    let source_colourspace = spellings
        .iter()
        .find(|(tagged, _)| *tagged == tag)
        .map(|(_, spelling)| *spelling);
    let label = match source_colourspace {
        Some(_) => tag.to_string(),
        None => format!("{tag}, no matching colour space"),
    };
    DeclaredColourspace {
        source_colourspace,
        label,
    }
}

// no tag tells a BT.1886 grade from a gamma 2.2 one, so a bt709 tag agrees with both
fn as_tags_name_it(space: ColourSpace) -> ColourSpace {
    match space {
        ColourSpace::Rec1886 => ColourSpace::Rec709,
        other => other,
    }
}

pub fn tagged_spelling_contradicting(
    declared: &DeclaredColourspace,
    converted_as: ColourSpace,
) -> Option<&'static str> {
    let spelling = declared.source_colourspace?;
    let tagged = crate::encode::parse_source_colourspace(spelling)
        .expect("every declared spelling parses as a source colour space");
    (as_tags_name_it(tagged) != as_tags_name_it(converted_as)).then_some(spelling)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_tagged_with_only_the_bt709_matrix_is_rec709() {
        let declared = declared_colourspace("unknown", "bt709", "unknown");
        assert_eq!(declared.source_colourspace, Some("rec709"));
        assert_eq!(declared.label, "bt709");
    }

    #[test]
    fn primaries_decide_before_the_matrix_and_the_transfer() {
        let declared = declared_colourspace("bt2020", "bt709", "smpte2084");
        assert_eq!(declared.source_colourspace, Some("rec2020"));
    }

    #[test]
    fn dci_p3_primaries_are_p3_and_p3_d65_primaries_match_none() {
        assert_eq!(
            declared_colourspace("smpte431", "unknown", "unknown").source_colourspace,
            Some("p3")
        );
        let d65 = declared_colourspace("smpte432", "bt709", "unknown");
        assert_eq!(d65.source_colourspace, None);
        assert_eq!(d65.label, "smpte432, no matching colour space");
    }

    #[test]
    fn smpte_428_primaries_or_transfer_are_xyz() {
        assert_eq!(
            declared_colourspace("smpte428", "unknown", "unknown").source_colourspace,
            Some("xyz")
        );
        assert_eq!(
            declared_colourspace("unknown", "unknown", "smpte428").source_colourspace,
            Some("xyz")
        );
    }

    #[test]
    fn an_untagged_clip_declares_nothing_and_says_so() {
        let declared = declared_colourspace("unknown", "unspecified", "");
        assert_eq!(declared.source_colourspace, None);
        assert_eq!(declared.label, COLOUR_NOT_DECLARED);
    }

    #[test]
    fn a_bt2020_clip_converted_as_rec709_contradicts_its_tags() {
        let declared = declared_colourspace("bt2020", "bt2020nc", "bt2020-10");
        assert_eq!(
            tagged_spelling_contradicting(&declared, ColourSpace::Rec709),
            Some("rec2020")
        );
        assert_eq!(
            tagged_spelling_contradicting(&declared, ColourSpace::Rec2020),
            None
        );
    }

    #[test]
    fn a_bt709_clip_agrees_with_either_gamma() {
        let declared = declared_colourspace("bt709", "bt709", "bt709");
        assert_eq!(
            tagged_spelling_contradicting(&declared, ColourSpace::Rec709),
            None
        );
        assert_eq!(
            tagged_spelling_contradicting(&declared, ColourSpace::Rec1886),
            None
        );
        assert_eq!(
            tagged_spelling_contradicting(&declared, ColourSpace::Xyz),
            Some("rec709")
        );
    }

    #[test]
    fn an_untagged_clip_contradicts_nothing() {
        let declared = declared_colourspace("unknown", "unknown", "unknown");
        assert_eq!(
            tagged_spelling_contradicting(&declared, ColourSpace::Rec2020),
            None
        );
    }

    #[test]
    fn every_declared_spelling_parses_as_a_source_colourspace() {
        for (_, spelling) in SOURCE_COLOURSPACE_BY_PRIMARIES
            .iter()
            .chain(&SOURCE_COLOURSPACE_BY_MATRIX)
            .chain(&SOURCE_COLOURSPACE_BY_TRANSFER)
        {
            crate::encode::parse_source_colourspace(spelling).unwrap();
        }
    }
}
