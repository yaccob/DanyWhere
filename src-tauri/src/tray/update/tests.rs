//! The dot on every icon the tray can show, and the menu's line.

use super::super::{get_icon_path, AppTheme};
use super::*;
use danywhere_core::tray_state::TrayIconState;
use std::path::Path;
use tauri::image::Image;

/// Every icon the tray chooses: each theme, each state, with and without
/// the warning's mark and the padlock of a profile fixed by hand.
fn every_icon() -> Vec<(AppTheme, &'static str)> {
    let mut icons = Vec::new();
    for theme in [AppTheme::Dark, AppTheme::Light, AppTheme::Colored] {
        for state in [
            TrayIconState::Idle,
            TrayIconState::Recording,
            TrayIconState::Transcribing,
        ] {
            for warning in [false, true] {
                for manual in [false, true] {
                    let path = get_icon_path(theme.clone(), state, warning, manual);
                    if !icons.iter().any(|(_, known)| *known == path) {
                        icons.push((theme.clone(), path));
                    }
                }
            }
        }
    }
    icons
}

fn icon(path: &str) -> Image<'static> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    Image::from_path(&file)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .to_owned()
}

fn pixel(image: &Image<'_>, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.width() + x) * 4) as usize;
    image.rgba()[at..at + 4].try_into().unwrap()
}

#[test]
fn every_icon_the_tray_shows_is_drawn_with_the_dot() {
    let icons = every_icon();
    // Idle, recording, at work; the warning and the padlock; three themes.
    assert_eq!(icons.len(), 18);
    for (theme, path) in icons {
        let plain = icon(path);
        let dotted = with_dot(&plain, &theme);
        assert_eq!((dotted.width(), dotted.height()), (64, 64), "{path}");
        let (cx, cy, radius, outer) = place(plain.width());
        // The dot: the theme's accent, opaque, at its centre.
        let [r, g, b, a] = pixel(&dotted, cx as u32, cy as u32);
        assert_eq!(
            [r, g, b, a],
            [colour(&theme)[0], colour(&theme)[1], colour(&theme)[2], 255],
            "{path}"
        );
        // The ring around it is cut out of the symbol.
        let ring = (radius + outer) / 2.0;
        for (dx, dy) in [(-ring, 0.0), (0.0, ring), (-ring * 0.7, ring * 0.7)] {
            let [.., alpha] = pixel(&dotted, (cx + dx) as u32, (cy + dy) as u32);
            assert_eq!(alpha, 0, "{path} at {dx},{dy}");
        }
        // Everything else is the icon as it was: the symbol, the warning's
        // mark at the bottom right, the padlock at the bottom left.
        let mut changed_outside = 0;
        for y in 0..plain.height() {
            for x in 0..plain.width() {
                let (fx, fy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let far = (fx * fx + fy * fy).sqrt() > outer + 1.0;
                if far && pixel(&plain, x, y) != pixel(&dotted, x, y) {
                    changed_outside += 1;
                }
            }
        }
        assert_eq!(changed_outside, 0, "{path}");
        // The dot shows: drawn, the icon differs from the one without.
        assert_ne!(plain.rgba(), dotted.rgba(), "{path}");
    }
}

#[test]
fn without_the_dot_the_icon_is_the_file() {
    for (_, path) in every_icon() {
        let plain = icon(path);
        assert_eq!(
            super::super::icon_image(&plain, None).rgba(),
            plain.rgba(),
            "{path}"
        );
    }
}

#[test]
fn the_tray_draws_the_dot_only_while_a_version_waits() {
    for (theme, path) in every_icon() {
        let plain = icon(path);
        let dotted = super::super::icon_image(&plain, Some(&theme));
        assert_eq!(dotted.rgba(), with_dot(&plain, &theme).rgba(), "{path}");
    }
}

#[test]
fn the_dot_keeps_off_the_warning_and_the_padlock() {
    // What the warning's mark and the padlock add to an icon is never
    // touched by the dot or its ring.
    for (theme, plain_path, marked_path) in [
        (
            AppTheme::Dark,
            "resources/tray_idle.png",
            "resources/tray_idle_manual_warning.png",
        ),
        (
            AppTheme::Light,
            "resources/tray_idle_dark.png",
            "resources/tray_idle_manual_warning_dark.png",
        ),
        (
            AppTheme::Colored,
            "resources/danywhere.png",
            "resources/danywhere_manual_warning.png",
        ),
    ] {
        let plain = icon(plain_path);
        let marked = icon(marked_path);
        let dotted = with_dot(&marked, &theme);
        for y in 0..64 {
            for x in 0..64 {
                let mark =
                    pixel(&marked, x, y) != pixel(&plain, x, y) && pixel(&marked, x, y)[3] > 0;
                if mark {
                    assert_eq!(
                        pixel(&dotted, x, y),
                        pixel(&marked, x, y),
                        "{marked_path} at {x},{y}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_dot_scales_with_the_icon() {
    for width in [16_u32, 22, 32, 64, 128] {
        // The disc lies whole on the icon; the ring may run off its edge.
        let (cx, cy, radius, outer) = place(width);
        assert!(cx + radius <= width as f32, "{width}");
        assert!(cy - radius >= 0.0, "{width}");
        assert!(outer > radius, "{width}");
        assert!(radius >= width as f32 / 8.0, "{width}");
        let mut rgba = vec![255; (width * width * 4) as usize];
        draw(&mut rgba, width, width, ON_LIGHT);
    }
}

#[test]
fn the_colours_are_the_apps_accents() {
    assert_eq!(colour(&AppTheme::Dark), [0x5b, 0xb3, 0xc0]);
    assert_eq!(colour(&AppTheme::Light), [0x3c, 0x9c, 0xaa]);
    assert_eq!(colour(&AppTheme::Colored), [0x3c, 0x9c, 0xaa]);
}

#[test]
fn the_menus_top_line_names_the_version_in_the_apps_language() {
    assert_eq!(
        line_label("de", "0.12.0"),
        "Neue Version 0.12.0: Was ist neu? …"
    );
    assert_eq!(
        line_label("en", "0.12.0"),
        "New Version 0.12.0: What's New? …"
    );
    // A language the app doesn't speak: English.
    assert_eq!(
        line_label("xx", "0.12.0"),
        "New Version 0.12.0: What's New? …"
    );
}

/// Writes the pictures of every icon with and without the dot as raw RGBA
/// to the folder `DANYWHERE_TRAY_DOT_PICTURES` names, for a person to look
/// at (`cargo test -p danywhere --lib tray::update -- --ignored`).
#[test]
#[ignore = "writes pictures for a person to look at"]
fn write_the_pictures() {
    let Some(folder) = std::env::var_os("DANYWHERE_TRAY_DOT_PICTURES") else {
        return;
    };
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    for (theme, path) in every_icon() {
        let plain = icon(path);
        let name = Path::new(path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        std::fs::write(folder.join(format!("{name}.rgba")), plain.rgba()).unwrap();
        std::fs::write(
            folder.join(format!("{name}+dot.rgba")),
            with_dot(&plain, &theme).rgba(),
        )
        .unwrap();
    }
}
