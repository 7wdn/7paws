//! Optional render-resolution probes, independent of the overlay's screen size.

#[derive(Clone, Copy, Debug)]
pub(super) struct RenderScale(f32);

impl RenderScale {
    pub(super) fn from_environment() -> Self {
        #[cfg(target_os = "macos")]
        {
            let value = std::env::var("SEVENPAWS_RENDER_SCALE").ok();
            let scale = value.as_deref().and_then(Self::parse);
            if value.is_some() && scale.is_none() {
                eprintln!("[7paws] SEVENPAWS_RENDER_SCALE must be between 0.5 and 1.0; using 1.0");
            }
            scale.unwrap_or(Self(1.0))
        }
        #[cfg(not(target_os = "macos"))]
        Self(1.0)
    }

    #[cfg(any(target_os = "macos", test))]
    fn parse(value: &str) -> Option<Self> {
        let scale: f32 = value.parse().ok()?;
        (scale.is_finite() && (0.5..=1.0).contains(&scale)).then_some(Self(scale))
    }

    pub(super) fn dimensions(self, width: u32, height: u32) -> (u32, u32) {
        let scale = |size: u32| ((size as f32 * self.0).round() as u32).max(1);
        (scale(width), scale(height))
    }

    pub(super) fn factor(self) -> f32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::RenderScale;

    #[test]
    fn lower_resolution_keeps_the_overlay_geometry_independent() {
        let scale = RenderScale::parse("0.75").unwrap();
        let overlay = (792, 576);
        assert_eq!(scale.dimensions(overlay.0, overlay.1), (594, 432));
        assert_eq!(scale.dimensions(1, 1), (1, 1));
    }

    #[test]
    fn rejects_nonfinite_and_out_of_range_render_scales() {
        for invalid in ["NaN", "inf", "-inf", "0", "0.49", "1.01", "", "text"] {
            assert!(RenderScale::parse(invalid).is_none(), "{invalid}");
        }
        assert_eq!(
            RenderScale::parse("1").unwrap().dimensions(792, 576),
            (792, 576)
        );
        assert_eq!(
            RenderScale::parse("0.5").unwrap().dimensions(792, 576),
            (396, 288)
        );
    }
}
