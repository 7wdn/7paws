//! Cached Core Text masks for keyboard labels and the sleep glyph.

use crate::{layout::LayoutId, sleep_z::FontMetrics};
use core_graphics::{
    color_space::CGColorSpace,
    context::CGContext,
    geometry::{CGPoint, CGSize},
};
use core_text::{
    font::{self, CTFont},
    font_descriptor::kCTFontOrientationHorizontal,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const CHIP_HEIGHT: f32 = 22.0;
pub(super) const INSET: f32 = 7.0;
const SCALE: f32 = 2.0;
const KEY_HEIGHT: u32 = 40;
const ATLAS_WIDTH: u32 = 512;

#[derive(Clone, Copy)]
pub(super) struct Glyph {
    pub uv: [f32; 4],
    pub half_width: f32,
}
#[derive(Clone, Copy)]
pub(super) struct SleepGlyph {
    pub uv: [f32; 4],
    pub metrics: FontMetrics,
}
pub(super) struct Atlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub glyphs: BTreeMap<&'static str, Glyph>,
    pub sleep_z: SleepGlyph,
}

impl Atlas {
    pub fn build() -> Result<Self, String> {
        let regular = font::new_from_name("Helvetica-Bold", 24.0)
            .map_err(|_| "could not load keyboard label font")?;
        let symbols = font::new_from_name("AppleSymbols", 24.0)
            .map_err(|_| "could not load keyboard symbol font")?;
        let sleep_font = font::new_from_name("HelveticaNeue-CondensedBlack", 128.0)
            .or_else(|_| font::new_from_name("Helvetica-Bold", 128.0))
            .map_err(|_| "could not load sleep font")?;
        let labels: BTreeSet<_> = [LayoutId::K65, LayoutId::K98, LayoutId::K104]
            .into_iter()
            .flat_map(LayoutId::keys)
            .map(|key| key.label)
            .collect();
        let (mut x, mut y) = (1, 1);
        let mut pixels = vec![0; (ATLAS_WIDTH * (KEY_HEIGHT + 2)) as usize];
        let mut placements = Vec::new();
        for label in labels {
            let chosen = if glyphs(&regular, label).is_some() {
                &regular
            } else {
                &symbols
            };
            let (width, mask) = raster(chosen, label, KEY_HEIGHT)?;
            if width + 2 > ATLAS_WIDTH {
                return Err("keyboard label exceeds atlas width".into());
            }
            if x + width >= ATLAS_WIDTH {
                x = 1;
                y += KEY_HEIGHT + 2;
                pixels.resize((ATLAS_WIDTH * (y + KEY_HEIGHT + 1)) as usize, 0);
            }
            for (row, source) in mask.chunks(width as usize).enumerate() {
                let i = (y as usize + row) * ATLAS_WIDTH as usize + x as usize;
                pixels[i..i + width as usize].copy_from_slice(source);
            }
            placements.push((label, x, y, width));
            x += width + 2;
        }
        let (width, mask) = raster(&sleep_font, "Z", 192)?;
        let mut ink = [width, 192, 0, 0];
        for (row, values) in mask.chunks(width as usize).enumerate() {
            for (column, &value) in values.iter().enumerate() {
                if value > 0 {
                    ink[0] = ink[0].min(column as u32);
                    ink[1] = ink[1].min(row as u32);
                    ink[2] = ink[2].max(column as u32 + 1);
                    ink[3] = ink[3].max(row as u32 + 1);
                }
            }
        }
        if ink[2] == 0 {
            return Err("sleep glyph is empty".into());
        }
        ink[0] = ink[0].saturating_sub(2);
        ink[1] = ink[1].saturating_sub(2);
        ink[2] = (ink[2] + 2).min(width);
        ink[3] = (ink[3] + 2).min(192);
        let sleep_y = y + KEY_HEIGHT + 2;
        let height = sleep_y + ink[3] - ink[1] + 1;
        pixels.resize((ATLAS_WIDTH * height) as usize, 0);
        for (row, source) in mask
            .chunks(width as usize)
            .skip(ink[1] as usize)
            .take((ink[3] - ink[1]) as usize)
            .enumerate()
        {
            let i = (sleep_y as usize + row) * ATLAS_WIDTH as usize + 1;
            pixels[i..i + (ink[2] - ink[0]) as usize]
                .copy_from_slice(&source[ink[0] as usize..ink[2] as usize]);
        }
        let ascent = sleep_font.ascent() as f32;
        let descent = sleep_font.descent() as f32;
        let baseline = (192.0 - ascent - descent) * 0.5 + ascent;
        let sleep_z = SleepGlyph {
            uv: [
                1.0 / ATLAS_WIDTH as f32,
                sleep_y as f32 / height as f32,
                (ink[2] - ink[0]) as f32 / ATLAS_WIDTH as f32,
                (ink[3] - ink[1]) as f32 / height as f32,
            ],
            metrics: FontMetrics {
                advance: (width as f32 - 4.0) / 128.0,
                ascent: ascent / 128.0,
                descent: descent / 128.0,
                ink: [
                    (ink[0] as f32 - 2.0) / 128.0,
                    (ink[1] as f32 - baseline) / 128.0,
                    (ink[2] - ink[0]) as f32 / 128.0,
                    (ink[3] - ink[1]) as f32 / 128.0,
                ],
            },
        };
        let glyphs = placements
            .into_iter()
            .map(|(label, x, y, width)| {
                (
                    label,
                    Glyph {
                        uv: [
                            x as f32 / ATLAS_WIDTH as f32,
                            y as f32 / height as f32,
                            width as f32 / ATLAS_WIDTH as f32,
                            KEY_HEIGHT as f32 / height as f32,
                        ],
                        half_width: width as f32 / (2.0 * SCALE) + INSET,
                    },
                )
            })
            .collect();
        Ok(Self {
            width: ATLAS_WIDTH,
            height,
            pixels,
            glyphs,
            sleep_z,
        })
    }
}

fn glyphs(font: &CTFont, label: &str) -> Option<Vec<u16>> {
    let characters: Vec<_> = label.encode_utf16().collect();
    let mut glyphs = vec![0; characters.len()];
    // SAFETY: both buffers contain the requested number of UTF-16 code units.
    unsafe {
        font.get_glyphs_for_characters(
            characters.as_ptr(),
            glyphs.as_mut_ptr(),
            characters.len() as _,
        )
    }
    .then_some(glyphs)
}

fn raster(font: &CTFont, label: &str, height: u32) -> Result<(u32, Vec<u8>), String> {
    let glyphs = glyphs(font, label)
        .ok_or_else(|| format!("system fonts cannot render keyboard label {label}"))?;
    let mut advances = vec![CGSize::new(0.0, 0.0); glyphs.len()];
    // SAFETY: glyph and advance buffers each have glyphs.len() entries.
    let advance = unsafe {
        font.get_advances_for_glyphs(
            kCTFontOrientationHorizontal,
            glyphs.as_ptr(),
            advances.as_mut_ptr(),
            glyphs.len() as _,
        )
    };
    let width = advance.ceil() as u32 + 4;
    let mut pixels = vec![0; (width * height) as usize];
    // The backing storage remains live until the bitmap context has been dropped.
    let context = CGContext::create_bitmap_context(
        Some(pixels.as_mut_ptr().cast()),
        width as usize,
        height as usize,
        8,
        width as usize,
        &CGColorSpace::create_device_gray(),
        0,
    );
    context.set_gray_fill_color(1.0, 1.0);
    let baseline = (height as f64 - font.ascent() - font.descent()) * 0.5 + font.descent();
    let mut x = 2.0;
    let positions = advances
        .iter()
        .map(|advance| {
            let point = CGPoint::new(x, baseline);
            x += advance.width;
            point
        })
        .collect::<Vec<_>>();
    font.draw_glyphs(&glyphs, &positions, context);
    // Quartz glyph coordinates are bottom-up; the texture atlas is top-down.
    for row in 0..height as usize / 2 {
        let opposite = height as usize - 1 - row;
        for column in 0..width as usize {
            pixels.swap(
                row * width as usize + column,
                opposite * width as usize + column,
            );
        }
    }
    Ok((width, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn core_text_atlas_has_all_layout_labels_and_an_antialiased_sleep_mask() {
        let atlas = Atlas::build().unwrap();
        for layout in [LayoutId::K65, LayoutId::K98, LayoutId::K104] {
            for key in layout.keys() {
                assert!(atlas.glyphs.contains_key(key.label));
            }
        }
        assert!(atlas.pixels.iter().any(|&v| v > 0 && v < 255));
        assert!(atlas.sleep_z.metrics.ink[3] > 0.4);
        assert_ne!(atlas.sleep_z.uv, atlas.glyphs["Z"].uv);
    }
}
