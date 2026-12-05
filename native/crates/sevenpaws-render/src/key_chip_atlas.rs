use std::collections::BTreeMap;
use std::ptr;

use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::core::{PCWSTR, w};

use crate::layout::LayoutId;
use crate::sleep_z::FontMetrics;

const GLYPH_SCALE: u32 = 2;
const SLEEP_FONT_SIZE: u32 = 128;
const SLEEP_SURFACE: u32 = 192;
const GLYPH_WIDTH: u32 = 144;
const GLYPH_HEIGHT: u32 = 20 * GLYPH_SCALE;
pub(super) const CHIP_HEIGHT: f32 = 22.0;
pub(super) const INSET: f32 = 7.0;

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

struct SleepMask {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    metrics: FontMetrics,
}

impl Atlas {
    pub fn build() -> Result<Self, String> {
        const WIDTH: u32 = 512;
        let glyphs: std::collections::BTreeSet<_> = [LayoutId::K65, LayoutId::K98, LayoutId::K104]
            .into_iter()
            .flat_map(LayoutId::keys)
            .map(|key| key.label)
            .collect();
        let raster = GlyphRaster::new()?;
        let (mut x, mut y) = (1, 1);
        let mut pixels = vec![0; (WIDTH * (GLYPH_HEIGHT + 2)) as usize];
        let mut placed = Vec::with_capacity(glyphs.len());
        for label in glyphs {
            let (width, mask) = raster.mask(label)?;
            if x + width >= WIDTH {
                x = 1;
                y += GLYPH_HEIGHT + 2;
                pixels.resize((WIDTH * (y + GLYPH_HEIGHT + 1)) as usize, 0);
            }
            for (row, source) in mask.chunks(width as usize).enumerate() {
                let i = (y as usize + row) * WIDTH as usize + x as usize;
                pixels[i..i + width as usize].copy_from_slice(source);
            }
            placed.push((label, x, y, width));
            x += width + 2;
        }
        let sleep = GlyphRaster::sleep()?.sleep_mask()?;
        let sleep_y = y + GLYPH_HEIGHT + 2;
        let height = sleep_y + sleep.height + 1;
        pixels.resize((WIDTH * height) as usize, 0);
        for (row, source) in sleep.pixels.chunks(sleep.width as usize).enumerate() {
            let i = (sleep_y as usize + row) * WIDTH as usize + 1;
            pixels[i..i + sleep.width as usize].copy_from_slice(source);
        }
        let sleep_z = SleepGlyph {
            uv: [
                1.0 / WIDTH as f32,
                sleep_y as f32 / height as f32,
                sleep.width as f32 / WIDTH as f32,
                sleep.height as f32 / height as f32,
            ],
            metrics: sleep.metrics,
        };
        let glyphs = placed
            .into_iter()
            .map(|(label, x, y, width)| {
                let uv = [
                    x as f32 / WIDTH as f32,
                    y as f32 / height as f32,
                    width as f32 / WIDTH as f32,
                    GLYPH_HEIGHT as f32 / height as f32,
                ];
                (
                    label,
                    Glyph {
                        uv,
                        half_width: width as f32 / (2.0 * GLYPH_SCALE as f32) + INSET,
                    },
                )
            })
            .collect();
        Ok(Self {
            width: WIDTH,
            height,
            pixels,
            glyphs,
            sleep_z,
        })
    }
}

struct GlyphRaster {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    text: HFONT,
    symbols: HFONT,
    width: u32,
    height: u32,
}

impl GlyphRaster {
    fn new() -> Result<Self, String> {
        Self::with_font(
            GLYPH_WIDTH,
            GLYPH_HEIGHT,
            12 * GLYPH_SCALE,
            FW_BOLD.0 as i32,
        )
    }

    fn sleep() -> Result<Self, String> {
        Self::with_font(SLEEP_SURFACE, SLEEP_SURFACE, SLEEP_FONT_SIZE, 800)
    }

    fn with_font(width: u32, height: u32, size: u32, weight: i32) -> Result<Self, String> {
        let mut raster = Self {
            dc: unsafe { CreateCompatibleDC(None) },
            bitmap: HBITMAP::default(),
            bits: ptr::null_mut(),
            text: HFONT::default(),
            symbols: HFONT::default(),
            width,
            height,
        };
        if raster.dc.is_invalid() {
            return Err("could not create the key label font surface".into());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = ptr::null_mut();
        unsafe {
            raster.bitmap =
                CreateDIBSection(Some(raster.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                    .map_err(|err| format!("key label bitmap: {err}"))?;
            raster.bits = bits.cast();
            SelectObject(raster.dc, raster.bitmap.into());
            SetBkMode(raster.dc, TRANSPARENT);
            SetTextColor(raster.dc, COLORREF(0x00ff_ffff));
        }
        raster.text = font(w!("Segoe UI"), size, weight);
        raster.symbols = font(w!("Segoe UI Symbol"), size, weight);
        if raster.text.is_invalid() || raster.symbols.is_invalid() {
            return Err("could not load the system key label fonts".into());
        }
        Ok(raster)
    }

    fn mask(&self, label: &str) -> Result<(u32, Vec<u8>), String> {
        let text: Vec<u16> = label.encode_utf16().collect();
        let mut extent = SIZE::default();
        unsafe {
            SelectObject(self.dc, self.text.into());
            if !label.is_ascii() {
                let mut indices = vec![0; text.len()];
                GetGlyphIndicesW(
                    self.dc,
                    PCWSTR(text.as_ptr()),
                    text.len() as i32,
                    indices.as_mut_ptr(),
                    GGI_MARK_NONEXISTING_GLYPHS,
                );
                if indices.contains(&u16::MAX) {
                    SelectObject(self.dc, self.symbols.into());
                }
            }
            if !GetTextExtentPoint32W(self.dc, &text, &mut extent).as_bool() {
                return Err("could not measure a key label".into());
            }
            let width = extent.cx as u32 + 2 * GLYPH_SCALE;
            if width > self.width {
                return Err("key label is too wide for the atlas".into());
            }
            let len = (self.width * self.height * 4) as usize;
            ptr::write_bytes(self.bits, 0, len);
            if !TextOutW(
                self.dc,
                GLYPH_SCALE as i32,
                (self.height as i32 - extent.cy) / 2,
                &text,
            )
            .as_bool()
                || !GdiFlush().as_bool()
            {
                return Err("could not rasterize a key label".into());
            }
            // GDI writes color, not alpha, into a 32-bit DIB.
            let pixels = std::slice::from_raw_parts(self.bits, len)
                .as_chunks::<4>()
                .0;
            let mask = pixels
                .chunks(self.width as usize)
                .flat_map(|row| row[..width as usize].iter().map(|pixel| pixel[1]))
                .collect();
            Ok((width, mask))
        }
    }

    fn sleep_mask(&self) -> Result<SleepMask, String> {
        let (width, mask) = self.mask("Z")?;
        let mut text_metrics = TEXTMETRICW::default();
        if !unsafe { GetTextMetricsW(self.dc, &mut text_metrics) }.as_bool() {
            return Err("could not measure the sleep glyph".into());
        }
        let (mut left, mut top, mut right, mut bottom) = (width, self.height, 0, 0);
        for (y, row) in mask.chunks(width as usize).enumerate() {
            for (x, &value) in row.iter().enumerate() {
                if value != 0 {
                    left = left.min(x as u32);
                    top = top.min(y as u32);
                    right = right.max(x as u32 + 1);
                    bottom = bottom.max(y as u32 + 1);
                }
            }
        }
        if right == 0 {
            return Err("the sleep glyph is empty".into());
        }
        let left = left.saturating_sub(2);
        let top = top.saturating_sub(2);
        let right = (right + 2).min(width);
        let bottom = (bottom + 2).min(self.height);
        let pixels = mask
            .chunks(width as usize)
            .skip(top as usize)
            .take((bottom - top) as usize)
            .flat_map(|row| row[left as usize..right as usize].iter().copied())
            .collect();
        let em = SLEEP_FONT_SIZE as f32;
        let baseline =
            ((self.height as i32 - text_metrics.tmHeight) / 2 + text_metrics.tmAscent) as f32;
        let leading = text_metrics.tmExternalLeading as f32 * 0.5;
        Ok(SleepMask {
            width: right - left,
            height: bottom - top,
            pixels,
            metrics: FontMetrics {
                advance: (width - 2 * GLYPH_SCALE) as f32 / em,
                ascent: (text_metrics.tmAscent as f32 + leading) / em,
                descent: (text_metrics.tmDescent as f32 + leading) / em,
                ink: [
                    (left as f32 - GLYPH_SCALE as f32) / em,
                    (top as f32 - baseline) / em,
                    (right - left) as f32 / em,
                    (bottom - top) as f32 / em,
                ],
            },
        })
    }
}

impl Drop for GlyphRaster {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            for handle in [self.bitmap.into(), self.text.into(), self.symbols.into()] {
                let _ = DeleteObject(handle);
            }
        }
    }
}

fn font(name: PCWSTR, size: u32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -(size as i32),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            name,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_z_has_a_distinct_high_resolution_extra_bold_mask() {
        let atlas = Atlas::build().unwrap();
        let key_raster = GlyphRaster::new().unwrap();
        let (key_width, key_mask) = key_raster.mask("Z").unwrap();
        let sleep_raster = GlyphRaster::sleep().unwrap();
        let sleep = sleep_raster.sleep_mask().unwrap();
        let mut metrics = TEXTMETRICW::default();
        assert!(unsafe { GetTextMetricsW(sleep_raster.dc, &mut metrics) }.as_bool());
        let mut requested = LOGFONTW::default();
        assert_eq!(
            unsafe {
                GetObjectW(
                    sleep_raster.text.into(),
                    std::mem::size_of::<LOGFONTW>() as i32,
                    Some((&mut requested as *mut LOGFONTW).cast()),
                )
            },
            std::mem::size_of::<LOGFONTW>() as i32,
        );
        assert_eq!(requested.lfWeight, 800);
        assert!(metrics.tmWeight >= FW_BOLD.0 as i32);
        assert!(sleep.width > key_width * 3);
        assert!(sleep.height > GLYPH_HEIGHT * 2);
        assert!(sleep.pixels.iter().any(|&value| (1..255).contains(&value)));
        let extract = |uv: [f32; 4]| {
            let [x, y, width, height] = [
                (uv[0] * atlas.width as f32).round() as usize,
                (uv[1] * atlas.height as f32).round() as usize,
                (uv[2] * atlas.width as f32).round() as usize,
                (uv[3] * atlas.height as f32).round() as usize,
            ];
            atlas
                .pixels
                .chunks(atlas.width as usize)
                .skip(y)
                .take(height)
                .flat_map(|row| row[x..x + width].iter().copied())
                .collect::<Vec<_>>()
        };
        assert_eq!(extract(atlas.glyphs["Z"].uv), key_mask);
        assert_eq!(extract(atlas.sleep_z.uv), sleep.pixels);
        assert_ne!(atlas.sleep_z.uv, atlas.glyphs["Z"].uv);
        assert!(atlas.sleep_z.metrics.advance > 0.5 && atlas.sleep_z.metrics.advance < 0.9);
        assert!(atlas.sleep_z.metrics.ink[1] < 0.0);
        assert!(atlas.sleep_z.metrics.ink[3] > 0.6);
    }

    #[test]
    fn fixed_key_atlas_rasterizes_text_and_layout_symbols() {
        let atlas = Atlas::build().unwrap();
        let a = atlas.glyphs["A"];
        assert!((a.half_width * 2.0 - 24.0).abs() <= 2.0);
        assert!(atlas.glyphs["space"].half_width > a.half_width);
        assert!(atlas.glyphs.len() > 60);
        let raster = GlyphRaster::new().unwrap();
        let missing = raster.mask("\u{ffff}").unwrap();
        for label in atlas.glyphs.keys() {
            let glyph = raster.mask(label).unwrap();
            assert!(glyph.1.iter().any(|&value| value > 128), "{label}");
            assert_ne!(glyph, missing, "{label}");
        }
    }
}
