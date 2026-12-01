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
pub use crate::limbs::PawPose;
pub use crate::mouse::MousePose;
pub use crate::tail::TailPose;

/// Everything a frame needs, so the render call stays short.
pub struct Frame<'a> {
    pub anim: Anim,
    pub face: FacePose,
    pub keys: KeyPose<'a>,
    pub paws: PawPose,
    pub tail: TailPose,
    pub mouse: MousePose,
    /// False while only the uniforms move: reuse the dynamic vertices.
    pub rebuild: bool,
}

/// Per-frame pose extras the shader applies to the static mesh.
#[derive(Clone, Copy, Debug, Default)]
pub struct Anim {
    /// Small body lean toward the cursor, in radians.
    pub lean: f32,
    /// Head yaw toward the cursor or the key being pressed.
    pub turn: f32,
    /// Head pitch: positive looks down at the keyboard.
    pub nod: f32,
    /// Breathing phase in [-1, 1].
    pub breath: f32,
}
