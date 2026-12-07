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

pub const MAX_KEY_CHIPS: usize = 128;

/// Phase time may pause at the standoff while real time keeps small movements alive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandoffPose {
    pub seconds: f32,
    pub elapsed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyChip {
    pub label: &'static str,
    pub anchor: [f32; 2],
    pub rise: f32,
    pub scale: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SleepZ {
    pub elapsed: f32,
}

/// Everything a frame needs, so the render call stays short.
pub struct Frame<'a> {
    pub anim: Anim,
    pub face: FacePose,
    pub keys: KeyPose<'a>,
    pub paws: PawPose,
    pub tail: TailPose,
    pub mouse: MousePose,
    pub ears: EarPose,
    pub chips: &'a [KeyChip],
    pub chip_dpi: f32,
    pub sleep_z: Option<SleepZ>,
    /// False while only the uniforms move: reuse the dynamic vertices.
    pub rebuild: bool,
}

/// Per-frame pose extras the shader applies to the static mesh.
#[derive(Clone, Copy, Debug)]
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
    /// Vertical body squat (loaf / curl / stretch): 1 = upright.
    pub squat: f32,
    /// Horizontally widened body while loafing or curling: 1 = normal.
    pub widen: f32,
    pub bounce: f32,
    pub depth: f32,
    pub loaf: f32,
}

impl Default for Anim {
    fn default() -> Self {
        Self {
            shear_x: 0.0,
            fwd: 0.0,
            breath: 0.0,
            turn: 0.0,
            nod: 0.0,
            tilt: 0.0,
            head_drop: 0.0,
            squat: 1.0,
            widen: 1.0,
            bounce: 0.0,
            depth: 1.0,
            loaf: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_defaults_leave_bounce_loaf_and_depth_neutral() {
        let anim = Anim::default();
        assert_eq!([anim.bounce, anim.depth, anim.loaf], [0.0, 1.0, 0.0]);
    }
}
