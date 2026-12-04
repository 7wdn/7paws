use std::path::Path;

use image::{DynamicImage, ImageReader, RgbaImage};
use sevenpaws_config::cats::CustomCat;

pub struct Palette {
    pub fur: String,
    pub patch: String,
    pub accent: String,
    pub pattern: &'static str,
}

impl Palette {
    pub fn apply(self, cat: &mut CustomCat) {
        cat.fur = self.fur;
        cat.patch = self.patch;
        cat.accent = self.accent;
        cat.pattern = self.pattern.into();
    }
}

pub fn extract(path: &Path) -> Result<Palette, String> {
    let mut reader = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|e| e.to_string())?;
    palette(&image)
}

fn palette(image: &DynamicImage) -> Result<Palette, String> {
    let thumbnail = image
        .resize(96, 384, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let samples = samples(&thumbnail);
    if samples.len() < 32 {
        return Err("The image has too few opaque pixels.".into());
    }
    let mut centers =
        [0.12, 0.4, 0.68, 0.9].map(|f| samples[(f * (samples.len() - 1) as f64) as usize]);
    let mut counts = [0; 4];
    for _ in 0..12 {
        let mut sums = [[0.0; 3]; 4];
        counts.fill(0);
        for sample in &samples {
            let best = (0..4)
                .min_by(|&a, &b| {
                    distance(sample, &centers[a]).total_cmp(&distance(sample, &centers[b]))
                })
                .unwrap();
            counts[best] += 1;
            for (sum, value) in sums[best].iter_mut().zip(sample) {
                *sum += value;
            }
        }
        for index in 0..4 {
            if counts[index] > 0 {
                centers[index] = sums[index].map(|value| value / counts[index] as f64);
            }
        }
    }
    let mut ranked: Vec<_> = centers
        .into_iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .collect();
    ranked.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let fur = ranked[0].0;
    let patch = ranked
        .iter()
        .skip(1)
        .find(|(color, _)| distance(color, &fur) > 60.0)
        .map(|(color, _)| *color);
    let accent = ranked
        .iter()
        .skip(1)
        .find(|(color, _)| {
            distance(color, &fur) > 60.0 && patch.is_none_or(|patch| distance(color, &patch) > 60.0)
        })
        .map(|(color, _)| *color);
    Ok(Palette {
        fur: hex(fur),
        patch: hex(patch.unwrap_or(fur)),
        accent: hex(accent.or(patch).unwrap_or(fur)),
        pattern: if accent.is_some() {
            "calico"
        } else if patch.is_some() {
            "bicolor"
        } else {
            "solid"
        },
    })
}

fn samples(image: &RgbaImage) -> Vec<[f64; 3]> {
    let (width, height) = image.dimensions();
    let mut samples = Vec::new();
    for y in (height * 8 / 100)..(height * 92 / 100) {
        for x in (width * 8 / 100)..(width * 92 / 100) {
            let pixel = image.get_pixel(x, y).0;
            if pixel[3] >= 200 {
                samples.push([pixel[0] as f64, pixel[1] as f64, pixel[2] as f64]);
            }
        }
    }
    samples
}

fn distance(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn hex(color: [f64; 3]) -> String {
    let [r, g, b] = color.map(|value| value.round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_and_multicolour_photos_choose_real_colours() {
        let image = RgbaImage::from_pixel(96, 96, image::Rgba([200, 120, 40, 255]));
        let solid = palette(&DynamicImage::ImageRgba8(image)).unwrap();
        assert_eq!(solid.fur, "#c87828");
        assert_eq!(solid.pattern, "solid");
        let image = RgbaImage::from_fn(96, 96, |_, y| {
            image::Rgba(if y < 50 {
                [240, 240, 240, 255]
            } else if y < 70 {
                [20, 20, 20, 255]
            } else {
                [220, 110, 20, 255]
            })
        });
        let three = palette(&DynamicImage::ImageRgba8(image)).unwrap();
        assert_eq!(three.pattern, "calico");
        assert_eq!(three.fur, "#f0f0f0");
        assert_ne!(three.patch, three.accent);
    }

    #[test]
    fn transparent_photo_is_rejected_and_palette_preserves_eyes_and_marks() {
        let image = RgbaImage::from_pixel(96, 96, image::Rgba([0, 0, 0, 0]));
        assert!(palette(&DynamicImage::ImageRgba8(image)).is_err());
        let mut cat = CustomCat {
            eye: "#001122".into(),
            eye2: "#334455".into(),
            spots: vec![Default::default()],
            ..Default::default()
        };
        Palette {
            fur: "#ffffff".into(),
            patch: "#000000".into(),
            accent: "#aabbcc".into(),
            pattern: "bicolor",
        }
        .apply(&mut cat);
        assert_eq!(cat.eye2, "#334455");
        assert_eq!(cat.spots.len(), 1);
    }
}
