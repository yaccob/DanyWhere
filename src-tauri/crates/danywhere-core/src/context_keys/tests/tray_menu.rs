//! The numbers beside the tray's icon and the pieces its menu lists.

use super::*;

/// A piece of `role` from `app` as the collection keeps it.
fn kept(
    id: &str,
    text: &str,
    app: Option<&str>,
    role: Role,
) -> crate::context_collection::CollectedPiece {
    let json = serde_json::json!({
        "id": id,
        "text": text,
        "app_name": app,
        "taken_at_ms": 1_797_000_000_000_i64,
        "role": role,
    });
    serde_json::from_value(json).expect("a piece")
}

#[test]
fn the_tray_shows_both_numbers_beside_the_icon_or_in_the_tooltip_and_nothing_at_zero() {
    let strings = english();
    for platform in PLATFORMS {
        let empty = tray_count(&[], platform, &strings);
        assert_eq!(empty.title, None, "{platform:?}");
        assert_eq!(empty.tooltip, None, "{platform:?}");
        assert_eq!(empty.text.line, "Text: no pieces");
        assert_eq!(empty.context.line, "Context: no pieces");
        assert!(empty.text.pieces.is_empty() && empty.context.pieces.is_empty());
        assert!(!empty.can_remove && !empty.text.can_clear && !empty.context.can_clear);
    }
    // (text pieces, context pieces) → title on macOS and Linux, tooltip on
    // Windows.
    for (text, context) in [(2, 3), (0, 1), (1, 0), (12, 100)] {
        let mut pieces = Vec::new();
        for n in 0..text {
            pieces.push(kept(&format!("t{n}"), "abcd", Some("Mail"), Role::Text));
        }
        for n in 0..context {
            pieces.push(kept(&format!("c{n}"), "xy", Some("Safari"), Role::Context));
        }
        for platform in [KeyPlatform::Macos, KeyPlatform::Linux] {
            let shown = tray_count(&pieces, platform, &strings);
            assert_eq!(shown.title, Some(format!("{text} · {context}")));
            assert_eq!(shown.tooltip, None);
        }
        let windows = tray_count(&pieces, KeyPlatform::Windows, &strings);
        assert_eq!(windows.title, None);
        assert_eq!(
            windows.tooltip,
            Some(format!("Text: {text} · Context: {context}"))
        );
        assert_eq!(
            windows.text.line,
            if text == 0 {
                "Text: no pieces".to_string()
            } else {
                format!("Text: {text} · {} characters", text * 4)
            }
        );
        assert_eq!(
            windows.context.line,
            if context == 0 {
                "Context: no pieces".to_string()
            } else {
                format!("Context: {context} · {} characters", context * 2)
            }
        );
        assert_eq!(windows.text.can_clear, text > 0);
        assert_eq!(windows.context.can_clear, context > 0);
        assert!(windows.can_remove);
    }
}

/// `kept` as disabled text (`context_collection::disabled`).
fn disabled(id: &str, text: &str, app: Option<&str>) -> crate::context_collection::CollectedPiece {
    let mut piece = kept(id, text, app, Role::Text);
    piece.disabled = true;
    piece
}

/// Disabled text stays in the menu, in words that say so, a screen
/// reader's too; the numbers beside the icon count only what goes along
/// with the next dictation, and nothing shows there where nothing goes.
#[test]
fn the_tray_names_disabled_text_in_words_and_counts_only_what_goes_along() {
    let strings = english();
    let pieces = [
        disabled("t1", "abcd", Some("Mail")),
        kept("c1", "xy", Some("Safari"), Role::Context),
    ];
    let mac = tray_count(&pieces, KeyPlatform::Macos, &strings);
    assert_eq!(mac.title.as_deref(), Some("0 · 1"));
    assert_eq!(mac.text.line, "Text pieces disabled: 1 · 4 characters");
    assert_eq!(mac.text.pieces.len(), 1);
    assert_eq!(mac.text.pieces[0].label, "Text piece disabled: Mail · abcd");
    assert!(mac.text.can_clear && mac.can_remove);
    let windows = tray_count(&pieces, KeyPlatform::Windows, &strings);
    assert_eq!(windows.tooltip.as_deref(), Some("Text: 0 · Context: 1"));
    // Disabled text alone: nothing beside the icon, the menu still has it.
    for platform in PLATFORMS {
        let alone = tray_count(&pieces[..1], platform, &strings);
        assert_eq!(alone.title, None, "{platform:?}");
        assert_eq!(alone.tooltip, None, "{platform:?}");
        assert_eq!(alone.text.pieces.len(), 1);
        assert!(alone.can_remove && alone.text.can_clear);
    }
    // Beside new text (taken by a dictation while new text came): the line
    // counts the new, each disabled piece says it is.
    let mixed = [
        disabled("t1", "abcd", Some("Mail")),
        kept("t2", "efg", Some("Notes"), Role::Text),
    ];
    let shown = tray_count(&mixed, KeyPlatform::Linux, &strings);
    assert_eq!(shown.title.as_deref(), Some("1 · 0"));
    assert_eq!(shown.text.line, "Text: 1 · 3 characters");
    assert_eq!(
        shown.text.pieces[0].label,
        "Text piece disabled: Mail · abcd"
    );
    assert_eq!(shown.text.pieces[1].label, "Text: Notes · efg");
    // In German.
    let german = crate::tray_i18n::get_tray_translations(Some("de".to_string()));
    let de = tray_count(&pieces, KeyPlatform::Macos, &german);
    assert_eq!(
        de.text.pieces[0].label,
        "Textbaustein deaktiviert: Mail · abcd"
    );
    assert_eq!(de.text.line, "Textbausteine deaktiviert: 1 · 4 Zeichen");
}

#[test]
fn the_menu_lists_each_collections_pieces_with_their_beginning_and_the_rest_on_the_page() {
    let strings = english();
    let mut pieces = vec![
        kept(
            "t1",
            "Sehr geehrte Frau Varga,\n\n  vielen Dank für Ihre Nachricht vom Montag.",
            Some("Mail"),
            Role::Text,
        ),
        kept("c1", "kurz", None, Role::Context),
        kept(
            "t2",
            "cargo test -p danywhere-core",
            Some("Terminal"),
            Role::Text,
        ),
    ];
    for n in 0..12 {
        pieces.push(kept(
            &format!("c{}", n + 2),
            "Glossar",
            Some("Notes"),
            Role::Context,
        ));
    }
    let shown = tray_count(&pieces, KeyPlatform::Macos, &strings);
    let labels = |role: &super::tray::TrayRole| {
        role.pieces
            .iter()
            .map(|piece| (piece.id.clone(), piece.label.clone(), piece.first))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(&shown.text),
        vec![
            (
                "t1".to_string(),
                "Text: Mail · Sehr geehrte Frau Varga, vielen…".to_string(),
                true
            ),
            (
                "t2".to_string(),
                "Text: Terminal · cargo test -p danywhere-core".to_string(),
                false
            ),
        ]
    );
    assert_eq!(shown.text.more, None);
    assert_eq!(shown.context.pieces.len(), super::tray::MENU_PIECES);
    // Each line names its collection, which a screen reader says first.
    assert_eq!(shown.context.pieces[0].label, "Context: Unknown app · kurz");
    assert!(shown.context.pieces[0].first);
    assert!(!shown.context.pieces[1].first);
    assert_eq!(shown.context.more.as_deref(), Some("3 more …"));
    assert_eq!(shown.context.line, "Context: 13 · 88 characters");
    // The Debug output holds no beginning of a text.
    let debug = format!("{shown:?}");
    assert!(
        !debug.contains("geehrte") && !debug.contains("cargo"),
        "{debug}"
    );
}

#[test]
fn a_beginning_is_one_line_cut_at_its_length_and_says_where_it_goes_on() {
    use super::tray::{beginning, BEGINNING_CHARS};
    assert_eq!(beginning("kurz"), "kurz");
    assert_eq!(beginning("  zwei\n\tZeilen \r\n"), "zwei Zeilen");
    let exact = "a".repeat(BEGINNING_CHARS);
    assert_eq!(beginning(&exact), exact);
    let longer = format!("{exact}b");
    assert_eq!(beginning(&longer), format!("{exact}…"));
    // Characters, not bytes: no letter is cut in two.
    let umlauts = "ü".repeat(BEGINNING_CHARS + 5);
    assert_eq!(
        beginning(&umlauts),
        format!("{}…", "ü".repeat(BEGINNING_CHARS))
    );
    // A cut after a space leaves no space before "…".
    let spaced = format!("{} rest", "w".repeat(BEGINNING_CHARS - 1));
    assert_eq!(
        beginning(&spaced),
        format!("{}…", "w".repeat(BEGINNING_CHARS - 1))
    );
}
