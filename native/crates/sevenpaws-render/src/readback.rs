//! Row repacking for buffer readbacks (drop the 256-byte row padding).

pub fn tight_rows(data: &[u8], width: u32, height: u32, padded_row_bytes: u32) -> Vec<u8> {
    let row_bytes = width as usize * 4;
    let mut pixels = vec![0u8; row_bytes * height as usize];
    for row in 0..height as usize {
        let src = row * padded_row_bytes as usize;
        pixels[row * row_bytes..(row + 1) * row_bytes].copy_from_slice(&data[src..src + row_bytes]);
    }
    pixels
}
