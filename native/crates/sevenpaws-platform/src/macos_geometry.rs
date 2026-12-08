//! AppKit bottom-left points and persisted top-left pixels.

#[derive(Clone, Copy, Debug)]
pub(crate) struct DesktopCoordinates {
    pub scale: f64,
    pub top: f64,
}

impl DesktopCoordinates {
    pub fn origin(self, x: f64, y: f64, height: f64) -> (i32, i32) {
        (
            (x * self.scale).round() as i32,
            ((self.top - y - height) * self.scale).round() as i32,
        )
    }

    pub fn point(self, x: f64, y: f64) -> (f64, f64) {
        (x * self.scale, (self.top - y) * self.scale)
    }

    pub fn cocoa_origin(self, x: i32, y: i32, height: u32) -> (f64, f64) {
        (
            f64::from(x) / self.scale,
            self.top - (f64::from(y) + f64::from(height)) / self.scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retina_and_signed_monitor_positions_round_trip() {
        for scale in [1.0, 2.0] {
            let desktop = DesktopCoordinates { scale, top: 1080. };
            for (x, y) in [(25, 30), (-1500, -90), (2400, 1300)] {
                let (cx, cy) = desktop.cocoa_origin(x, y, 480);
                assert_eq!(desktop.origin(cx, cy, 480. / scale), (x, y));
                assert_eq!(desktop.point(cx, cy + 480. / scale), (x as f64, y as f64));
            }
        }
    }
}
