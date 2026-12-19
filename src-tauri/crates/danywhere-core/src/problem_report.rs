//! "Report a problem" on the page About: what the report fills in for the
//! person, as lines they see word for word before anything leaves the app,
//! and the address of GitHub's issue form that carries those lines, each in
//! its own field (`.github/ISSUE_TEMPLATE/bug_report.yml`).
//!
//! The app hands over what it knows as [`Facts`], raw where a value could
//! say something about the person (the selected model's id, a server's name,
//! a notice's detail, the desktop's variable); this module alone decides
//! what of it goes into a line, so no line ever holds a dictation's text, a
//! window's title, a path, a host or computer name, an address, a key, a
//! profile's or a prompt's name or a notice's `detail`. A model file of the
//! person's own is only "own file" and its family; somebody else's server
//! only "another server". Every value is cut to [`VALUE_LIMIT`] characters
//! of a small set, so the address stays below [`ADDRESS_LIMIT`].
//!
//! The lines are English on every system, since the report is read on
//! GitHub; the window names each line in the person's language beside it.
//! The text the preview shows, the text "Copy" puts on the clipboard and the
//! address's fields are made of the same lines ([`ProblemReport`]).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::app_profiles::SeenFrom;
use crate::dictation_place::DictationPlace;
use crate::notices::{Notice, WindowFault};

/// Whose settings the report's model and place are read from: the person
/// opens the report in DanyWhere's own window, but the problem is about the
/// dictations into the application they worked in, whose profile may have a
/// model of its own.
pub const SEEN_FROM: SeenFrom = SeenFrom::Tray;

/// GitHub's page for a new issue of DanyWhere's repository.
pub const NEW_ISSUE: &str = "https://github.com/yaccob/DanyWhere/issues/new";

/// The issue form the address fills (`.github/ISSUE_TEMPLATE/`).
pub const FORM_FILE: &str = "bug_report.yml";

/// The longest address the report may have: GitHub and browsers refuse far
/// longer ones (about 8 KB), and this leaves room to spare.
pub const ADDRESS_LIMIT: usize = 2000;

/// The most characters a line's value has.
pub const VALUE_LIMIT: usize = 80;

/// One line of the report, by the field of the issue form it fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ReportField {
    Version,
    System,
    Installed,
    SpeechModel,
    TranscribedBy,
    Gpu,
    LastNotice,
    Accessibility,
    Display,
}

impl ReportField {
    /// Every field, in the order of the report and of the form.
    pub const ALL: [ReportField; 9] = [
        ReportField::Version,
        ReportField::System,
        ReportField::Installed,
        ReportField::SpeechModel,
        ReportField::TranscribedBy,
        ReportField::Gpu,
        ReportField::LastNotice,
        ReportField::Accessibility,
        ReportField::Display,
    ];

    /// The id of the form's field, also the address's parameter.
    pub fn id(self) -> &'static str {
        match self {
            ReportField::Version => "version",
            ReportField::System => "system",
            ReportField::Installed => "installed",
            ReportField::SpeechModel => "speech_model",
            ReportField::TranscribedBy => "transcribed_by",
            ReportField::Gpu => "gpu",
            ReportField::LastNotice => "last_notice",
            ReportField::Accessibility => "accessibility",
            ReportField::Display => "display",
        }
    }

    /// The line's name in the report, in English.
    pub fn label(self) -> &'static str {
        match self {
            ReportField::Version => "Version",
            ReportField::System => "System",
            ReportField::Installed => "Installed as",
            ReportField::SpeechModel => "Speech model",
            ReportField::TranscribedBy => "Transcribed by",
            ReportField::Gpu => "GPU",
            ReportField::LastNotice => "Last notice",
            ReportField::Accessibility => "Accessibility",
            ReportField::Display => "Display",
        }
    }

    /// Whether the line is in the report before the person chooses: every
    /// one but the GPU's name, which is shown and taken out at first.
    pub fn in_at_first(self) -> bool {
        self != ReportField::Gpu
    }
}

/// The operating system the app runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    MacOs,
    Windows,
    Linux,
    Other,
}

/// How the app was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    /// The macOS app (Tauri names every macOS build so).
    MacApp,
    /// The MSI installer (Windows).
    Msi,
    /// The setup program, NSIS (Windows).
    Nsis,
    /// The portable version (Windows).
    Portable,
    AppImage,
    Deb,
    Rpm,
    /// The Nix package (`DANYWHERE_DISABLE_UPDATER`).
    Nix,
    /// No package says so: built from source, the AUR, or another package.
    Unknown,
}

/// The selected speech model, as the app knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedModel {
    /// Its id; empty while none is chosen. A file of the person's own has an
    /// id made of its file name, which never goes into the report.
    pub id: String,
    /// Whether it is a file the person put there (`ModelInfo::is_custom`).
    pub own_file: bool,
    /// Whether its files are on this computer.
    pub files_here: bool,
    /// The architecture its file's header names, for a file not in the
    /// catalog.
    pub architecture: Option<String>,
    /// For a file not in the catalog: the catalog's id of the model it is
    /// another quantization of, by its name or its header. Said only of a
    /// file of Hugging Face's cache, never of the person's own.
    pub quantization_of: Option<String>,
}

/// What the loaded speech model runs on in this computer's helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RanOn {
    Gpu,
    Cpu,
}

/// What dictations on this computer run on, by the backends the
/// transcription manager names (`sharplight-<provider>`): the one the model
/// is loaded on `now`, else the one the helper held a model on `last`, since
/// the model is let go after a while without use. The CPU where the helper
/// fell back to it after a GPU that failed or while the GPU is prepared, a
/// GPU for any other provider. `None` where the helper never held a model
/// since the start.
pub fn ran_on_of(now: Option<&str>, last: Option<&str>) -> Option<RanOn> {
    let of = |backend: Option<&str>| match backend?.strip_prefix("sharplight-")? {
        "" => None,
        "cpu" => Some(RanOn::Cpu),
        _ => Some(RanOn::Gpu),
    };
    of(now).or_else(|| of(last))
}

/// Whether DanyWhere's Accessibility permission is there (macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accessibility {
    Granted,
    NotGranted,
    /// The person chose "Continue without Accessibility".
    ContinuedWithout,
}

/// The display server of a Linux session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    X11,
    Wayland,
    Unknown,
}

/// What the app knows when the person opens the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The app's version (`CARGO_PKG_VERSION`).
    pub version: String,
    /// The commit it was built from (`build_info::COMMIT`).
    pub commit: String,
    pub os: Os,
    /// The system's version as it reports it: macOS `15.6`, Windows the
    /// kernel's `10.0.22631`, Linux the distribution's `24.04`.
    pub os_version: String,
    /// Linux: the distribution's id (`ID` of os-release, `ubuntu`).
    pub distribution: Option<String>,
    /// The processor's architecture (`std::env::consts::ARCH`).
    pub arch: String,
    pub installed: Installed,
    /// `None` while no speech model is chosen.
    pub model: Option<SelectedModel>,
    /// Where a dictation with the selected model is transcribed now; `None`
    /// while that isn't known yet.
    pub place: Option<DictationPlace>,
    /// What dictations on this computer ran on: the loaded model's device,
    /// else the one the helper held a model on last ([`ran_on_of`]); `None`
    /// where that isn't known (the helper held none since the start).
    pub ran_on: Option<RanOn>,
    /// The name of the GPU the helper lists first, as its driver says it.
    pub gpu_name: Option<String>,
    /// The notice the problem is most likely about
    /// (`notices::for_report`): its code and source.
    pub last_notice: Option<Notice>,
    /// The fault only the window saw whose message asked for the report
    /// (`notices::window_fault_asked`), named in the place of
    /// `last_notice`.
    pub window_fault: Option<WindowFault>,
    /// macOS only.
    pub accessibility: Option<Accessibility>,
    /// Linux only: the session's display server and `XDG_CURRENT_DESKTOP`.
    pub display: Option<(Session, Option<String>)>,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ReportLine {
    pub field: ReportField,
    /// Its value, in English, exactly as it goes out.
    pub value: String,
    /// Whether it is in the report before the person chooses.
    pub included: bool,
    /// The line as the text has it, `Label: value`: what the preview shows
    /// and "Copy" puts on the clipboard.
    pub text: String,
    /// The line as the address has it, `id=value` with the value encoded.
    pub query: String,
}

/// The report as the window shows it and as it goes out. The window takes
/// lines out and joins what is left, the lines' `text` with a line break
/// and their `query` after [`ProblemReport::form_address`] each with `&`
/// (`src/components/settings/about/reportText.ts`), so what it shows is
/// what goes out at every moment and no line comes back by an answer that
/// came late.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ProblemReport {
    /// Every line there is, in the form's order.
    pub lines: Vec<ReportLine>,
    /// The issue form's address without a line.
    pub form_address: String,
}

/// The lines of `facts`, each with whether it is in at first. Which lines
/// there are depends on the system: Accessibility only on macOS, the display
/// only on Linux, the GPU only where the helper names one.
pub fn lines(facts: &Facts) -> Vec<ReportLine> {
    ReportField::ALL
        .into_iter()
        .filter_map(|field| {
            value_of(facts, field).map(|value| {
                let value = cut(&value);
                ReportLine {
                    field,
                    text: format!("{}: {value}", field.label()),
                    query: format!("{}={}", field.id(), encoded(&value)),
                    value,
                    included: field.in_at_first(),
                }
            })
        })
        .collect()
}

/// The report of `facts`, gathered once when the person opens it.
pub fn report(facts: &Facts) -> ProblemReport {
    ProblemReport {
        lines: lines(facts),
        form_address: format!("{NEW_ISSUE}?template={}", encoded(FORM_FILE)),
    }
}

/// The value of `field` for `facts`; `None` where the line doesn't exist.
fn value_of(facts: &Facts, field: ReportField) -> Option<String> {
    match field {
        ReportField::Version => Some(version_of(facts)),
        ReportField::System => Some(system_of(facts)),
        ReportField::Installed => Some(installed_of(facts.installed).to_string()),
        ReportField::SpeechModel => Some(model_of(facts.model.as_ref())),
        ReportField::TranscribedBy => Some(place_of(facts.place.as_ref(), facts.ran_on)),
        ReportField::Gpu => facts
            .gpu_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .map(gpu_name_of),
        ReportField::LastNotice => Some(match facts.window_fault {
            Some(fault) => format!("{fault:?} (window)"),
            None => notice_of(facts.last_notice.as_ref()),
        }),
        ReportField::Accessibility => (facts.os == Os::MacOs)
            .then_some(facts.accessibility)
            .flatten()
            .map(|state| accessibility_of(state).to_string()),
        ReportField::Display => (facts.os == Os::Linux)
            .then_some(facts.display.as_ref())
            .flatten()
            .map(|(session, desktop)| display_of(*session, desktop.as_deref())),
    }
}

/// The first word of `value` where all of it is of `keep` and it has at
/// most `longest` characters; else nothing. A value that holds anything else
/// is dropped whole rather than cleaned, so no part of a name or a path
/// slips through.
fn word_of(value: &str, keep: impl Fn(char) -> bool, longest: usize) -> Option<&str> {
    let word = value.split_whitespace().next()?;
    (word.chars().count() <= longest && word.chars().all(keep)).then_some(word)
}

fn version_of(facts: &Facts) -> String {
    let version = word_of(
        &facts.version,
        |c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'),
        32,
    )
    .filter(|version| is_release(version))
    .unwrap_or("unknown");
    let commit = word_of(&facts.commit, |c| c.is_ascii_hexdigit(), 40)
        .filter(|commit| commit.len() >= 7)
        .map_or("unknown", |commit| &commit[..commit.len().min(12)]);
    format!("{version} (commit {commit})")
}

/// Whether `version` has a release's form: three numbers, then perhaps
/// `-alpha`, `-beta`, `-rc` or `-dev` with numbers, then perhaps `+` and a
/// commit. Anything else is a build's own word, never said.
fn is_release(version: &str) -> bool {
    let (version, build) = match version.split_once('+') {
        Some((version, build)) => (version, Some(build)),
        None => (version, None),
    };
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let numbers = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    let core_ok = core.split('.').count() == 3 && core.split('.').all(numbers);
    let pre_ok = pre.is_none_or(|pre| {
        let mut parts = pre.split('.');
        matches!(parts.next(), Some("alpha" | "beta" | "rc" | "dev")) && parts.all(numbers)
    });
    let build_ok =
        build.is_none_or(|build| !build.is_empty() && build.chars().all(|c| c.is_ascii_hexdigit()));
    core_ok && pre_ok && build_ok
}

fn system_of(facts: &Facts) -> String {
    let os_version = word_of(&facts.os_version, |c| c.is_ascii_digit() || c == '.', 20);
    let system = match facts.os {
        Os::MacOs => match os_version {
            Some(version) => format!("macOS {version}"),
            None => "macOS".to_string(),
        },
        Os::Windows => windows_of(os_version),
        Os::Linux => {
            let distribution = facts
                .distribution
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(|id| {
                    DISTRIBUTIONS
                        .iter()
                        .copied()
                        .find(|known| id.eq_ignore_ascii_case(known))
                        .unwrap_or("another distribution")
                });
            let named: Vec<&str> = [distribution, os_version].into_iter().flatten().collect();
            if named.is_empty() {
                "Linux".to_string()
            } else {
                format!("Linux ({})", named.join(" "))
            }
        }
        Os::Other => "another system".to_string(),
    };
    let arch = match facts.arch.trim() {
        "" => "architecture not known",
        arch => ARCHITECTURES
            .iter()
            .copied()
            .find(|known| *known == arch)
            .unwrap_or("another architecture"),
    };
    format!("{system}, {arch}")
}

/// The distributions the report names, by the `ID` of their os-release.
/// Any other is "another distribution": a company's or a person's own
/// image may carry its name there.
const DISTRIBUTIONS: &[&str] = &[
    "almalinux",
    "alpine",
    "amzn",
    "arch",
    "artix",
    "bazzite",
    "cachyos",
    "centos",
    "debian",
    "deepin",
    "elementary",
    "endeavouros",
    "fedora",
    "garuda",
    "gentoo",
    "kali",
    "linuxmint",
    "mageia",
    "manjaro",
    "mx",
    "neon",
    "nixos",
    "nobara",
    "ol",
    "opensuse",
    "opensuse-leap",
    "opensuse-tumbleweed",
    "openmandriva",
    "pop",
    "pureos",
    "raspbian",
    "rhel",
    "rocky",
    "sles",
    "slackware",
    "solus",
    "steamos",
    "tuxedo",
    "ubuntu",
    "void",
    "zorin",
];

/// The processor architectures the report names (`std::env::consts::ARCH`
/// of the builds there are and might be).
const ARCHITECTURES: &[&str] = &[
    "x86_64",
    "aarch64",
    "x86",
    "arm",
    "riscv64",
    "loongarch64",
    "powerpc64",
    "s390x",
];

/// Windows by the kernel's version it reports: Windows 11 still says
/// `10.0`, and only its build, 22000 and above, tells it apart.
fn windows_of(version: Option<&str>) -> String {
    let parts: Vec<&str> = version
        .unwrap_or_default()
        .split('.')
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        [] => "Windows".to_string(),
        [major, minor, build, ..] => {
            let name = match (*major, build.parse::<u32>()) {
                ("10", Ok(number)) if number >= 22000 => "11".to_string(),
                ("10", _) => "10".to_string(),
                _ => format!("{major}.{minor}"),
            };
            format!("Windows {name} (build {build})")
        }
        [major, rest @ ..] => {
            let mut name = (*major).to_string();
            for part in rest {
                name.push('.');
                name.push_str(part);
            }
            format!("Windows {name}")
        }
    }
}

fn installed_of(installed: Installed) -> &'static str {
    match installed {
        Installed::MacApp => "macOS app",
        Installed::Msi => "MSI installer",
        Installed::Nsis => "setup program (NSIS)",
        Installed::Portable => "portable version",
        Installed::AppImage => "AppImage",
        Installed::Deb => "deb package",
        Installed::Rpm => "rpm package",
        Installed::Nix => "Nix package",
        Installed::Unknown => "not known (built from source or another package)",
    }
}

/// The model by the catalog's name. A file of the person's own only as such
/// and its family, since its id and name come from its file's name and its
/// header may name a catalog model it was made from (a fine-tune, a file
/// renamed). A file of Hugging Face's cache by the catalog model it is
/// another quantization of, else its family. An id the catalog doesn't know,
/// without a file here (an own file deleted, a model a server holds under a
/// name of its own), is named by neither.
fn model_of(model: Option<&SelectedModel>) -> String {
    let Some(model) = model.filter(|model| !model.id.is_empty()) else {
        return "none chosen".to_string();
    };
    let catalog = (!model.own_file)
        .then(|| crate::catalog::descriptor_of(&model.id))
        .flatten();
    if let Some(descriptor) = catalog {
        return descriptor.name;
    }
    if !model.files_here {
        return "not in the catalog, no file on this computer".to_string();
    }
    let quantized = (!model.own_file)
        .then_some(model.quantization_of.as_deref())
        .flatten()
        .and_then(|id| {
            crate::catalog::app_model_id(id)
                .and_then(crate::catalog::descriptor_of)
                .or_else(|| crate::catalog::descriptor_of(id))
        });
    if let Some(descriptor) = quantized {
        return format!("another quantization of {}", descriptor.name);
    }
    let kind = if model.own_file {
        "own file"
    } else {
        "Hugging Face file"
    };
    let family = model
        .architecture
        .as_deref()
        .filter(|architecture| crate::model_spec::KNOWN_ARCHES.contains(architecture));
    match family {
        Some(family) => format!("{kind} ({family} family)"),
        None => format!("{kind} (family not known)"),
    }
}

/// Where a dictation is transcribed now, by kind only: never a server's
/// name or a model's. Every value fits [`VALUE_LIMIT`] as it is, with the
/// longest reason too, so none is cut.
fn place_of(place: Option<&DictationPlace>, ran_on: Option<RanOn>) -> String {
    let here = match ran_on {
        Some(RanOn::Gpu) => "this computer, on the GPU",
        Some(RanOn::Cpu) => "this computer, on the CPU",
        None => "this computer, GPU or CPU not known",
    };
    match place {
        None => "not known yet".to_string(),
        Some(DictationPlace::DanywhereServer) => "DanyWhere's service".to_string(),
        Some(DictationPlace::Server { .. }) => "another server".to_string(),
        Some(DictationPlace::Local { .. }) => here.to_string(),
        Some(DictationPlace::LocalServerDown { reason, .. }) => {
            format!("{here}, server can't ({})", reason.id())
        }
        Some(DictationPlace::WaitsInHistory { reason }) => format!(
            "nobody now, the recordings wait in History ({})",
            reason.id()
        ),
        Some(DictationPlace::NoServerNoFiles { .. }) => {
            "nobody now, the model's files aren't here".to_string()
        }
        Some(DictationPlace::ServerDoesNotOfferNoFiles { .. }) => {
            "nobody now, the model's files aren't here and the server doesn't offer it".to_string()
        }
        Some(DictationPlace::NoServerDoesNotRunHere { .. }) => {
            "nobody now, speech models don't run on this computer".to_string()
        }
    }
}

/// The GPU's name as its driver says it, where it begins with a maker's
/// name and holds letters, digits and a few marks only; else "another
/// GPU", so no part of a path, an address or a mail goes out.
fn gpu_name_of(name: &str) -> String {
    let name: String = name.chars().filter(|c| !matches!(c, '®' | '™')).collect();
    let words: Vec<&str> = name.split_whitespace().collect();
    let maker: String = words
        .first()
        .map(|word| {
            word.chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    let marks_ok = words.iter().all(|word| {
        word.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '(' | ')' | '-' | '_' | '.' | ',' | '+')
        })
    });
    if marks_ok && GPU_MAKERS.contains(&maker.as_str()) {
        words.join(" ")
    } else {
        "another GPU".to_string()
    }
}

/// The first word of a GPU's name the report says it after, lower case,
/// its letters and digits up to the first other mark (`Intel(R)` is
/// `intel`, `V3D` is `v3d`): a maker's name, or a line's where the driver
/// names the line alone (`Quadro`, `Tesla`), or the Raspberry Pi's `V3D`.
const GPU_MAKERS: &[&str] = &[
    "adreno",
    "amd",
    "apple",
    "arm",
    "ati",
    "geforce",
    "imagination",
    "intel",
    "lavapipe",
    "llvmpipe",
    "mali",
    "matrox",
    "mesa",
    "microsoft",
    "moore",
    "nvidia",
    "powervr",
    "quadro",
    "qualcomm",
    "radeon",
    "samsung",
    "snapdragon",
    "tesla",
    "v3d",
    "virgl",
    "virtio",
    "vmware",
];

/// The notice's code and source by their names in the code; its detail,
/// raw text that may hold a path or an address, never.
fn notice_of(notice: Option<&Notice>) -> String {
    let Some(notice) = notice else {
        return "none".to_string();
    };
    let name = |debug: String| -> String {
        let name: String = debug
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if name.is_empty() {
            "unknown".to_string()
        } else {
            name
        }
    };
    format!(
        "{} ({})",
        name(format!("{:?}", notice.code)),
        name(format!("{:?}", notice.source))
    )
}

fn accessibility_of(state: Accessibility) -> &'static str {
    match state {
        Accessibility::Granted => "granted",
        Accessibility::NotGranted => "not granted",
        Accessibility::ContinuedWithout => "continuing without Accessibility",
    }
}

/// The desktops the report names, as `XDG_CURRENT_DESKTOP` lists them
/// (compared without case) and as the report names them. Any other is
/// "another desktop": the variable is anybody's to set.
const DESKTOPS: &[(&str, &str)] = &[
    ("gnome", "GNOME"),
    ("gnome-flashback", "GNOME Flashback"),
    ("gnome-classic", "GNOME Classic"),
    ("kde", "KDE"),
    ("xfce", "XFCE"),
    ("x-cinnamon", "Cinnamon"),
    ("cinnamon", "Cinnamon"),
    ("mate", "MATE"),
    ("lxqt", "LXQt"),
    ("lxde", "LXDE"),
    ("budgie", "Budgie"),
    ("pantheon", "Pantheon"),
    ("unity", "Unity"),
    ("deepin", "Deepin"),
    ("cosmic", "COSMIC"),
    ("enlightenment", "Enlightenment"),
    ("lomiri", "Lomiri"),
    ("phosh", "Phosh"),
    ("sway", "sway"),
    ("hyprland", "Hyprland"),
    ("niri", "niri"),
    ("river", "river"),
    ("i3", "i3"),
    ("wayfire", "Wayfire"),
    ("labwc", "labwc"),
];

fn display_of(session: Session, desktop: Option<&str>) -> String {
    let session = match session {
        Session::X11 => "X11",
        Session::Wayland => "Wayland",
        Session::Unknown => "not known",
    };
    let desktop = match desktop.map(str::trim).filter(|desktop| !desktop.is_empty()) {
        None => "desktop not known",
        Some(desktop) => desktop
            .split(':')
            .find_map(|entry| {
                DESKTOPS
                    .iter()
                    .find(|(known, _)| entry.trim().eq_ignore_ascii_case(known))
                    .map(|(_, name)| *name)
            })
            .unwrap_or("another desktop"),
    };
    format!("{session}, {desktop}")
}

/// `value` cut to [`VALUE_LIMIT`] characters.
fn cut(value: &str) -> String {
    value
        .chars()
        .take(VALUE_LIMIT)
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// `value` for an address's query: every byte but the unreserved ones as
/// `%XX`, a space too (never `+`).
fn encoded(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests;
