//! wgpu rendering pipeline.
//!
//! Phase 0: static-scene probe (65% keyboard + cat geometry), presented by the
//! platform layer.

#![forbid(unsafe_code)]

mod geometry;
mod math;
mod readback;
mod scene;
pub mod scene_render;
pub mod spike;
