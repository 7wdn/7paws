//! Scene renderer: draws the static 65% keyboard + cat geometry offscreen and
//! returns premultiplied BGRA pixels for the layered presenter.
//!
//! Windows uses the D3D11 backend (its fixed device cost is ~30 MB against
//! D3D12's ~150 MB); other platforms use wgpu, which is where macOS will land.

#[cfg(windows)]
#[path = "d3d11.rs"]
mod d3d11;
#[cfg(windows)]
pub use d3d11::SceneRenderer;

#[cfg(not(windows))]
#[path = "wgpu_backend.rs"]
mod wgpu_backend;
#[cfg(not(windows))]
pub use wgpu_backend::SceneRenderer;

pub use crate::face::FacePose;
pub use crate::keys::KeyPose;

/// Per-frame pose extras the shader applies to the static mesh.
#[derive(Clone, Copy, Debug, Default)]
pub struct Anim {
    /// 0 = paw resting, 1 = fully lifted.
    pub paw_left: f32,
    pub paw_right: f32,
    /// Small body lean toward the cursor, in radians.
    pub lean: f32,
}
