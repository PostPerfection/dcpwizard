use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use dcpwizard_core::encode::XyzRoute;
use postkit::grok_encoder::{self, CompressParams, RawFrame};

pub const W: u32 = 48;
pub const H: u32 = 48;
pub const FPS: u32 = 24;

/// Encode one solid frame through `route`, exactly the two compressor fields the
/// create handler sets, and return the codestream directory.
pub fn encode_solid(rgb16: [u16; 3], route: XyzRoute, dir: &Path) -> std::path::PathBuf {
    let mut data = Vec::with_capacity((W * H) as usize * 6);
    for _ in 0..(W * H) {
        for c in rgb16 {
            data.extend_from_slice(&c.to_be_bytes());
        }
    }
    let params = CompressParams {
        edit_rate: postkit::encode::FrameRate::whole(FPS),
        xyz_source_gamma: route.compressor_xyz_source_gamma(),
        source_preparation: postkit::grok_encoder::SourcePreparation {
            colour_transform: route.frame_transform().unwrap(),
            ..Default::default()
        },
        ..CompressParams::default()
    };
    let cancel = Arc::new(AtomicBool::new(false));
    grok_encoder::initialize(0);
    let mut produced = false;
    let result = grok_encoder::encode_pipeline(
        dir,
        &params,
        1,
        &cancel,
        &Arc::new(grok_encoder::PhaseClocks::default()),
        |_| {
            if produced {
                return None;
            }
            produced = true;
            Some(RawFrame::Packed {
                data: std::mem::take(&mut data),
                width: W,
                height: H,
                precision: 16,
                index: 0,
                order: grok_encoder::SampleOrder::Big,
            })
        },
        |_p| {},
    );
    assert!(result.success, "encode failed: {}", result.error);
    dir.join("frame_00000000.j2c")
}
