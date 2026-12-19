//! The lists of common words as files beside the program, the core's
//! `known_terms_choice::CommonWordsSource`: `<language>.txt` in the folder
//! `resources/common-words` of the program's resource folder, where every
//! package puts `src-tauri/resources/common-words/` (the app's bundle, which
//! takes `resources/**/*`; `danywhere-server` lies in that same resource
//! folder). They are FrequencyWords' lists under CC BY-SA 4.0, files of
//! their own and never compiled into a program (the user, 2026-12-19); the
//! README beside them says where they come from.

use std::path::{Path, PathBuf};

use danywhere_core::known_terms_choice::CommonWordsSource;

/// The lists in one folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    dir: PathBuf,
}

impl Folder {
    /// The lists in `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The lists where a package puts them below the program's resource
    /// folder `resources` (the app's `resource_dir`, the folder
    /// `danywhere-server` lies in): `<resources>/resources/common-words`.
    pub fn in_resources(resources: &Path) -> Self {
        Self::new(resources.join("resources").join("common-words"))
    }

    /// The folder read.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Folder {
    /// The folder as a log line names it: its own name, never the rest of
    /// the path (it may hold the account's name).
    fn named(&self) -> String {
        self.dir
            .file_name()
            .map_or_else(String::new, |folder| folder.to_string_lossy().to_string())
    }
}

impl CommonWordsSource for Folder {
    /// The `<language>.txt` files of the folder, sorted: a list leaves as
    /// its file alone, and a language comes with a file of its own.
    fn languages(&self) -> Result<Vec<String>, String> {
        let entries =
            std::fs::read_dir(&self.dir).map_err(|error| format!("{}: {error}", self.named()))?;
        let mut languages: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                let language = name.strip_suffix(".txt")?;
                (!language.is_empty()).then(|| language.to_string())
            })
            .collect();
        languages.sort();
        Ok(languages)
    }

    /// The file's text; else why not, naming the file by its folder's name
    /// and its own, never the rest of the path (it may hold the account's
    /// name).
    fn read(&self, language: &str) -> Result<String, String> {
        let file = format!("{language}.txt");
        let named = format!("{}/{file}", self.named());
        let bytes =
            std::fs::read(self.dir.join(&file)).map_err(|error| format!("{named}: {error}"))?;
        String::from_utf8(bytes).map_err(|_| format!("{named}: not UTF-8"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::known_terms_choice::{
        from_context_reading, SourceTreeWords, COMMON_WORD_LANGUAGES,
    };

    const PIECE: &str = "Die Freigabe kommt von Zorblatt aus dem Einkauf.";
    const HEARD: &str = "bitte ruf zorblad morgen an";

    /// `src-tauri/resources/common-words/`, which every package carries.
    fn source_tree() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/common-words")
    }

    #[test]
    fn the_lists_are_read_from_the_folder_handed_over() {
        let dir = tempfile::tempdir().expect("a folder");
        let lists = dir.path().join("common-words");
        std::fs::create_dir(&lists).expect("its folder");
        let folder = Folder::new(lists.clone());
        assert_eq!(
            from_context_reading(&folder, &[PIECE], &[HEARD], &[]),
            Vec::<String>::new(),
            "an empty folder: no list at all, so no name of the context goes"
        );
        std::fs::write(lists.join("en.txt"), "the\nand\n").expect("a list");
        assert_eq!(
            from_context_reading(&folder, &[PIECE], &[HEARD], &[]),
            vec!["Zorblatt".to_string()],
            "a list without it: the made-up word is a name"
        );
        std::fs::write(lists.join("de.txt"), "und\nZorblatt\nder\n").expect("a list");
        assert_eq!(folder.read("de"), Ok("und\nZorblatt\nder\n".to_string()));
        assert_eq!(
            from_context_reading(&folder, &[PIECE], &[HEARD], &[]),
            Vec::<String>::new(),
            "the folder's made-up word is common now and never goes as a name"
        );
    }

    #[test]
    fn a_missing_or_unreadable_list_names_its_file_and_no_more_of_the_path() {
        let dir = tempfile::tempdir().expect("a folder");
        let lists = dir.path().join("common-words");
        std::fs::create_dir(&lists).expect("its folder");
        std::fs::write(lists.join("en.txt"), [0xff, 0xfe, 0x00]).expect("a list");
        let folder = Folder::new(lists);
        let missing = folder.read("de").expect_err("no file");
        assert!(missing.starts_with("common-words/de.txt: "), "{missing}");
        assert_eq!(
            folder.read("en"),
            Err("common-words/en.txt: not UTF-8".to_string())
        );
        let parent = dir.path().to_string_lossy().to_string();
        assert!(!missing.contains(&parent), "{missing}");
    }

    #[test]
    fn a_folder_that_is_missing_is_named_and_no_more_of_the_path() {
        let dir = tempfile::tempdir().expect("a folder");
        let folder = Folder::new(dir.path().join("common-words"));
        let why = folder.languages().expect_err("no folder");
        assert!(why.starts_with("common-words: "), "{why}");
        let parent = dir.path().to_string_lossy().to_string();
        assert!(!why.contains(&parent), "{why}");
    }

    #[test]
    fn the_languages_are_the_lists_the_folder_holds() {
        let dir = tempfile::tempdir().expect("a folder");
        for name in ["en.txt", "de.txt", "README.md", ".txt"] {
            std::fs::write(dir.path().join(name), "the\n").expect("a file");
        }
        assert_eq!(
            Folder::new(dir.path().to_path_buf()).languages(),
            Ok(vec!["de".to_string(), "en".to_string()])
        );
    }

    #[test]
    fn a_package_s_folder_lies_in_its_resources() {
        let folder = Folder::in_resources(Path::new("app"));
        assert_eq!(
            folder.dir(),
            Path::new("app").join("resources").join("common-words")
        );
    }

    #[test]
    fn the_source_tree_s_folder_holds_every_list_as_tests_read_it() {
        let folder = Folder::new(source_tree());
        let mut languages = COMMON_WORD_LANGUAGES.map(str::to_string).to_vec();
        languages.sort();
        assert_eq!(folder.languages(), Ok(languages));
        for language in COMMON_WORD_LANGUAGES {
            assert_eq!(
                folder.read(language),
                SourceTreeWords.read(language),
                "{language}"
            );
        }
        assert!(source_tree().join("README.md").is_file());
    }
}
