//! wgpu rendering pipeline.
//!
//! Phase 0: static-scene probe (65% keyboard + cat geometry), presented by the
//! platform layer.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod face;
mod geometry;
pub mod keys;
mod math;
mod readback;
mod scene;
pub mod scene_render;

pub use scene::{key_count, key_index};

/// Prints process RSS during startup probing (Phase 0 metric attribution).
pub fn rss_probe(stage: &str) {
    if std::env::var_os("SEVENPAWS_RSS_PROBE").is_none() {
        return;
    }
    let metrics = sevenpaws_platform::ProcessMetrics::sample();
    println!(
        "[7paws] rss {stage}: {:.1} MB",
        metrics.working_set_bytes as f64 / (1024.0 * 1024.0)
    );
}
