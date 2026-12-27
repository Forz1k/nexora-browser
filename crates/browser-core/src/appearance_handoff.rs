//! Explicit, data-only exchange using the existing NEXORA Studio ModeProfile v1.
//! No commands, paths, profiles, URLs, model text or authority cross this boundary.
use crate::Appearance;
use serde::{Deserialize, Serialize};

pub const MAX_MODE_BYTES: usize = 4096;
pub const EXPORTED_MODE_NAME: &str = "NEXORA Browser";

// These are the six existing Win32 COLORREF palette families. Keep the
// renderer and handoff mapping on the same table; high contrast remains native.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccentPalette {
    pub dark: u32,
    pub light: u32,
}
pub const ACCENT_PALETTES: [AccentPalette; 6] = [
    AccentPalette {
        dark: 0xf88c81,
        light: 0xc9464f,
    },
    AccentPalette {
        dark: 0xaedc70,
        light: 0x48620c,
    },
    AccentPalette {
        dark: 0x98baff,
        light: 0x16478f,
    },
    AccentPalette {
        dark: 0xfbaabf,
        light: 0x921b63,
    },
    AccentPalette {
        dark: 0xe7d56a,
        light: 0x725700,
    },
    AccentPalette {
        dark: 0xe7a6fa,
        light: 0x852f80,
    },
];
fn rgb(colorref: u32) -> [u8; 3] {
    [
        colorref as u8,
        (colorref >> 8) as u8,
        (colorref >> 16) as u8,
    ]
}
pub fn rgb_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}
pub fn palette_hex(index: u8, light: bool) -> Option<String> {
    let palette = ACCENT_PALETTES.get(usize::from(index))?;
    Some(rgb_hex(rgb(if light {
        palette.light
    } else {
        palette.dark
    })))
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum StudioTheme {
    Dark,
    Light,
    System,
}
impl StudioTheme {
    pub fn browser_value(self) -> u8 {
        match self {
            Self::Dark => 0,
            Self::Light => 1,
            Self::System => 2,
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModeWire {
    schema: u8,
    name: String,
    theme: StudioTheme,
    accent: String,
    reduce_motion: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeOffer {
    theme: StudioTheme,
    source_rgb: [u8; 3],
    accent: u8,
    reduced_motion: bool,
}
impl ModeOffer {
    /// The rendered target, not a byte-for-byte color match. A palette index
    /// keeps the browser's contrasting light and dark colors paired.
    pub fn appearance(self, current: Appearance) -> Appearance {
        Appearance {
            theme: self.theme.browser_value(),
            accent: self.accent,
            reduced_motion: self.reduced_motion,
            ..current
        }
    }
    pub fn source_accent(self) -> String {
        rgb_hex(self.source_rgb)
    }
}
fn valid_name(s: &str) -> bool {
    // The Studio display name is required and bounded but is deliberately not
    // exposed by ModeOffer, copied to Browser or included in a receipt.
    let len = s.encode_utf16().count();
    (1..=48).contains(&len)
        && s.trim() == s
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{00ad}' | '\u{0600}'..='\u{0605}' |
                '\u{061c}' | '\u{06dd}' | '\u{070f}' | '\u{0890}'..='\u{0891}' |
                '\u{08e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
                '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' |
                '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' |
                '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}' |
                '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' |
                '\u{e0001}' | '\u{e0020}'..='\u{e007f}')
        })
}

fn parse_rgb(s: &str) -> Option<[u8; 3]> {
    let b = s.as_bytes();
    if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let n = u32::from_str_radix(&s[1..], 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
fn nearest(source: [u8; 3]) -> u8 {
    // Stable family based on the canonical dark swatches, regardless of
    // current system theme. Ties resolve to the first existing family.
    ACCENT_PALETTES
        .iter()
        .enumerate()
        .min_by_key(|(_, palette)| {
            rgb(palette.dark)
                .iter()
                .zip(source)
                .map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
                .sum::<i32>()
        })
        .map_or(0, |(i, _)| i as u8)
}
/// Read a strict, complete ModeProfile directly into the typed serde struct
/// (not a Value map, which would discard duplicate members). No error echoes
/// or untrusted strings are returned to UI/logs.
pub fn parse_mode_profile(bytes: &[u8]) -> Option<ModeOffer> {
    if !(2..=MAX_MODE_BYTES).contains(&bytes.len()) {
        return None;
    }
    let wire: ModeWire = serde_json::from_slice(bytes).ok()?;
    if wire.schema != 1 || !valid_name(&wire.name) {
        return None;
    }
    let source_rgb = parse_rgb(&wire.accent)?;
    Some(ModeOffer {
        theme: wire.theme,
        source_rgb,
        accent: nearest(source_rgb),
        reduced_motion: wire.reduce_motion,
    })
}

/// Export only a portable appearance. The canonical dark-family accent is
/// intentionally independent of the current native theme/high contrast; this
/// preserves the selected family if the profile is explicitly imported back.
/// No session, account, profile name, path or browsing data is an input.
pub fn export_mode_profile(appearance: Appearance) -> Option<Vec<u8>> {
    let theme = match appearance.theme {
        0 => StudioTheme::Dark,
        1 => StudioTheme::Light,
        2 => StudioTheme::System,
        _ => return None,
    };
    let wire = ModeWire {
        schema: 1,
        name: EXPORTED_MODE_NAME.into(),
        theme,
        accent: palette_hex(appearance.accent, false)?,
        reduce_motion: appearance.reduced_motion,
    };
    let bytes = serde_json::to_vec_pretty(&wire).ok()?;
    // The existing exact parser also verifies schema, bounded bytes and the
    // stable original family, rather than introducing a second wire format.
    let offer = parse_mode_profile(&bytes)?;
    (offer.appearance(appearance) == appearance).then_some(bytes)
}
