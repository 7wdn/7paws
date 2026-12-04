//! Materials for the built-in coats.

use std::{
    cell::RefCell,
    sync::atomic::{AtomicU8, Ordering},
};

use sevenpaws_config::cats::{CatSpot, CustomCat};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pattern {
    Solid,
    Tabby,
    Patches { a: [f32; 3], b: [f32; 3] },
    Point { mask: [f32; 3] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coat {
    pub id: &'static str,
    pub fur: [f32; 3],
    pub paw: [f32; 3],
    pub ear: [f32; 3],
    pub inner: [f32; 3],
    pub tail: [f32; 3],
    pub leg_tip: [f32; 3],
    pub eye: [f32; 3],
    pub eye2: [f32; 3],
    pub textured: bool,
    pub custom: bool,
    pub lid: [f32; 3],
    pub shut: [f32; 3],
    pub whisker: [f32; 3],
    pub whisker_out: [f32; 3],
    pub line: [f32; 3],
    pub stripe: [f32; 3],
    pub pattern: Pattern,
}

pub(crate) const fn rgb(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    ]
}

const fn coat(
    id: &'static str,
    fur: u32,
    paw: u32,
    inner: u32,
    eye: u32,
    whisker: u32,
    line: u32,
) -> Coat {
    let fur = rgb(fur);
    let eye = rgb(eye);
    let line = rgb(line);
    let luma = 0.2126 * fur[0] + 0.7152 * fur[1] + 0.0722 * fur[2];
    Coat {
        id,
        fur,
        paw: rgb(paw),
        ear: fur,
        inner: rgb(inner),
        tail: fur,
        leg_tip: fur,
        eye,
        eye2: eye,
        textured: false,
        custom: false,
        lid: fur,
        shut: if luma < 0.16 { eye } else { line },
        whisker: rgb(whisker),
        whisker_out: line,
        line,
        stripe: fur,
        pattern: Pattern::Solid,
    }
}

pub static COATS: [Coat; 13] = [
    coat(
        "tuxedo", 0x151515, 0xf8f6ef, 0x151515, 0xe2b93b, 0xf4f4ee, 0x8b8f86,
    ),
    Coat {
        stripe: rgb(0xc26a1f),
        pattern: Pattern::Tabby,
        ..coat(
            "orange", 0xe9973f, 0xfbe8c9, 0xe9973f, 0x5c8a3a, 0xfffaf0, 0x7a4312,
        )
    },
    Coat {
        stripe: rgb(0x4d3d2b),
        pattern: Pattern::Tabby,
        ..coat(
            "tabby", 0xa08a6c, 0xa08a6c, 0xd9a79a, 0x8fae4a, 0xf4f0e4, 0x3f3324,
        )
    },
    Coat {
        tail: rgb(0x1d1c1a),
        whisker_out: rgb(0xb5b1a2),
        pattern: Pattern::Patches {
            a: rgb(0xe9973f),
            b: rgb(0x1d1c1a),
        },
        ..coat(
            "calico", 0xf8f6ef, 0xf8f6ef, 0xf2b9b0, 0xc79a2e, 0xb5b1a2, 0x8a8676,
        )
    },
    Coat {
        ear: rgb(0x2e2521),
        tail: rgb(0x2e2521),
        leg_tip: rgb(0x2e2521),
        lid: rgb(0x2e2521),
        shut: rgb(0x16110f),
        whisker_out: rgb(0x8a7b66),
        pattern: Pattern::Point {
            mask: rgb(0x2e2521),
        },
        ..coat(
            "siamese", 0xe2d6c0, 0x2e2521, 0x3a2f28, 0x8fbde8, 0xefe8dc, 0x4a3c30,
        )
    },
    Coat {
        whisker_out: rgb(0x101010),
        ..coat(
            "black", 0x101010, 0x101010, 0x101010, 0xeab03c, 0xa4a79e, 0x8b8f86,
        )
    },
    Coat {
        whisker_out: rgb(0xb5b1a2),
        ..coat(
            "white", 0xf8f6ef, 0xf8f6ef, 0xf2b9b0, 0x5aa9c9, 0xb5b1a2, 0x8a8676,
        )
    },
    Coat {
        stripe: rgb(0x667686),
        ..coat(
            "blue", 0x8090a0, 0x8090a0, 0xc59aa0, 0xe0a63a, 0xf4f4ee, 0x3c4650,
        )
    },
    coat(
        "gray-white",
        0x77808b,
        0xf8f6ef,
        0xc59aa0,
        0xe0a63a,
        0xf4f4ee,
        0x3c4650,
    ),
    coat(
        "orange-white",
        0xe9973f,
        0xfbf3e4,
        0xefb0a0,
        0x5c9a3a,
        0xfffaf0,
        0x7a4312,
    ),
    Coat {
        whisker_out: rgb(0x24201d),
        pattern: Pattern::Patches {
            a: rgb(0xc8692c),
            b: rgb(0x8c4d22),
        },
        ..coat(
            "tortie", 0x24201d, 0x24201d, 0xb98a80, 0xe2a83a, 0xe8e4da, 0x8b8f86,
        )
    },
    Coat {
        stripe: rgb(0xe2bf8a),
        whisker_out: rgb(0xb5a688),
        pattern: Pattern::Tabby,
        ..coat(
            "cream", 0xf2dcb3, 0xfaf0dc, 0xeeaaa0, 0xc4722a, 0xb5a688, 0x9a7b52,
        )
    },
    Coat {
        whisker_out: rgb(0x9ea6ac),
        ..coat(
            "silver", 0xd6dadd, 0xf1f2f2, 0xe6b6b6, 0x4aa868, 0x9ea6ac, 0x6e767c,
        )
    },
];

static ACTIVE: AtomicU8 = AtomicU8::new(0);

// Custom materials belong to the rendering thread, not the desktop loop.
thread_local! {
    static CUSTOM: RefCell<Option<(Coat, Vec<CatSpot>)>> = const { RefCell::new(None) };
    static REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn set_active(id: &str) -> bool {
    let Some(index) = COATS.iter().position(|coat| coat.id == id) else {
        return false;
    };
    CUSTOM.with(|custom| {
        if custom.borrow_mut().take().is_some() {
            REVISION.with(|revision| revision.set(revision.get().wrapping_add(1)));
        }
    });
    ACTIVE.store(index as u8, Ordering::Relaxed);
    true
}

pub fn active() -> Coat {
    CUSTOM.with(|custom| {
        custom.borrow().as_ref().map_or(
            COATS[ACTIVE.load(Ordering::Relaxed) as usize],
            |(coat, _)| *coat,
        )
    })
}

pub(crate) fn revision() -> u64 {
    REVISION.with(std::cell::Cell::get)
}

pub(crate) fn with_spots<R>(f: impl FnOnce(&[CatSpot]) -> R) -> R {
    CUSTOM.with(|custom| {
        f(custom
            .borrow()
            .as_ref()
            .map_or(&[], |(_, spots)| spots.as_slice()))
    })
}

pub fn set_custom(cat: &CustomCat) {
    CUSTOM.with(|custom| *custom.borrow_mut() = Some((palette(cat), cat.spots.clone())));
    REVISION.with(|revision| revision.set(revision.get().wrapping_add(1)));
}

fn parse_color(hex: &str) -> [f32; 3] {
    rgb(u32::from_str_radix(&hex[1..], 16).unwrap())
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| ((a[i] * (1.0 - t) + b[i] * t) * 255.0).round() / 255.0)
}

pub(crate) fn palette(cat: &CustomCat) -> Coat {
    let fur = parse_color(&cat.fur);
    let patch = parse_color(&cat.patch);
    let eye = parse_color(&cat.eye);
    let luma = 0.2126 * fur[0] + 0.7152 * fur[1] + 0.0722 * fur[2];
    let line = if luma < 0.2 {
        mix(fur, rgb(0xb5b1a2), 0.6)
    } else if luma > 0.8 {
        mix(fur, rgb(0x8a8676), 0.75)
    } else {
        mix(fur, rgb(0x1c1a16), 0.5)
    };
    let pattern = match cat.pattern.as_str() {
        "tabby" => Pattern::Tabby,
        "calico" => Pattern::Patches {
            a: patch,
            b: parse_color(&cat.accent),
        },
        _ => Pattern::Solid,
    };
    Coat {
        id: "custom",
        fur,
        paw: if matches!(cat.pattern.as_str(), "solid" | "calico") {
            fur
        } else {
            patch
        },
        ear: fur,
        inner: mix(fur, rgb(0xf2b9b0), if luma > 0.78 { 0.65 } else { 0.45 }),
        tail: if cat.pattern == "calico" {
            parse_color(&cat.accent)
        } else {
            fur
        },
        leg_tip: fur,
        eye,
        eye2: if cat.eye2.is_empty() {
            eye
        } else {
            parse_color(&cat.eye2)
        },
        textured: pattern != Pattern::Solid || !cat.spots.is_empty(),
        custom: true,
        lid: fur,
        shut: if luma < 0.16 { eye } else { line },
        whisker: if luma > 0.7 {
            rgb(0xb5b1a2)
        } else {
            rgb(0xf4f4ee)
        },
        whisker_out: line,
        line,
        stripe: if cat.pattern == "tabby" {
            mix(fur, rgb(0x1c1a16), 0.28)
        } else {
            fur
        },
        pattern,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_patterns_and_heterochromia_use_the_palette_slots() {
        let mut cat = CustomCat {
            fur: "#e9973f".into(),
            patch: "#fbe8c9".into(),
            accent: "#121212".into(),
            eye: "#00ff00".into(),
            eye2: "#0000ff".into(),
            ..Default::default()
        };
        cat.normalize();
        let bicolor = palette(&cat);
        assert_eq!(bicolor.paw, parse_color(&cat.patch));
        assert_ne!(bicolor.eye, bicolor.eye2);
        cat.pattern = "solid".into();
        assert_eq!(palette(&cat).paw, bicolor.fur);
        cat.pattern = "tabby".into();
        assert_eq!(palette(&cat).pattern, Pattern::Tabby);
        assert_ne!(palette(&cat).stripe, bicolor.fur);
        cat.pattern = "calico".into();
        let calico = palette(&cat);
        assert_eq!(calico.tail, parse_color(&cat.accent));
        assert_eq!(calico.paw, calico.fur);
        assert_eq!(
            calico.pattern,
            Pattern::Patches {
                a: bicolor.paw,
                b: calico.tail
            }
        );
    }

    #[test]
    fn same_id_selection_changes_revision_and_resets_without_leaking_state() {
        let mut cat = CustomCat::default();
        cat.normalize();
        set_custom(&cat);
        let before = revision();
        cat.eye2 = "#abcdef".into();
        set_custom(&cat);
        assert_ne!(revision(), before);
        assert_eq!(active().eye2, rgb(0xabcdef));
        set_active("tuxedo");
        assert_eq!(active(), COATS[0]);
        with_spots(|spots| assert!(spots.is_empty()));
    }

    #[test]
    fn built_in_coats_use_the_expected_ids_and_order() {
        assert_eq!(
            COATS.map(|coat| coat.id),
            [
                "tuxedo",
                "orange",
                "tabby",
                "calico",
                "siamese",
                "black",
                "white",
                "blue",
                "gray-white",
                "orange-white",
                "tortie",
                "cream",
                "silver",
            ]
        );
        assert!(!set_active("no-such-coat"));
    }

    #[test]
    fn distinct_materials_are_not_replaced_by_the_base_fur() {
        let calico = COATS[3];
        assert_eq!(calico.tail, rgb(0x1d1c1a));
        let siamese = COATS[4];
        assert_eq!(siamese.paw, rgb(0x2e2521));
        for color in [siamese.ear, siamese.tail, siamese.leg_tip, siamese.lid] {
            assert_eq!(color, siamese.paw);
        }
        assert_eq!(siamese.shut, rgb(0x16110f));
        assert_eq!(COATS[5].whisker_out, COATS[5].fur);
        assert_eq!(COATS[6].whisker_out, COATS[6].whisker);
        assert_ne!(COATS[7].stripe, COATS[7].fur);
        assert_eq!(COATS[9].stripe, COATS[9].fur);
        assert_eq!(COATS[10].whisker_out, COATS[10].fur);
        for &i in &[11, 12] {
            assert_eq!(COATS[i].whisker_out, COATS[i].whisker);
        }
    }
}
