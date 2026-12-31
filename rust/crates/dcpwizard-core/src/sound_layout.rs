use crate::isdcf_name::SoundtrackChannel;
use crate::mxf_wrap::{
    AudioInputOrder, CANONICAL_51_CHANNELS, DEFAULT_PACKAGED_51_CHANNELS, PACKAGED_CHANNEL_COUNTS,
};
use crate::sign_language::{DCP_SOUND_CHANNELS, SLVS_CHANNEL_INDEX};
use serde::{Deserialize, Serialize};

pub const HEARING_IMPAIRED_LANE: usize = 6;
pub const VISUALLY_IMPAIRED_LANE: usize = 7;
pub const LEFT_CENTRE_LANE: usize = 8;
pub const RIGHT_CENTRE_LANE: usize = 9;
pub const LEFT_REAR_SURROUND_LANE: usize = 10;
pub const RIGHT_REAR_SURROUND_LANE: usize = 11;

const SURROUND_BED_LANES: usize = CANONICAL_51_CHANNELS as usize;
const STEREO_LANES: usize = 2;
const SEVEN_POINT_ONE_CHANNELS: usize = 8;

const NO_LABEL: &str = "-";
const SIGN_LANGUAGE_TAG: &str = "SLVS";

fn mca_label_string(
    slots: &[String],
    group: Option<&str>,
    in_group: impl Fn(usize) -> bool,
) -> String {
    let Some(group) = group else {
        return slots.join(",");
    };
    let mut group_opened = false;
    let mut labels = Vec::with_capacity(slots.len());
    for (lane, slot) in slots.iter().enumerate() {
        let mut label = slot.clone();
        if in_group(lane) {
            if lane == 0 || !in_group(lane - 1) {
                // asdcplib adds to the open group on a bare bracket, a repeated name starts a second group
                let name = if group_opened { "" } else { group };
                group_opened = true;
                label = format!("{name}({label}");
            }
            if lane + 1 == slots.len() || !in_group(lane + 1) {
                label.push(')');
            }
        }
        labels.push(label);
    }
    labels.join(",")
}

pub(crate) fn mca_config_of_track(
    labels: &[asdcplib::pcm::McaLabelSubDescriptor],
    packaged_channels: usize,
) -> Option<postkit::mxf_wrap::McaConfig> {
    use crate::cpl::{MCA_CHANNEL_TAG_PREFIX, MCA_SOUNDFIELD_TAG_PREFIX, strip_mca_prefix};
    use asdcplib::pcm::McaLabelKind;

    let mut slots = vec![NO_LABEL.to_string(); packaged_channels];
    let mut grouped = vec![false; packaged_channels];
    let mut spoken_language = None;
    for label in labels {
        // MCAChannelID is one based
        let Some(lane) = label
            .channel_id
            .and_then(|id| (id as usize).checked_sub(1))
            .filter(|lane| *lane < packaged_channels)
        else {
            continue;
        };
        if label.tag_symbol == SIGN_LANGUAGE_TAG {
            slots[lane] = match &label.spoken_language {
                Some(language) => format!("{SIGN_LANGUAGE_TAG}:{language}"),
                None => SIGN_LANGUAGE_TAG.to_string(),
            };
            continue;
        }
        slots[lane] = strip_mca_prefix(&label.tag_symbol, MCA_CHANNEL_TAG_PREFIX).to_string();
        grouped[lane] = label.soundfield_group_link_id.is_some();
        spoken_language = spoken_language.or_else(|| label.spoken_language.clone());
    }
    if slots.iter().all(|slot| slot == NO_LABEL) {
        return None;
    }
    let group = labels
        .iter()
        .find(|label| label.kind == McaLabelKind::SoundfieldGroup)
        .map(|label| strip_mca_prefix(&label.tag_symbol, MCA_SOUNDFIELD_TAG_PREFIX));
    Some(postkit::mxf_wrap::McaConfig {
        labels: mca_label_string(&slots, group, |lane| grouped[lane]),
        spoken_language,
        soundfield_group: None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Soundfield {
    Unlabelled,
    Mono,
    Stereo,
    FivePointOne,
    SevenPointOneDs,
    SevenPointOneSdds,
}

struct SoundfieldChannel {
    lane: usize,
    label: &'static str,
    soundtrack: SoundtrackChannel,
}

const fn channel(
    lane: usize,
    label: &'static str,
    soundtrack: SoundtrackChannel,
) -> SoundfieldChannel {
    SoundfieldChannel {
        lane,
        label,
        soundtrack,
    }
}

const STEREO: [SoundfieldChannel; 2] = [
    channel(0, "L", SoundtrackChannel::Left),
    channel(1, "R", SoundtrackChannel::Right),
];
const FIVE_POINT_ONE: [SoundfieldChannel; 6] = [
    channel(0, "L", SoundtrackChannel::Left),
    channel(1, "R", SoundtrackChannel::Right),
    channel(2, "C", SoundtrackChannel::Centre),
    channel(3, "LFE", SoundtrackChannel::Lfe),
    channel(4, "Ls", SoundtrackChannel::LeftSurround),
    channel(5, "Rs", SoundtrackChannel::RightSurround),
];
const SEVEN_POINT_ONE_DS: [SoundfieldChannel; 8] = [
    channel(0, "L", SoundtrackChannel::Left),
    channel(1, "R", SoundtrackChannel::Right),
    channel(2, "C", SoundtrackChannel::Centre),
    channel(3, "LFE", SoundtrackChannel::Lfe),
    channel(4, "Lss", SoundtrackChannel::LeftSurround),
    channel(5, "Rss", SoundtrackChannel::RightSurround),
    channel(
        LEFT_REAR_SURROUND_LANE,
        "Lrs",
        SoundtrackChannel::BackSurroundLeft,
    ),
    channel(
        RIGHT_REAR_SURROUND_LANE,
        "Rrs",
        SoundtrackChannel::BackSurroundRight,
    ),
];
const SEVEN_POINT_ONE_SDDS: [SoundfieldChannel; 8] = [
    channel(0, "L", SoundtrackChannel::Left),
    channel(1, "R", SoundtrackChannel::Right),
    channel(2, "C", SoundtrackChannel::Centre),
    channel(3, "LFE", SoundtrackChannel::Lfe),
    channel(4, "Ls", SoundtrackChannel::LeftSurround),
    channel(5, "Rs", SoundtrackChannel::RightSurround),
    channel(LEFT_CENTRE_LANE, "Lc", SoundtrackChannel::LeftCentre),
    channel(RIGHT_CENTRE_LANE, "Rc", SoundtrackChannel::RightCentre),
];

impl Soundfield {
    fn channels(self) -> &'static [SoundfieldChannel] {
        match self {
            Soundfield::Unlabelled | Soundfield::Mono => &[],
            Soundfield::Stereo => &STEREO,
            Soundfield::FivePointOne => &FIVE_POINT_ONE,
            Soundfield::SevenPointOneDs => &SEVEN_POINT_ONE_DS,
            Soundfield::SevenPointOneSdds => &SEVEN_POINT_ONE_SDDS,
        }
    }

    fn composition_tag(self) -> &'static str {
        match self {
            Soundfield::Unlabelled => NO_LABEL,
            Soundfield::Mono => "M",
            Soundfield::Stereo => "20",
            Soundfield::FivePointOne => "51",
            Soundfield::SevenPointOneDs => "71",
            Soundfield::SevenPointOneSdds => "SDS",
        }
    }

    fn mca_group(self) -> Option<&'static str> {
        match self {
            // ST 428-12 has no stereo soundfield group
            Soundfield::Unlabelled | Soundfield::Mono | Soundfield::Stereo => None,
            Soundfield::FivePointOne
            | Soundfield::SevenPointOneDs
            | Soundfield::SevenPointOneSdds => Some(self.composition_tag()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundLayout {
    lane_of_source_channel: Vec<usize>,
    soundfield: Soundfield,
    hearing_impaired_lane: Option<usize>,
    visually_impaired_lane: Option<usize>,
}

impl SoundLayout {
    pub fn of_source(
        channels: usize,
        input_order: AudioInputOrder,
        hi_channel: Option<u32>,
        vi_channel: Option<u32>,
    ) -> Result<Self, String> {
        let hi_channel = hi_channel.map(|channel| channel as usize);
        let vi_channel = vi_channel.map(|channel| channel as usize);
        for (flag, channel) in [("--hi-channel", hi_channel), ("--vi-channel", vi_channel)] {
            if let Some(channel) = channel.filter(|channel| *channel >= channels) {
                return Err(format!(
                    "{flag} {channel} is past the sound's {channels} channels: the first channel \
                     is 0"
                ));
            }
        }
        if hi_channel.is_some() && hi_channel == vi_channel {
            return Err("--hi-channel and --vi-channel name the same channel".to_string());
        }

        let main_channels: Vec<usize> = (0..channels)
            .filter(|channel| Some(*channel) != hi_channel && Some(*channel) != vi_channel)
            .collect();
        let placed = match main_channels.len() {
            1 => Some((Soundfield::Mono, vec![0])),
            STEREO_LANES => Some((Soundfield::Stereo, vec![0, 1])),
            SURROUND_BED_LANES => Some((
                Soundfield::FivePointOne,
                input_order.lane_of_source_channel().to_vec(),
            )),
            SEVEN_POINT_ONE_CHANNELS => Some((
                Soundfield::SevenPointOneDs,
                SEVEN_POINT_ONE_DS
                    .iter()
                    .map(|channel| channel.lane)
                    .collect(),
            )),
            _ => None,
        };
        let Some((soundfield, main_lanes)) = placed else {
            return Ok(Self {
                lane_of_source_channel: (0..channels).collect(),
                soundfield: if channels == DCP_SOUND_CHANNELS {
                    Soundfield::FivePointOne
                } else {
                    Soundfield::Unlabelled
                },
                hearing_impaired_lane: hi_channel,
                visually_impaired_lane: vi_channel,
            });
        };
        let mut lane_of_source_channel = vec![0; channels];
        for (channel, lane) in main_channels.into_iter().zip(main_lanes) {
            lane_of_source_channel[channel] = lane;
        }
        if let Some(channel) = hi_channel {
            lane_of_source_channel[channel] = HEARING_IMPAIRED_LANE;
        }
        if let Some(channel) = vi_channel {
            lane_of_source_channel[channel] = VISUALLY_IMPAIRED_LANE;
        }
        Ok(Self {
            lane_of_source_channel,
            soundfield,
            hearing_impaired_lane: hi_channel.map(|_| HEARING_IMPAIRED_LANE),
            visually_impaired_lane: vi_channel.map(|_| VISUALLY_IMPAIRED_LANE),
        })
    }

    pub fn of_filled_lanes(channels: usize, filled_lanes: &[usize]) -> Result<Self, String> {
        let fills = |lanes: std::ops::RangeInclusive<usize>| {
            filled_lanes.iter().any(|lane| lanes.contains(lane))
        };
        let rear_surrounds = fills(LEFT_REAR_SURROUND_LANE..=RIGHT_REAR_SURROUND_LANE);
        let screen_centres = fills(LEFT_CENTRE_LANE..=RIGHT_CENTRE_LANE);
        let soundfield = match (rear_surrounds, screen_centres) {
            (true, true) => {
                return Err(
                    "the sound fills both the rear surrounds (BsL, BsR) and Lc or Rc, and no DCP \
                     soundfield has both: route one pair somewhere else"
                        .to_string(),
                );
            }
            (true, false) => Soundfield::SevenPointOneDs,
            (false, true) => Soundfield::SevenPointOneSdds,
            (false, false) if fills(STEREO_LANES..=SURROUND_BED_LANES - 1) => {
                Soundfield::FivePointOne
            }
            (false, false) if fills(0..=STEREO_LANES - 1) => Soundfield::Stereo,
            (false, false) => Soundfield::Unlabelled,
        };
        let filled = |lane: usize| filled_lanes.contains(&lane).then_some(lane);
        Ok(Self {
            lane_of_source_channel: (0..channels).collect(),
            soundfield,
            hearing_impaired_lane: filled(HEARING_IMPAIRED_LANE),
            visually_impaired_lane: filled(VISUALLY_IMPAIRED_LANE),
        })
    }

    pub fn of_packaged_count(channels: usize) -> Self {
        Self {
            lane_of_source_channel: (0..channels).collect(),
            soundfield: match channels {
                1 => Soundfield::Mono,
                STEREO_LANES => Soundfield::Stereo,
                SURROUND_BED_LANES | SEVEN_POINT_ONE_CHANNELS | DCP_SOUND_CHANNELS => {
                    Soundfield::FivePointOne
                }
                _ => Soundfield::Unlabelled,
            },
            hearing_impaired_lane: None,
            visually_impaired_lane: None,
        }
    }

    pub fn silent(channels: usize) -> Self {
        Self {
            lane_of_source_channel: (0..channels).collect(),
            soundfield: Soundfield::Unlabelled,
            hearing_impaired_lane: None,
            visually_impaired_lane: None,
        }
    }

    pub fn once_packaged(&self, packaged_channels: usize) -> Self {
        Self {
            lane_of_source_channel: (0..packaged_channels).collect(),
            ..self.clone()
        }
    }

    pub fn lane_of_source_channel(&self) -> &[usize] {
        &self.lane_of_source_channel
    }

    pub fn moves_channels(&self) -> bool {
        self.lane_of_source_channel
            .iter()
            .enumerate()
            .any(|(channel, lane)| channel != *lane)
    }

    fn lanes_needed(&self) -> usize {
        self.lane_of_source_channel
            .iter()
            .max()
            .map_or(0, |lane| lane + 1)
    }

    pub fn packaged_channels(&self, requested: Option<u32>) -> Result<u32, String> {
        let source_channels = self.lane_of_source_channel.len() as u32;
        let lanes_needed = self.lanes_needed() as u32;
        if let Some(requested) = requested {
            crate::mxf_wrap::check_packaged_channel_count(requested)?;
            crate::mxf_wrap::check_source_fits_packaged_channels(source_channels, requested)?;
            if lanes_needed > requested {
                return Err(format!(
                    "the sound reaches DCP channel {lanes_needed}, past the {requested} channels \
                     asked for: package {DCP_SOUND_CHANNELS} channels"
                ));
            }
            return Ok(requested);
        }
        if source_channels == CANONICAL_51_CHANNELS {
            return Ok(DEFAULT_PACKAGED_51_CHANNELS);
        }
        if !self.moves_channels() {
            return Ok(source_channels);
        }
        Ok(PACKAGED_CHANNEL_COUNTS
            .into_iter()
            .find(|count| *count >= lanes_needed)
            .expect("every lane a source is placed on fits the widest track"))
    }

    fn labels(&self, packaged_channels: usize) -> Vec<&'static str> {
        let mut labels = vec![NO_LABEL; packaged_channels];
        let accessibility = [
            (self.hearing_impaired_lane, "HI"),
            (self.visually_impaired_lane, "VIN"),
        ];
        for (lane, label) in self
            .soundfield
            .channels()
            .iter()
            .map(|channel| (channel.lane, channel.label))
            .chain(
                accessibility
                    .into_iter()
                    .filter_map(|(lane, label)| Some((lane?, label))),
            )
        {
            if let Some(slot) = labels.get_mut(lane) {
                *slot = label;
            }
        }
        labels
    }

    pub fn mca_config(
        &self,
        packaged_channels: usize,
        spoken_language: Option<String>,
        sign_language: Option<&str>,
    ) -> Option<postkit::mxf_wrap::McaConfig> {
        self.mca_labels(packaged_channels, sign_language)
            .map(|labels| postkit::mxf_wrap::McaConfig {
                labels,
                spoken_language,
                soundfield_group: None,
            })
    }

    fn mca_labels(&self, packaged_channels: usize, sign_language: Option<&str>) -> Option<String> {
        let labels = self.labels(packaged_channels);
        let in_group = |lane: usize| {
            self.soundfield
                .channels()
                .iter()
                .any(|channel| channel.lane == lane && channel.label == labels[lane])
        };
        if sign_language.is_none() && labels.iter().all(|label| *label == NO_LABEL) {
            return None;
        }
        let slots: Vec<String> = labels
            .iter()
            .enumerate()
            .map(
                |(lane, label)| match sign_language.filter(|_| lane == SLVS_CHANNEL_INDEX) {
                    Some(language) => format!("{SIGN_LANGUAGE_TAG}:{language}"),
                    None => label.to_string(),
                },
            )
            .collect();
        Some(mca_label_string(
            &slots,
            self.soundfield.mca_group(),
            in_group,
        ))
    }

    pub fn main_sound_configuration(&self, packaged_channels: usize) -> String {
        format!(
            "{}/{}",
            self.soundfield.composition_tag(),
            self.labels(packaged_channels).join(",")
        )
    }

    pub fn soundtrack_channels(&self) -> Vec<SoundtrackChannel> {
        self.soundfield
            .channels()
            .iter()
            .map(|channel| channel.soundtrack)
            .collect()
    }

    pub fn has_hearing_impaired(&self) -> bool {
        self.hearing_impaired_lane.is_some()
    }

    pub fn has_visually_impaired(&self) -> bool {
        self.visually_impaired_lane.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(channels: usize, hi: Option<u32>, vi: Option<u32>) -> SoundLayout {
        SoundLayout::of_source(channels, AudioInputOrder::Canonical51, hi, vi).unwrap()
    }

    fn mca(layout: &SoundLayout, packaged: usize) -> Option<String> {
        layout.mca_labels(packaged, None)
    }

    #[test]
    fn a_source_is_labelled_by_its_channel_count() {
        for (channels, packaged, mca_labels, configuration) in [
            (2, 2, Some("L,R"), "20/L,R"),
            (2, 6, Some("L,R,-,-,-,-"), "20/L,R,-,-,-,-"),
            (6, 6, Some("51(L,R,C,LFE,Ls,Rs)"), "51/L,R,C,LFE,Ls,Rs"),
            (
                6,
                8,
                Some("51(L,R,C,LFE,Ls,Rs),-,-"),
                "51/L,R,C,LFE,Ls,Rs,-,-",
            ),
            (
                8,
                16,
                Some("71(L,R,C,LFE,Lss,Rss),-,-,-,-,(Lrs,Rrs),-,-,-,-"),
                "71/L,R,C,LFE,Lss,Rss,-,-,-,-,Lrs,Rrs,-,-,-,-",
            ),
            (
                16,
                16,
                Some("51(L,R,C,LFE,Ls,Rs),-,-,-,-,-,-,-,-,-,-"),
                "51/L,R,C,LFE,Ls,Rs,-,-,-,-,-,-,-,-,-,-",
            ),
            (1, 1, None, "M/-"),
            (3, 3, None, "-/-,-,-"),
            (5, 5, None, "-/-,-,-,-,-"),
        ] {
            let layout = source(channels, None, None);
            assert_eq!(
                mca(&layout, packaged).as_deref(),
                mca_labels,
                "{channels} channels"
            );
            assert_eq!(layout.main_sound_configuration(packaged), configuration);
        }
    }

    #[test]
    fn a_seven_one_source_puts_its_rear_surrounds_past_the_accessibility_lanes() {
        let layout = source(8, None, None);
        assert_eq!(layout.lane_of_source_channel(), [0, 1, 2, 3, 4, 5, 10, 11]);
        assert_eq!(layout.packaged_channels(None), Ok(16));
        let error = layout.packaged_channels(Some(8)).unwrap_err();
        assert!(error.contains("channel 12"), "{error}");
    }

    #[test]
    fn hi_and_vi_go_on_channels_seven_and_eight_wherever_the_source_has_them() {
        for (hi, vi, lanes) in [
            (6, 7, [0, 1, 2, 3, 4, 5, 6, 7]),
            (7, 6, [0, 1, 2, 3, 4, 5, 7, 6]),
            (0, 1, [6, 7, 0, 1, 2, 3, 4, 5]),
        ] {
            let layout = source(8, Some(hi), Some(vi));
            assert_eq!(layout.lane_of_source_channel(), lanes);
            assert_eq!(layout.packaged_channels(None), Ok(8));
            assert_eq!(
                mca(&layout, 8).as_deref(),
                Some("51(L,R,C,LFE,Ls,Rs),HI,VIN")
            );
            assert_eq!(
                layout.main_sound_configuration(8),
                "51/L,R,C,LFE,Ls,Rs,HI,VIN"
            );
        }
        let seven_one = source(10, Some(8), Some(9));
        assert_eq!(
            mca(&seven_one, 16).as_deref(),
            Some("71(L,R,C,LFE,Lss,Rss),HI,VIN,-,-,(Lrs,Rrs),-,-,-,-")
        );
    }

    #[test]
    fn an_accessibility_channel_the_source_does_not_have_is_refused() {
        let order = AudioInputOrder::Canonical51;
        let past_the_end = SoundLayout::of_source(6, order, Some(6), None).unwrap_err();
        assert!(past_the_end.contains("--hi-channel 6"), "{past_the_end}");
        assert!(SoundLayout::of_source(8, order, Some(6), Some(6)).is_err());
    }

    #[test]
    fn the_labels_read_from_a_track_are_the_labels_it_was_wrapped_with() {
        const CHANNELS: usize = 16;
        const FRAME_RATE: u32 = 24;
        let dir = tempfile::tempdir().unwrap();
        for (index, (layout, spoken_language, sign_language)) in [
            (source(2, None, None), None, None),
            (source(10, Some(8), Some(9)), Some("fr"), None),
            (source(6, None, None), Some("en"), Some("sgn-US")),
        ]
        .into_iter()
        .enumerate()
        {
            let wav = dir.path().join(format!("{index}.wav"));
            crate::audio_fallback::write_silent_wav(&wav, CHANNELS as u32, 2, FRAME_RATE).unwrap();
            let wrapped = layout
                .mca_config(CHANNELS, spoken_language.map(String::from), sign_language)
                .unwrap();
            let mxf = dir.path().join(format!("{index}.mxf"));
            crate::mxf_wrap::wrap_mxf_files(
                vec![wav],
                &mxf,
                crate::mxf_wrap::MxfType::PcmAudio,
                FRAME_RATE,
                None,
                Some(wrapped.clone()),
                None,
            )
            .expect("wrap the labelled track");

            let mut reader = asdcplib::pcm::MxfReader::new();
            reader.open_read(&mxf.to_string_lossy()).unwrap();
            let read = mca_config_of_track(&reader.mca_label_subdescriptors().unwrap(), CHANNELS)
                .expect("the track has labels");
            assert_eq!(read.labels, wrapped.labels);
            if let Some(language) = spoken_language {
                assert_eq!(read.spoken_language.as_deref(), Some(language));
            }
        }
    }

    #[test]
    fn the_alternate_order_moves_the_lfe() {
        let layout = SoundLayout::of_source(6, AudioInputOrder::LrcLsRsLfe, None, None).unwrap();
        assert_eq!(layout.lane_of_source_channel(), [0, 1, 2, 4, 5, 3]);
    }

    #[test]
    fn filled_lanes_name_the_soundfield() {
        for (channels, lanes, configuration) in [
            (2, vec![0, 1], "20/L,R"),
            (8, vec![0, 1, 6], "20/L,R,-,-,-,-,HI,-"),
            (6, vec![0, 1, 2], "51/L,R,C,LFE,Ls,Rs"),
            (
                16,
                vec![0, 1, 2, 3, 4, 5, 6, 7, 10, 11],
                "71/L,R,C,LFE,Lss,Rss,HI,VIN,-,-,Lrs,Rrs,-,-,-,-",
            ),
            (
                16,
                vec![0, 1, 2, 3, 4, 5, 8, 9],
                "SDS/L,R,C,LFE,Ls,Rs,-,-,Lc,Rc,-,-,-,-,-,-",
            ),
            (8, vec![6], "-/-,-,-,-,-,-,HI,-"),
        ] {
            let layout = SoundLayout::of_filled_lanes(channels, &lanes).unwrap();
            assert_eq!(layout.main_sound_configuration(channels), configuration);
        }
        assert!(SoundLayout::of_filled_lanes(16, &[0, 1, 8, 9, 10, 11]).is_err());
    }

    #[test]
    fn sign_language_is_labelled_beside_the_main_sound() {
        let layout = source(6, None, None);
        assert_eq!(
            layout.mca_labels(16, Some("sgn-ase")).as_deref(),
            Some("51(L,R,C,LFE,Ls,Rs),-,-,-,-,-,-,-,-,SLVS:sgn-ase,-")
        );
        assert_eq!(
            SoundLayout::silent(16)
                .mca_labels(16, Some("sgn-ase"))
                .as_deref(),
            Some("-,-,-,-,-,-,-,-,-,-,-,-,-,-,SLVS:sgn-ase,-")
        );
    }
}
