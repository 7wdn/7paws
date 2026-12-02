//! Coat palette: one table per built-in coat, mirroring `src/pet/coats.ts`.
//!
//! The whole cat reads its colours from here, so switching the coat recolours
//! body, paws, ears, face and tail at once.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Solid,
    Tabby,
    Calico,
    Point,
}

#[derive(Clone, Copy, Debug)]
pub struct Coat {
    pub id: &'static str,
    pub fur: [f32; 3],
    pub paw: [f32; 3],
    pub inner: [f32; 3],
    pub eye: [f32; 3],
    pub pupil: [f32; 3],
    pub whisker: [f32; 3],
    pub line: [f32; 3],
    pub pattern: Pattern,
}

const fn rgb(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    ]
}

pub static COATS: [Coat; 13] = [
    coat(
        "tuxedo",
        0x161616,
        0xf8f5ea,
        0x2a2521,
        0xe7bd3a,
        0x0c0c0c,
        0xf3f0e4,
        0xe7bd3a,
        Pattern::Solid,
    ),
    coat(
        "orange",
        0xe9973f,
        0xfbe8c9,
        0xd98a86,
        0x6b9440,
        0x161713,
        0xfffaf0,
        0x7a4312,
        Pattern::Tabby,
    ),
    coat(
        "tabby",
        0xa08a6c,
        0xd7c6a8,
        0xd9a79a,
        0x8fae4a,
        0x14150f,
        0xf4f0e4,
        0x3f3324,
        Pattern::Tabby,
    ),
    coat(
        "calico",
        0xf8f6ef,
        0xf8f6ef,
        0xf2b9b0,
        0xc79a2e,
        0x141310,
        0xb5b1a2,
        0x8a8676,
        Pattern::Calico,
    ),
    coat(
        "siamese",
        0xe2d6c0,
        0x2e2521,
        0x3a2f28,
        0x8fbde8,
        0x0e1113,
        0xefe8dc,
        0x4a3c30,
        Pattern::Point,
    ),
    coat(
        "black",
        0x101010,
        0x101010,
        0x101010,
        0xeab03c,
        0x050505,
        0xa4a79e,
        0x8b8f86,
        Pattern::Solid,
    ),
    coat(
        "white",
        0xf8f6ef,
        0xf8f6ef,
        0xf2b9b0,
        0x5aa9c9,
        0x111310,
        0xb5b1a2,
        0x8a8676,
        Pattern::Solid,
    ),
    coat(
        "blue",
        0x8090a0,
        0xcdd5da,
        0xc59aa0,
        0xe0a63a,
        0x121412,
        0xf4f4ee,
        0x3c4650,
        Pattern::Solid,
    ),
    coat(
        "gray-white",
        0x77808b,
        0xf8f6ef,
        0xc59aa0,
        0xe0a63a,
        0x121412,
        0xf4f4ee,
        0x3c4650,
        Pattern::Solid,
    ),
    coat(
        "orange-white",
        0xe9973f,
        0xfbf3e4,
        0xefb0a0,
        0x5c9a3a,
        0x161713,
        0xfffaf0,
        0x7a4312,
        Pattern::Solid,
    ),
    coat(
        "tortie",
        0x24201d,
        0x24201d,
        0xb98a80,
        0xe2a83a,
        0x141310,
        0xe8e4da,
        0x8b8f86,
        Pattern::Calico,
    ),
    coat(
        "cream",
        0xf2dcb3,
        0xfaf0dc,
        0xeeaaa0,
        0xc4722a,
        0x3a2f28,
        0xb5a688,
        0x9a7b52,
        Pattern::Tabby,
    ),
    coat(
        "silver",
        0xd6dadd,
        0xf1f2f2,
        0xe6b6b6,
        0x4aa868,
        0x1c1d1a,
        0x9ea6ac,
        0x6e767c,
        Pattern::Solid,
    ),
];

#[allow(clippy::too_many_arguments)]
const fn coat(
    id: &'static str,
    fur: u32,
    paw: u32,
    inner: u32,
    eye: u32,
    pupil: u32,
    whisker: u32,
    line: u32,
    pattern: Pattern,
) -> Coat {
    Coat {
        id,
        fur: rgb(fur),
        paw: rgb(paw),
        inner: rgb(inner),
        eye: rgb(eye),
        pupil: rgb(pupil),
        whisker: rgb(whisker),
        line: rgb(line),
        pattern,
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);

/// Selects the coat by id; returns false for an unknown id (tuxedo stays).
pub fn set_active(id: &str) -> bool {
    match COATS.iter().position(|coat| coat.id == id) {
        Some(index) => {
            ACTIVE.store(index as u8, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

pub fn active() -> &'static Coat {
    &COATS[ACTIVE.load(Ordering::Relaxed) as usize]
}

/// The eyelid colour: fur, unless the coat is so pale that a fur lid would
/// disappear against the iris.
pub fn lid() -> [f32; 3] {
    let fur = active().fur;
    if luminance(fur) < 0.16 {
        active().eye
    } else {
        [fur[0] * 0.78, fur[1] * 0.78, fur[2] * 0.78]
    }
}

pub fn blush() -> [f32; 3] {
    let eye = active().eye;
    [
        (eye[0] * 0.55 + 0.42).min(1.0),
        (eye[1] * 0.30 + 0.22).min(1.0),
        (eye[2] * 0.30 + 0.28).min(1.0),
    ]
}

fn luminance(color: [f32; 3]) -> f32 {
    0.299 * color[0] + 0.587 * color[1] + 0.114 * color[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_coat_has_a_unique_id() {
        let mut ids: Vec<&str> = COATS.iter().map(|c| c.id).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total);
        assert_eq!(total, 13);
    }

    #[test]
    fn tuxedo_is_the_default() {
        assert_eq!(active().id, "tuxedo");
    }

    #[test]
    fn selecting_a_coat_changes_the_fur() {
        let before = active().fur;
        assert!(set_active("orange"));
        assert_ne!(active().fur, before);
        assert!(set_active("tuxedo"));
    }

    #[test]
    fn unknown_coat_is_rejected() {
        assert!(!set_active("no-such-coat"));
        assert_eq!(active().id, "tuxedo");
    }
}
