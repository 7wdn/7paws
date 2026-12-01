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

pub use crate::ears::EarPose;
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
    pub ears: EarPose,
    /// False while only the uniforms move: reuse the dynamic vertices.
    pub rebuild: bool,
}

/// Per-frame pose extras the shader applies to the static mesh.
#[derive(Clone, Copy, Debug, Default)]
pub struct Anim {
    /// Sideways body shear (the base stays planted), as in the reference.
    pub shear_x: f32,
    /// Forward body shear toward the keyboard.
    pub fwd: f32,
    /// Breathing phase in [-1, 1].
    pub breath: f32,
    /// Head yaw: negative looks toward the viewer's left.
    pub turn: f32,
    /// Head pitch: positive looks down at the keyboard.
    pub nod: f32,
    /// Head roll.
    pub tilt: f32,
    /// Vertical head offset: breath bob and the lowered dozing head.
    pub head_drop: f32,
}
