use browser_core::appearance_handoff::{
    palette_hex, parse_mode_profile, ACCENT_PALETTES, MAX_MODE_BYTES,
};
use browser_core::{Appearance, Session, TabDescriptor};
const FIXTURE: &[u8] = include_bytes!("fixtures/nexora-mode-export-v47.json");

#[test]
fn actual_studio_export_is_typed_without_importing_private_name_or_session() {
    let offer = parse_mode_profile(FIXTURE).expect("exact exported fixture");
    assert_eq!(offer.source_accent(), "#9D87FF");
    let before = Appearance {
        startup_list: true,
        layout: 2,
        width: 264,
        density: 1,
        accent: 2,
        reduced_motion: false,
        theme: 0,
    };
    let next = offer.appearance(before);
    assert_eq!(
        next,
        Appearance {
            theme: 1,
            accent: 0,
            reduced_motion: true,
            ..before
        }
    );
    assert_eq!(palette_hex(next.accent, false).unwrap(), "#818CF8");
    assert_eq!(palette_hex(next.accent, true).unwrap(), "#4F46C9");
    // Pure offer has no session/path/name access. Only the explicit receiver
    // assignment to Appearance and redundant legacy light is performed.
    let original = Session {
        version: 4,
        shield_enabled: true,
        tabs: vec![TabDescriptor::Home],
        pinned: vec![true],
        history: vec!["https://synthetic.invalid/history".into()],
        bookmarks: vec!["https://synthetic.invalid/bookmark".into()],
        office: true,
        custom: true,
        warm: 2,
        search: 2,
        appearance: before,
        ..Session::default()
    };
    let mut applied = original.clone();
    applied.appearance = next;
    applied.light = true;
    assert_eq!(
        applied,
        Session {
            appearance: next,
            light: true,
            ..original
        }
    );
    assert!(!format!("{offer:?}").contains("V47"));
}
#[test]
fn hostile_and_partial_documents_never_become_an_offer() {
    let valid = std::str::from_utf8(FIXTURE).unwrap();
    let invalid = [
        valid.replace("\"schema\": 1", "\"schema\": 2"),
        valid.replace("\"schema\": 1", "\"schema\": 1, \"schema\": 1"),
        valid.replace(
            "\"theme\": \"Light\"",
            "\"theme\": \"Light\", \"theme\":\"Dark\"",
        ),
        valid.replace("\"theme\": \"Light\"", "\"theme\": \"light\""),
        valid.replace("\"accent\": \"#9D87FF\"", "\"accent\": \"#12345678\""),
        valid.replace(
            "\"accent\": \"#9D87FF\"",
            "\"accent\": \"https://example.invalid\"",
        ),
        valid.replace("\"name\":", "\"Name\":"),
        valid.replace("\"reduceMotion\": true", "\"reduceMotion\": \"true\""),
        valid.replace(
            "\"schema\": 1",
            "\"schema\": 1, \"url\":\"https://synthetic.invalid/\"",
        ),
        valid.replace("\"schema\": 1", "\"schema\": 1, \"command\":\"shell\""),
        valid.replace("\"schema\": 1", "\"schema\": 1, \"history\":[]"),
        valid.replace("\"schema\": 1", "\"schema\": 1, \"appearance\":{}"),
        valid.replace(",\n  \"reduceMotion\": true", ""),
        valid.replace(" V47", "\\u0000V47"),
        valid.replace(" V47", "\\u202EV47"),
        valid.replace(" V47", "\\ud800"),
    ];
    for text in invalid {
        assert_ne!(text, valid);
        assert!(parse_mode_profile(text.as_bytes()).is_none());
    }
    for bytes in [
        vec![],
        vec![0xff, 0xff],
        b"{}".to_vec(),
        b"[]".to_vec(),
        [b"\xef\xbb\xbf".as_slice(), FIXTURE].concat(),
        [FIXTURE, b"{}"].concat(),
        vec![b' '; MAX_MODE_BYTES + 1],
    ] {
        assert!(parse_mode_profile(&bytes).is_none());
    }
}
#[test]
fn exact_theme_and_stable_palette_families_keep_both_contrasts() {
    fn lum(c: u32) -> f64 {
        let v = [c as u8, (c >> 8) as u8, (c >> 16) as u8].map(|n| {
            let x = f64::from(n) / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
    }
    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    let before = Appearance::default();
    for (i, p) in ACCENT_PALETTES.iter().enumerate() {
        let source = palette_hex(i as u8, false).unwrap();
        for (theme, expected) in [("Dark", 0), ("Light", 1), ("System", 2)] {
            let data = format!(
                r#"{{"schema":1,"name":"Fixture","theme":"{theme}","accent":"{source}","reduceMotion":false}}"#
            );
            let mode = parse_mode_profile(data.as_bytes()).unwrap();
            assert_eq!(
                mode.appearance(before),
                Appearance {
                    theme: expected,
                    accent: i as u8,
                    ..before
                }
            );
        }
        // Real renderer's unchanged backgrounds, all six contrast pairings.
        for dark in [0x17100e, 0x241a17, 0x322420] {
            assert!(contrast(p.dark, dark) >= 4.5);
        }
        for light in [0xf9f6f5, 0xffffff, 0xf3edeb] {
            assert!(contrast(p.light, light) >= 4.5);
        }
    }
    assert!(palette_hex(6, true).is_none());
}

#[test]
fn browser_export_exact_fixture_and_all_portable_palette_families() {
    use browser_core::appearance_handoff::{export_mode_profile, EXPORTED_MODE_NAME};
    let before = Appearance {
        startup_list: true,
        layout: 2,
        width: 264,
        density: 1,
        accent: 0,
        reduced_motion: true,
        theme: 1,
    };
    const BROWSER_EXPORT: &[u8] = include_bytes!("fixtures/nexora-browser-mode-export-v51.json");
    assert_eq!(export_mode_profile(before).unwrap(), BROWSER_EXPORT);
    // All thirty-six exact typed combinations round-trip, without exposing
    // unrelated Browser fields or the live system/high-contrast theme.
    for theme in 0..=2 {
        for accent in 0..6 {
            for reduced_motion in [false, true] {
                let a = Appearance {
                    theme,
                    accent,
                    reduced_motion,
                    ..before
                };
                let bytes = export_mode_profile(a).unwrap();
                assert!(bytes.len() <= MAX_MODE_BYTES);
                assert_eq!(parse_mode_profile(&bytes).unwrap().appearance(a), a);
                let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(json.as_object().unwrap().len(), 5);
                assert_eq!(json["schema"], 1);
                assert_eq!(json["name"], EXPORTED_MODE_NAME);
                assert_eq!(json["theme"], ["Dark", "Light", "System"][theme as usize]);
                assert_eq!(json["accent"], palette_hex(accent, false).unwrap());
                assert_eq!(json["reduceMotion"], reduced_motion);
                assert_eq!(
                    bytes,
                    export_mode_profile(Appearance {
                        layout: 0,
                        width: 160,
                        density: 0,
                        startup_list: false,
                        ..a
                    })
                    .unwrap()
                );
            }
        }
    }
    assert!(export_mode_profile(Appearance { theme: 3, ..before }).is_none());
    assert!(export_mode_profile(Appearance {
        accent: 6,
        ..before
    })
    .is_none());
}
