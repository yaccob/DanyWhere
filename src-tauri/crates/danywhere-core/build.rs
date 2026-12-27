//! Generates the strings of the tray, the notices and macOS's menu bar from
//! the frontend's locale files (`tray_i18n`), moved here with that module from
//! the app's build script; the list of the factory prompt's translations
//! (`factory_prompts`); and the languages' names in every app language (`languages`).

fn main() {
    generate_tray_translations();
    generate_factory_prompt_list();
    generate_language_names();
}

/// DanyWhere: `data/language-names.json`, which `scripts/language-names.ts`
/// writes, as `NAMES`: per app language one string, a line `code\tname`
/// for each language in the order of its collation (one string rather than
/// a slice of pairs keeps the program about a third as large).
fn generate_language_names() {
    use std::fs;
    use std::path::Path;

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let path = Path::new(&manifest_dir)
        .join("data")
        .join("language-names.json");
    println!("cargo:rerun-if-changed={}", path.display());
    let text = fs::read_to_string(&path).unwrap();
    let table: serde_json::Value = serde_json::from_str(&text).unwrap();
    let names = table["names"].as_object().unwrap();

    let mut out = String::from(
        "// Auto-generated from data/language-names.json - do not edit\n\n\
         pub(crate) static NAMES: &[(&str, &str)] = &[\n",
    );
    for (locale, pairs) in names {
        let mut lines = String::new();
        for pair in pairs.as_array().unwrap() {
            let code = pair[0].as_str().unwrap();
            let name = pair[1].as_str().unwrap();
            assert!(
                !format!("{code}{name}").contains(['\t', '\n']),
                "{locale} {code}: a tab or a line break in {name:?}"
            );
            lines.push_str(&format!("{code}\t{name}\n"));
        }
        out.push_str(&format!("    ({locale:?}, {lines:?}),\n"));
    }
    out.push_str("];\n");

    let out_dir = std::env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&out_dir).join("language_names.rs"), out).unwrap();
}

/// DanyWhere: every `data/factory-prompts/<code>.txt` compiled in as
/// `(code, text)`, ordered by code, so that a new language is only a file.
fn generate_factory_prompt_list() {
    use std::fs;
    use std::path::Path;

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let dir = Path::new(&manifest_dir)
        .join("data")
        .join("factory-prompts");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    files.sort();

    let mut out = String::from(
        "// Auto-generated from data/factory-prompts/*.txt - do not edit\n\n\
         pub static FILES: &[(&str, &str)] = &[\n",
    );
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let code = path.file_stem().unwrap().to_str().unwrap();
        out.push_str(&format!(
            "    ({code:?}, include_str!({:?})),\n",
            path.display().to_string()
        ));
    }
    out.push_str("];\n");

    let out_dir = std::env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&out_dir).join("factory_prompt_files.rs"), out).unwrap();
}

/// Generate tray menu translations from frontend locale files.
///
/// Source of truth: src/i18n/locales/*/translation.json
/// The English "tray" section defines the struct fields, plus every
/// `errors.*Title` for notice titles and the words of
/// `settings.endKeys.factoryNames` for the factory end shortcuts' names
/// (`factory_end_name_*`), the keys' names (`key_name_*`), the overlay's
/// "Insert" (`insert_now`) and the words of macOS's menu bar (`menu_bar_*`).
fn generate_tray_translations() {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let locales_dir = Path::new("../../../src/i18n/locales");

    println!("cargo:rerun-if-changed=../../../src/i18n/locales");

    // Collect all locale translations
    let mut translations: BTreeMap<String, serde_json::Value> = BTreeMap::new();

    for entry in fs::read_dir(locales_dir).unwrap().flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        let lang = path.file_name().unwrap().to_str().unwrap().to_string();
        let json_path = path.join("translation.json");

        println!("cargo:rerun-if-changed={}", json_path.display());

        let content = fs::read_to_string(&json_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();

        if let Some(mut tray) = parsed.get("tray").cloned() {
            let titles = parsed
                .get("errors")
                .and_then(|errors| errors.as_object())
                .into_iter()
                .flatten()
                .filter(|(key, _)| key.ends_with("Title"));
            for (key, title) in titles {
                tray[key] = title.clone();
            }
            // DanyWhere: the words of the factory end shortcuts' names
            // (`end_keys::FactoryEndNames`), as `factory_end_name_*`.
            let factory_names = parsed
                .pointer("/settings/endKeys/factoryNames")
                .and_then(|names| names.as_object())
                .into_iter()
                .flatten();
            for (key, word) in factory_names {
                tray[prefixed("factoryEndName", key)] = word.clone();
            }
            // DanyWhere: "Insert" while a language model's answer is waited
            // for (`insert_now`), in the word of the overlay's button.
            if let Some(word) = parsed.pointer("/overlay/keyLock/insert") {
                tray["insertNow"] = word.clone();
            }
            // The words among the keys' names (`key_combo::mac_names`), as
            // `key_name_*`.
            let key_names = parsed
                .get("keyNames")
                .and_then(|names| names.as_object())
                .into_iter()
                .flatten();
            for (key, word) in key_names {
                tray[prefixed("keyName", key)] = word.clone();
            }
            // macOS's menu bar (`menu_bar`), as `menu_bar_*`: its own words,
            // and the names its entries share with the window's pages.
            let own = parsed
                .get("menuBar")
                .and_then(|words| words.as_object())
                .into_iter()
                .flatten()
                .map(|(key, word)| (key.as_str(), Some(word)));
            let shared = [
                ("history", "/sidebar/history"),
                ("settings", "/sidebar/areas/settings"),
                ("manual", "/sidebar/manual"),
                ("editor", "/editor/name"),
                ("reportProblem", "/settings/about/problemReport/button"),
            ]
            .map(|(key, at)| (key, parsed.pointer(at)));
            for (key, word) in own.chain(shared) {
                if let Some(word) = word {
                    tray[prefixed("menuBar", key)] = word.clone();
                }
            }
            translations.insert(lang, tray);
        }
    }

    // English defines the schema
    let english = translations.get("en").unwrap().as_object().unwrap();
    let fields: Vec<_> = english
        .keys()
        .map(|k| (camel_to_snake(k), k.clone()))
        .collect();

    // Generate code
    let mut out = String::from(
        "// Auto-generated from src/i18n/locales/*/translation.json - do not edit\n\n",
    );

    // Struct
    out.push_str("#[derive(Debug, Clone)]\npub struct TrayStrings {\n");
    for (rust_field, _) in &fields {
        out.push_str(&format!("    pub {rust_field}: String,\n"));
    }
    out.push_str("}\n\n");

    // Static map
    out.push_str(
        "pub static TRANSLATIONS: Lazy<HashMap<&'static str, TrayStrings>> = Lazy::new(|| {\n",
    );
    out.push_str("    let mut m = HashMap::new();\n");

    for (lang, tray) in &translations {
        out.push_str(&format!("    m.insert(\"{lang}\", TrayStrings {{\n"));
        for (rust_field, json_key) in &fields {
            let val = tray.get(json_key).and_then(|v| v.as_str()).unwrap_or("");
            out.push_str(&format!(
                "        {rust_field}: \"{}\".to_string(),\n",
                escape_string(val)
            ));
        }
        out.push_str("    });\n");
    }

    out.push_str("    m\n});\n");

    fs::write(Path::new(&out_dir).join("tray_translations.rs"), out).unwrap();

    println!(
        "cargo:warning=Generated tray translations: {} languages, {} fields",
        translations.len(),
        fields.len()
    );
}

/// `key` in camel case behind `prefix`.
fn prefixed(prefix: &str, key: &str) -> String {
    let mut rest = key.chars();
    let first = rest.next().map(|c| c.to_ascii_uppercase());
    format!(
        "{prefix}{}{}",
        first.map(String::from).unwrap_or_default(),
        rest.as_str()
    )
}

fn camel_to_snake(s: &str) -> String {
    s.chars()
        .enumerate()
        .fold(String::new(), |mut acc, (i, c)| {
            if c.is_uppercase() && i > 0 {
                acc.push('_');
            }
            acc.push(c.to_lowercase().next().unwrap());
            acc
        })
}

fn escape_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}
