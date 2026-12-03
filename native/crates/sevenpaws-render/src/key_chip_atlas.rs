use std::collections::BTreeMap;
use std::ptr;

use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::core::{PCWSTR, w};

use crate::layout::LayoutId;

const GLYPH_SCALE: u32 = 2;
const GLYPH_WIDTH: u32 = 144;
const GLYPH_HEIGHT: u32 = 20 * GLYPH_SCALE;
pub(super) const CHIP_HEIGHT: f32 = 22.0;
pub(super) const INSET: f32 = 7.0;

#[derive(Clone, Copy)]
pub(super) struct Glyph {
    pub uv: [f32; 4],
    pub half_width: f32,
}

pub(super) struct Atlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub glyphs: BTreeMap<&'static str, Glyph>,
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
        let height = y + GLYPH_HEIGHT + 1;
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
        })
    }
}

struct GlyphRaster {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    text: HFONT,
    symbols: HFONT,
}

impl GlyphRaster {
    fn new() -> Result<Self, String> {
        let mut raster = Self {
            dc: unsafe { CreateCompatibleDC(None) },
            bitmap: HBITMAP::default(),
            bits: ptr::null_mut(),
            text: HFONT::default(),
            symbols: HFONT::default(),
        };
        if raster.dc.is_invalid() {
            return Err("could not create the key label font surface".into());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: GLYPH_WIDTH as i32,
                biHeight: -(GLYPH_HEIGHT as i32),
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
        raster.text = font(w!("Segoe UI"));
        raster.symbols = font(w!("Segoe UI Symbol"));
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
            if width > GLYPH_WIDTH {
                return Err("key label is too wide for the atlas".into());
            }
            let len = (GLYPH_WIDTH * GLYPH_HEIGHT * 4) as usize;
            ptr::write_bytes(self.bits, 0, len);
            if !TextOutW(
                self.dc,
                GLYPH_SCALE as i32,
                (GLYPH_HEIGHT as i32 - extent.cy) / 2,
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
                .chunks(GLYPH_WIDTH as usize)
                .flat_map(|row| row[..width as usize].iter().map(|pixel| pixel[1]))
                .collect();
            Ok((width, mask))
        }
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

fn font(name: PCWSTR) -> HFONT {
    unsafe {
        CreateFontW(
            -(12 * GLYPH_SCALE as i32),
            0,
            0,
            0,
            FW_BOLD.0 as i32,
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
