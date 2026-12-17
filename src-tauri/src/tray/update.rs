//! DanyWhere: a new version in the tray while it waits, neither installed
//! nor skipped: the menu's top line, which opens what is new, and the dot
//! at the icon. It is drawn onto the icon the tray chose,
//! whatever that is (idle, recording, at work, with the warning's mark or
//! the padlock of a profile fixed by hand, in each theme), so no state can
//! be forgotten and no picture needs a second file: a disc at the top
//! right, in the app's accent colour, with a ring around it cut out of
//! the icon, so it stands apart where it lies on the symbol. On macOS the
//! icon is a template image, whose colour the menu bar chooses for light
//! and dark: there the dot is the shape the ring cuts out, in the
//! symbol's colour.

/// The accent of the light theme (`--light-color-logo-primary`), for the
/// dark symbols of a light taskbar and the coloured ones.
pub const ON_LIGHT: [u8; 3] = [0x3c, 0x9c, 0xaa];
/// The accent of the dark theme (`--dark-color-logo-primary`), for the
/// light symbols of a dark taskbar.
pub const ON_DARK: [u8; 3] = [0x5b, 0xb3, 0xc0];

/// The dot's radius, the ring's width and the space to the edge, as parts
/// of the icon's width.
const RADIUS: f32 = 0.16;
const RING: f32 = 0.06;
const EDGE: f32 = 0.02;

/// Where the dot lies on an icon `width` wide: its centre and radius, and
/// the outer radius of the ring.
pub fn place(width: u32) -> (f32, f32, f32, f32) {
    let w = width as f32;
    let radius = RADIUS * w;
    let centre = (w - EDGE * w - radius, EDGE * w + radius);
    (centre.0, centre.1, radius, radius + RING * w)
}

/// How much of the pixel at `(x, y)` lies inside the circle at `(cx, cy)`
/// of `radius`, sampled 4 × 4 times.
fn coverage(x: u32, y: u32, cx: f32, cy: f32, radius: f32) -> f32 {
    let mut inside = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let px = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
            let py = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
            if px * px + py * py <= radius * radius {
                inside += 1;
            }
        }
    }
    inside as f32 / 16.0
}

/// Draws the dot in `colour` onto `rgba`, an icon `width` × `height` in
/// RGBA with straight alpha.
pub fn draw(rgba: &mut [u8], width: u32, height: u32, colour: [u8; 3]) {
    let (cx, cy, radius, outer) = place(width);
    for y in 0..height {
        for x in 0..width {
            let ring = coverage(x, y, cx, cy, outer);
            if ring == 0.0 {
                continue;
            }
            let dot = coverage(x, y, cx, cy, radius);
            let at = ((y * width + x) * 4) as usize;
            let Some(pixel) = rgba.get_mut(at..at + 4) else {
                continue;
            };
            // The icon goes where the ring is, the dot lies over it.
            let below = pixel[3] as f32 / 255.0 * (1.0 - ring);
            let alpha = dot + below * (1.0 - dot);
            for channel in 0..3 {
                let mixed = if alpha > 0.0 {
                    (colour[channel] as f32 * dot + pixel[channel] as f32 * below * (1.0 - dot))
                        / alpha
                } else {
                    0.0
                };
                pixel[channel] = mixed.round().clamp(0.0, 255.0) as u8;
            }
            pixel[3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// The menu's top line for `version` in `locale`.
pub fn line_label(locale: &str, version: &str) -> String {
    danywhere_core::tray_i18n::get_tray_translations(Some(locale.to_string()))
        .update_line
        .replace("{{version}}", version)
}

/// The dot's colour on the icons of `theme`.
pub fn colour(theme: &super::AppTheme) -> [u8; 3] {
    match theme {
        super::AppTheme::Dark => ON_DARK,
        super::AppTheme::Light | super::AppTheme::Colored => ON_LIGHT,
    }
}

/// `icon` with the dot in the colour of `theme`.
pub fn with_dot(
    icon: &tauri::image::Image<'_>,
    theme: &super::AppTheme,
) -> tauri::image::Image<'static> {
    let mut rgba = icon.rgba().to_vec();
    draw(&mut rgba, icon.width(), icon.height(), colour(theme));
    tauri::image::Image::new_owned(rgba, icon.width(), icon.height())
}

#[cfg(test)]
mod tests;
