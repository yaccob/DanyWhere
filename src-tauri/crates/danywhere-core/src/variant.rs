//! DanyWhere: tells the local test builds (Dev, NoAX) from the release at a
//! glance (user, 2026-11-15). The build gives each test build its own product
//! name ("DanyWhere Dev", "DanyWhere NoAX"); the release's product name is
//! "DanyWhere", so its window keeps that title.

/// The main window's title for an app with this product name.
pub fn main_window_title(product_name: &str) -> String {
    product_name.to_string()
}

/// The title of a window beside the main one, `shows` being what it shows
/// (the settings, the manual) in the app's language. macOS has
/// the app's name in its menu bar and the Dock, and lists a window by its
/// title below it, so a release's says no more; elsewhere the title is all a
/// taskbar or a window switcher shows, where Windows has a "Settings" of its
/// own.
pub fn titled_after(product_name: &str, shows: &str, app_named_beside: bool) -> String {
    if app_named_beside && product_name == "DanyWhere" {
        shows.to_string()
    } else {
        format!("{shows} – {product_name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_beside_the_main_one_names_the_app_where_nothing_else_does() {
        assert_eq!(
            titled_after("DanyWhere", "Einstellungen", true),
            "Einstellungen"
        );
        assert_eq!(
            titled_after("DanyWhere", "Settings", false),
            "Settings – DanyWhere"
        );
        assert_eq!(
            titled_after("DanyWhere Dev", "Settings", true),
            "Settings – DanyWhere Dev"
        );
        assert_eq!(
            titled_after("DanyWhere", "Handbuch", false),
            "Handbuch – DanyWhere"
        );
    }

    #[test]
    fn the_release_window_is_titled_danywhere() {
        assert_eq!(main_window_title("DanyWhere"), "DanyWhere");
    }

    #[test]
    fn the_dev_window_names_its_build() {
        assert_eq!(main_window_title("DanyWhere Dev"), "DanyWhere Dev");
    }

    #[test]
    fn the_noax_window_names_its_build() {
        assert_eq!(main_window_title("DanyWhere NoAX"), "DanyWhere NoAX");
    }
}
