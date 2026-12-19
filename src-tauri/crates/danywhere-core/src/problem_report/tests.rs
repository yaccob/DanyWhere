use super::*;
use crate::notices::{NoticeCode, NoticeSource};
use crate::server_dictation::ServerNeeded;

/// The id the app knows the catalog's Parakeet Unified English under.
fn catalog_model() -> String {
    crate::catalog::app_model_id("parakeet-unified-en-0.6b")
        .expect("the catalog has Parakeet Unified English")
        .to_string()
}

fn mac() -> Facts {
    Facts {
        version: "0.10.1".into(),
        commit: "4ad9ecab2c1d07e5f3b2a1c0d9e8f7a6b5c4d3e2".into(),
        os: Os::MacOs,
        os_version: "15.6".into(),
        distribution: None,
        arch: "aarch64".into(),
        installed: Installed::MacApp,
        model: Some(SelectedModel {
            id: catalog_model(),
            own_file: false,
            files_here: true,
            architecture: Some("parakeet".into()),
            quantization_of: None,
        }),
        place: Some(DictationPlace::Local {
            model: "Parakeet Unified English 0.6B".into(),
        }),
        ran_on: Some(RanOn::Gpu),
        gpu_name: Some("Apple M4 Pro".into()),
        last_notice: Some(Notice::new(
            NoticeCode::PasteFailed,
            NoticeSource::Dictation,
        )),
        window_fault: None,
        accessibility: Some(Accessibility::Granted),
        display: None,
    }
}

fn windows() -> Facts {
    Facts {
        os: Os::Windows,
        os_version: "10.0.22631".into(),
        arch: "x86_64".into(),
        installed: Installed::Nsis,
        gpu_name: Some("NVIDIA GeForce RTX 4070".into()),
        accessibility: None,
        ..mac()
    }
}

fn linux() -> Facts {
    Facts {
        os: Os::Linux,
        os_version: "24.04".into(),
        distribution: Some("ubuntu".into()),
        arch: "x86_64".into(),
        installed: Installed::AppImage,
        gpu_name: Some("AMD Radeon RX 7800 XT (RADV NAVI32)".into()),
        accessibility: None,
        display: Some((Session::Wayland, Some("ubuntu:GNOME".into()))),
        ..mac()
    }
}

fn value_of(report: &ProblemReport, field: ReportField) -> Option<String> {
    report
        .lines
        .iter()
        .find(|line| line.field == field)
        .map(|line| line.value.clone())
}

fn fields_of(report: &ProblemReport) -> Vec<ReportField> {
    report.lines.iter().map(|line| line.field).collect()
}

/// The address's query, decoded, in its order.
fn query_of(address: &str) -> Vec<(String, String)> {
    let parsed = url::Url::parse(address).expect("a valid address");
    parsed
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

/// The address's fields, without the form's name.
fn address_fields(address: &str) -> Vec<(String, String)> {
    query_of(address)
        .into_iter()
        .filter(|(key, _)| key != "template")
        .collect()
}

#[test]
fn on_macos_every_line_but_the_display_is_there() {
    let report = report(&mac());

    assert_eq!(
        fields_of(&report),
        vec![
            ReportField::Version,
            ReportField::System,
            ReportField::Installed,
            ReportField::SpeechModel,
            ReportField::TranscribedBy,
            ReportField::Gpu,
            ReportField::LastNotice,
            ReportField::Accessibility,
        ]
    );
    assert_eq!(
        value_of(&report, ReportField::Version).as_deref(),
        Some("0.10.1 (commit 4ad9ecab2c1d)")
    );
    assert_eq!(
        value_of(&report, ReportField::System).as_deref(),
        Some("macOS 15.6, aarch64")
    );
    assert_eq!(
        value_of(&report, ReportField::Installed).as_deref(),
        Some("macOS app")
    );
    assert_eq!(
        value_of(&report, ReportField::SpeechModel).as_deref(),
        Some("Parakeet Unified English 0.6B")
    );
    assert_eq!(
        value_of(&report, ReportField::TranscribedBy).as_deref(),
        Some("this computer, on the GPU")
    );
    assert_eq!(
        value_of(&report, ReportField::Gpu).as_deref(),
        Some("Apple M4 Pro")
    );
    assert_eq!(
        value_of(&report, ReportField::LastNotice).as_deref(),
        Some("PasteFailed (Dictation)")
    );
    assert_eq!(
        value_of(&report, ReportField::Accessibility).as_deref(),
        Some("granted")
    );
}

#[test]
fn on_macos_accessibility_says_each_of_its_states() {
    for (state, said) in [
        (Accessibility::Granted, "granted"),
        (Accessibility::NotGranted, "not granted"),
        (
            Accessibility::ContinuedWithout,
            "continuing without Accessibility",
        ),
    ] {
        let facts = Facts {
            accessibility: Some(state),
            ..mac()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::Accessibility).as_deref(),
            Some(said)
        );
    }
}

#[test]
fn on_windows_there_is_no_accessibility_and_no_display() {
    let report = report(&windows());

    assert_eq!(
        fields_of(&report),
        vec![
            ReportField::Version,
            ReportField::System,
            ReportField::Installed,
            ReportField::SpeechModel,
            ReportField::TranscribedBy,
            ReportField::Gpu,
            ReportField::LastNotice,
        ]
    );
    assert_eq!(
        value_of(&report, ReportField::System).as_deref(),
        Some("Windows 11 (build 22631), x86_64")
    );
    assert_eq!(
        value_of(&report, ReportField::Installed).as_deref(),
        Some("setup program (NSIS)")
    );
}

#[test]
fn windows_11_begins_at_build_22000() {
    for (version, said) in [
        ("10.0.19045", "Windows 10 (build 19045), x86_64"),
        ("10.0.21999", "Windows 10 (build 21999), x86_64"),
        ("10.0.22000", "Windows 11 (build 22000), x86_64"),
        ("10.0.26100", "Windows 11 (build 26100), x86_64"),
        ("6.3.9600", "Windows 6.3 (build 9600), x86_64"),
        ("", "Windows, x86_64"),
    ] {
        let facts = Facts {
            os_version: version.into(),
            ..windows()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::System).as_deref(),
            Some(said),
            "{version}"
        );
    }
}

#[test]
fn on_windows_each_package_is_named() {
    for (installed, said) in [
        (Installed::Msi, "MSI installer"),
        (Installed::Nsis, "setup program (NSIS)"),
        (Installed::Portable, "portable version"),
        (
            Installed::Unknown,
            "not known (built from source or another package)",
        ),
    ] {
        let facts = Facts {
            installed,
            ..windows()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::Installed).as_deref(),
            Some(said)
        );
    }
}

#[test]
fn on_linux_the_display_and_the_distribution_are_there_and_no_accessibility() {
    let report = report(&linux());

    assert_eq!(
        fields_of(&report),
        vec![
            ReportField::Version,
            ReportField::System,
            ReportField::Installed,
            ReportField::SpeechModel,
            ReportField::TranscribedBy,
            ReportField::Gpu,
            ReportField::LastNotice,
            ReportField::Display,
        ]
    );
    assert_eq!(
        value_of(&report, ReportField::System).as_deref(),
        Some("Linux (ubuntu 24.04), x86_64")
    );
    assert_eq!(
        value_of(&report, ReportField::Installed).as_deref(),
        Some("AppImage")
    );
    assert_eq!(
        value_of(&report, ReportField::Display).as_deref(),
        Some("Wayland, GNOME")
    );
}

#[test]
fn on_linux_each_package_and_session_is_named() {
    for (installed, said) in [
        (Installed::Deb, "deb package"),
        (Installed::Rpm, "rpm package"),
        (Installed::Nix, "Nix package"),
        (Installed::AppImage, "AppImage"),
    ] {
        let facts = Facts {
            installed,
            ..linux()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::Installed).as_deref(),
            Some(said)
        );
    }
    for (display, said) in [
        ((Session::X11, Some("KDE".to_string())), "X11, KDE"),
        (
            (Session::Wayland, Some("sway".to_string())),
            "Wayland, sway",
        ),
        ((Session::Wayland, None), "Wayland, desktop not known"),
        (
            (Session::Unknown, Some("XFCE".to_string())),
            "not known, XFCE",
        ),
        // A desktop the list doesn't know is never named: the variable is
        // anybody's to set.
        (
            (Session::X11, Some("Erikas-Own-WM".to_string())),
            "X11, another desktop",
        ),
        (
            (Session::Wayland, Some("X-Cinnamon".to_string())),
            "Wayland, Cinnamon",
        ),
    ] {
        let facts = Facts {
            display: Some(display.clone()),
            ..linux()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::Display).as_deref(),
            Some(said),
            "{display:?}"
        );
    }
}

#[test]
fn a_model_file_of_ones_own_is_only_own_file_and_its_family() {
    let own = |architecture: Option<&str>| Facts {
        model: Some(SelectedModel {
            id: "custom:erika-mustermann-whisper-finetune".into(),
            own_file: true,
            files_here: true,
            architecture: architecture.map(str::to_string),
            quantization_of: None,
        }),
        place: Some(DictationPlace::Local {
            model: "Erika Mustermann Whisper Finetune".into(),
        }),
        ..linux()
    };

    assert_eq!(
        value_of(&report(&own(Some("whisper"))), ReportField::SpeechModel).as_deref(),
        Some("own file (whisper family)")
    );
    assert_eq!(
        value_of(&report(&own(None)), ReportField::SpeechModel).as_deref(),
        Some("own file (family not known)")
    );
    // An architecture no speech model has is a header's word, not a family.
    assert_eq!(
        value_of(&report(&own(Some("erika"))), ReportField::SpeechModel).as_deref(),
        Some("own file (family not known)")
    );
}

#[test]
fn a_catalog_id_of_ones_own_file_is_still_an_own_file() {
    // The person's file in the models folder under a catalog model's id.
    let facts = Facts {
        model: Some(SelectedModel {
            id: catalog_model(),
            own_file: true,
            files_here: true,
            architecture: Some("parakeet".into()),
            quantization_of: None,
        }),
        ..mac()
    };
    assert_eq!(
        value_of(&report(&facts), ReportField::SpeechModel).as_deref(),
        Some("own file (parakeet family)")
    );
}

#[test]
fn without_a_model_or_with_one_not_on_this_computer_the_line_says_so() {
    let none = Facts {
        model: None,
        ..mac()
    };
    assert_eq!(
        value_of(&report(&none), ReportField::SpeechModel).as_deref(),
        Some("none chosen")
    );
    // A catalog model whose files aren't here (a server writes with it) is
    // named all the same: the catalog's name is nobody's.
    let catalogs = Facts {
        model: Some(SelectedModel {
            id: catalog_model(),
            own_file: false,
            files_here: false,
            architecture: None,
            quantization_of: None,
        }),
        ..mac()
    };
    assert_eq!(
        value_of(&report(&catalogs), ReportField::SpeechModel).as_deref(),
        Some("Parakeet Unified English 0.6B")
    );
    // An id the catalog doesn't know and no file for it: an own file that
    // was deleted, or a model a server holds under a name of its own.
    // Neither is a server's model only, and neither is named.
    let gone = Facts {
        model: Some(SelectedModel {
            id: "custom:erikas-secret-model".into(),
            own_file: true,
            files_here: false,
            architecture: None,
            quantization_of: None,
        }),
        ..mac()
    };
    assert_eq!(
        value_of(&report(&gone), ReportField::SpeechModel).as_deref(),
        Some("not in the catalog, no file on this computer")
    );
}

#[test]
fn an_own_file_is_never_named_after_a_catalog_model_whatever_its_header_says() {
    // A file of the person's own, renamed or fine-tuned, whose header names
    // a catalog model: only "own file" and its family, as decided.
    let facts = Facts {
        model: Some(SelectedModel {
            id: "custom:Erika-parakeet-q4".into(),
            own_file: true,
            files_here: true,
            architecture: Some("parakeet".into()),
            quantization_of: Some("parakeet-unified-en-0.6b".into()),
        }),
        ..mac()
    };
    assert_eq!(
        value_of(&report(&facts), ReportField::SpeechModel).as_deref(),
        Some("own file (parakeet family)")
    );
}

#[test]
fn a_file_of_hugging_faces_cache_says_which_catalog_model_it_quantizes() {
    // Not the person's own file: one of a model's repository in Hugging
    // Face's cache, in another quantization than the catalog's.
    let quantized = Facts {
        model: Some(SelectedModel {
            id: "hf:nvidia-parakeet-q4".into(),
            own_file: false,
            files_here: true,
            architecture: Some("parakeet".into()),
            quantization_of: Some("parakeet-unified-en-0.6b".into()),
        }),
        ..mac()
    };
    assert_eq!(
        value_of(&report(&quantized), ReportField::SpeechModel).as_deref(),
        Some("another quantization of Parakeet Unified English 0.6B")
    );
    // One the catalog doesn't list is named by its family only, never as
    // an own file.
    let other = Facts {
        model: Some(SelectedModel {
            quantization_of: Some("erikas-model".into()),
            ..quantized.model.clone().expect("a model")
        }),
        ..mac()
    };
    assert_eq!(
        value_of(&report(&other), ReportField::SpeechModel).as_deref(),
        Some("Hugging Face file (parakeet family)")
    );
}

#[test]
fn how_it_ran_names_each_place_and_never_a_servers_name() {
    let cases = [
        (None, Some(RanOn::Gpu), "not known yet"),
        (
            Some(DictationPlace::DanywhereServer),
            Some(RanOn::Gpu),
            "DanyWhere's service",
        ),
        (
            Some(DictationPlace::Server {
                name: "nas.erika.example".into(),
            }),
            Some(RanOn::Gpu),
            "another server",
        ),
        (
            Some(DictationPlace::Local { model: "x".into() }),
            Some(RanOn::Gpu),
            "this computer, on the GPU",
        ),
        (
            Some(DictationPlace::Local { model: "x".into() }),
            Some(RanOn::Cpu),
            "this computer, on the CPU",
        ),
        // Nothing loaded yet, or the devices couldn't be read: never "on the
        // CPU" for what isn't known.
        (
            Some(DictationPlace::Local { model: "x".into() }),
            None,
            "this computer, GPU or CPU not known",
        ),
        (
            Some(DictationPlace::LocalServerDown {
                model: "x".into(),
                reason: ServerNeeded::Unreachable,
            }),
            Some(RanOn::Cpu),
            "this computer, on the CPU, server can't (unreachable)",
        ),
        (
            Some(DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NotUnlocked,
            }),
            Some(RanOn::Gpu),
            "nobody now, the recordings wait in History (not_unlocked)",
        ),
        (
            Some(DictationPlace::NoServerNoFiles { model: "x".into() }),
            Some(RanOn::Gpu),
            "nobody now, the model's files aren't here",
        ),
        (
            Some(DictationPlace::ServerDoesNotOfferNoFiles { model: "x".into() }),
            Some(RanOn::Gpu),
            "nobody now, the model's files aren't here and the server doesn't offer it",
        ),
        (
            Some(DictationPlace::NoServerDoesNotRunHere { model: "x".into() }),
            Some(RanOn::Gpu),
            "nobody now, speech models don't run on this computer",
        ),
    ];
    for (place, ran_on, said) in cases {
        let facts = Facts {
            place: place.clone(),
            ran_on,
            ..mac()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::TranscribedBy).as_deref(),
            Some(said),
            "{place:?}"
        );
    }
}

#[test]
fn how_it_ran_is_what_the_loaded_model_runs_on() {
    // The helper's backend as the transcription manager names it: after a
    // GPU that failed, or while the GPU is prepared, the CPU.
    assert_eq!(ran_on_of(Some("sharplight-metal"), None), Some(RanOn::Gpu));
    assert_eq!(ran_on_of(Some("sharplight-vulkan"), None), Some(RanOn::Gpu));
    assert_eq!(ran_on_of(Some("sharplight-cpu"), None), Some(RanOn::Cpu));
    // A server holds it, nothing is loaded, or a backend nobody knows.
    assert_eq!(ran_on_of(Some("server"), None), None);
    assert_eq!(ran_on_of(Some("sharplight-"), None), None);
    assert_eq!(ran_on_of(None, None), None);
}

#[test]
fn how_it_ran_is_what_the_helper_ran_on_last_once_the_model_was_let_go() {
    // The model is unloaded after five minutes out of the box: what the
    // helper held it on last still says how dictations here ran.
    assert_eq!(ran_on_of(None, Some("sharplight-cpu")), Some(RanOn::Cpu));
    assert_eq!(ran_on_of(None, Some("sharplight-metal")), Some(RanOn::Gpu));
    // A server holds it now: what this computer ran on last.
    assert_eq!(
        ran_on_of(Some("server"), Some("sharplight-vulkan")),
        Some(RanOn::Gpu)
    );
    // What is loaded now comes first.
    assert_eq!(
        ran_on_of(Some("sharplight-cpu"), Some("sharplight-metal")),
        Some(RanOn::Cpu)
    );
}

#[test]
fn the_last_notice_is_its_code_and_source_never_its_detail() {
    let facts = Facts {
        last_notice: Some(
            Notice::new(NoticeCode::ServerDidNotTranscribe, NoticeSource::Dictation)
                .with_detail(Some("connect to https://nas.erika.example failed".into())),
        ),
        ..linux()
    };
    let report = report(&facts);
    assert_eq!(
        value_of(&report, ReportField::LastNotice).as_deref(),
        Some("ServerDidNotTranscribe (Dictation)")
    );
    assert!(report
        .lines
        .iter()
        .all(|line| !line.text.contains("nas.erika") && !line.query.contains("nas.erika")));

    let none = Facts {
        last_notice: None,
        ..linux()
    };
    assert_eq!(
        value_of(&self::report(&none), ReportField::LastNotice).as_deref(),
        Some("none")
    );
}

#[test]
fn the_gpus_name_is_shown_but_taken_out_at_first() {
    let report = report(&windows());
    let gpu = report
        .lines
        .iter()
        .find(|line| line.field == ReportField::Gpu)
        .expect("a line for the GPU");
    assert_eq!(gpu.value, "NVIDIA GeForce RTX 4070");
    assert!(!gpu.included);
    assert!(report
        .lines
        .iter()
        .filter(|line| line.field != ReportField::Gpu)
        .all(|line| line.included));
}

#[test]
fn a_gpus_name_is_a_makers_name_or_none() {
    for (name, said) in [
        ("Apple M4 Pro", Some("Apple M4 Pro")),
        (
            "NVIDIA GeForce RTX 3060 Laptop GPU",
            Some("NVIDIA GeForce RTX 3060 Laptop GPU"),
        ),
        (
            "Intel(R) UHD Graphics 630",
            Some("Intel(R) UHD Graphics 630"),
        ),
        (
            "AMD Radeon RX 7800 XT (RADV NAVI32)",
            Some("AMD Radeon RX 7800 XT (RADV NAVI32)"),
        ),
        (
            "llvmpipe (LLVM 15.0.7, 256 bits)",
            Some("llvmpipe (LLVM 15.0.7, 256 bits)"),
        ),
        // Cards whose driver names the line, not the maker, and the
        // Raspberry Pi's.
        ("Quadro RTX 4000", Some("Quadro RTX 4000")),
        ("Tesla T4", Some("Tesla T4")),
        ("V3D 7.1.7", Some("V3D 7.1.7")),
        // A name that begins with no maker's, or holds a mark of a path, an
        // address or a mail, is never said.
        ("anna-laptop", Some("another GPU")),
        ("GPU of Anna", Some("another GPU")),
        ("NVIDIA /home/anna", Some("another GPU")),
        ("AMD anna@example", Some("another GPU")),
        ("   ", None),
    ] {
        let facts = Facts {
            gpu_name: Some(name.into()),
            ..linux()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::Gpu).as_deref(),
            said,
            "{name}"
        );
    }
}

#[test]
fn a_distribution_or_an_architecture_off_the_list_is_never_named() {
    for (distribution, said) in [
        ("ubuntu", "Linux (ubuntu 24.04), x86_64"),
        ("fedora", "Linux (fedora 24.04), x86_64"),
        ("arch", "Linux (arch 24.04), x86_64"),
        ("anna-laptop", "Linux (another distribution 24.04), x86_64"),
        ("acme-corp-os", "Linux (another distribution 24.04), x86_64"),
    ] {
        let facts = Facts {
            distribution: Some(distribution.into()),
            ..linux()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::System).as_deref(),
            Some(said),
            "{distribution}"
        );
    }
    let facts = Facts {
        arch: "anna_laptop".into(),
        ..linux()
    };
    assert_eq!(
        value_of(&report(&facts), ReportField::System).as_deref(),
        Some("Linux (ubuntu 24.04), another architecture")
    );
}

#[test]
fn a_version_is_a_release_s_or_none() {
    for (version, said) in [
        ("0.10.1", "0.10.1 (commit 4ad9ecab2c1d)"),
        ("0.11.0-beta.2", "0.11.0-beta.2 (commit 4ad9ecab2c1d)"),
        ("0.11.0-anna-laptop", "unknown (commit 4ad9ecab2c1d)"),
        ("anna-laptop", "unknown (commit 4ad9ecab2c1d)"),
    ] {
        let facts = Facts {
            version: version.into(),
            ..linux()
        };
        assert_eq!(
            value_of(&report(&facts), ReportField::Version).as_deref(),
            Some(said),
            "{version}"
        );
    }
}

#[test]
fn each_line_goes_out_as_its_label_and_value_in_its_own_field() {
    for facts in [mac(), windows(), linux()] {
        let report = report(&facts);
        assert!(report.lines.len() >= 7);
        for line in &report.lines {
            assert_eq!(line.text, format!("{}: {}", line.field.label(), line.value));
            let address = format!("{}&{}", report.form_address, line.query);
            assert_eq!(
                address_fields(&address),
                vec![(line.field.id().to_string(), line.value.clone())],
                "{:?}",
                line.field
            );
        }
    }
}

#[test]
fn the_address_opens_the_form_of_danywheres_repository() {
    let report = report(&mac());
    assert_eq!(
        report.form_address,
        "https://github.com/yaccob/DanyWhere/issues/new?template=bug_report.yml"
    );
    assert_eq!(
        query_of(&report.form_address)[0],
        ("template".into(), FORM_FILE.into())
    );
}

/// The address with every line in it, as the window joins it.
fn whole_address(report: &ProblemReport) -> String {
    let mut address = report.form_address.clone();
    for line in &report.lines {
        address.push('&');
        address.push_str(&line.query);
    }
    address
}

/// Every value the report composes of its own words, with every place,
/// reason, device, catalog model, family, distribution, desktop and
/// package: none is longer than a line may be, so none is ever cut.
#[test]
fn no_composed_value_is_ever_cut() {
    let mut values: Vec<String> = Vec::new();
    let mut places = vec![
        None,
        Some(DictationPlace::DanywhereServer),
        Some(DictationPlace::Server { name: "x".into() }),
        Some(DictationPlace::Local { model: "x".into() }),
        Some(DictationPlace::NoServerNoFiles { model: "x".into() }),
        Some(DictationPlace::ServerDoesNotOfferNoFiles { model: "x".into() }),
        Some(DictationPlace::NoServerDoesNotRunHere { model: "x".into() }),
    ];
    for reason in ServerNeeded::ALL {
        places.push(Some(DictationPlace::LocalServerDown {
            model: "x".into(),
            reason,
        }));
        places.push(Some(DictationPlace::WaitsInHistory { reason }));
    }
    for place in &places {
        for ran_on in [Some(RanOn::Gpu), Some(RanOn::Cpu), None] {
            values.push(place_of(place.as_ref(), ran_on));
        }
    }
    let model =
        |own_file: bool, files_here: bool, id: &str, of: Option<&str>, arch: Option<&str>| {
            model_of(Some(&SelectedModel {
                id: id.into(),
                own_file,
                files_here,
                architecture: arch.map(str::to_string),
                quantization_of: of.map(str::to_string),
            }))
        };
    for descriptor in crate::catalog::CATALOG.iter() {
        values.push(model(false, true, &descriptor.id, None, None));
        values.push(model(false, true, "hf:x", Some(&descriptor.id), None));
    }
    let arches = crate::model_spec::KNOWN_ARCHES
        .iter()
        .map(|arch| Some(*arch))
        .chain([None, Some("anna")]);
    for arch in arches {
        for (own_file, files_here) in [(true, true), (false, true), (true, false), (false, false)] {
            values.push(model(own_file, files_here, "hf:x", None, arch));
        }
    }
    values.push(model_of(None));
    for distribution in DISTRIBUTIONS.iter().chain(&["anna-laptop"]) {
        for arch in ARCHITECTURES.iter().chain(&["anna"]) {
            values.push(system_of(&Facts {
                distribution: Some(distribution.to_string()),
                os_version: "24.04.12345678".into(),
                arch: arch.to_string(),
                ..linux()
            }));
        }
    }
    values.push(system_of(&Facts {
        os_version: "10.0.22631.4890".into(),
        ..windows()
    }));
    for (_, desktop) in DESKTOPS.iter().chain(&[("", "anna")]) {
        for session in [Session::X11, Session::Wayland, Session::Unknown] {
            values.push(display_of(session, Some(desktop)));
        }
    }
    for installed in [
        Installed::MacApp,
        Installed::Msi,
        Installed::Nsis,
        Installed::Portable,
        Installed::AppImage,
        Installed::Deb,
        Installed::Rpm,
        Installed::Nix,
        Installed::Unknown,
    ] {
        values.push(installed_of(installed).to_string());
    }
    for value in &values {
        assert!(
            value.chars().count() <= VALUE_LIMIT,
            "{} characters: {value}",
            value.chars().count()
        );
    }
}

#[test]
fn the_address_stays_below_two_thousand_characters_with_the_longest_values() {
    let long = "Ö".repeat(500);
    let facts = Facts {
        version: format!("10.10.10-{long}"),
        commit: "f".repeat(200),
        os_version: "9".repeat(300),
        distribution: Some("d".repeat(300)),
        arch: "a".repeat(300),
        model: Some(SelectedModel {
            id: long.clone(),
            own_file: true,
            files_here: true,
            architecture: Some("granite_speech_nar".into()),
            quantization_of: None,
        }),
        place: Some(DictationPlace::LocalServerDown {
            model: long.clone(),
            reason: ServerNeeded::NoModelForLanguages,
        }),
        gpu_name: Some(format!("NVIDIA ({})", "(".repeat(500))),
        accessibility: Some(Accessibility::ContinuedWithout),
        display: Some((Session::Wayland, Some("X-Cinnamon:".repeat(100)))),
        ..linux()
    };
    let report = report(&facts);
    assert_eq!(report.lines.len(), 8);
    let address = whole_address(&report);
    assert!(
        address.len() < ADDRESS_LIMIT,
        "{} characters",
        address.len()
    );
    for line in &report.lines {
        assert!(line.value.chars().count() <= VALUE_LIMIT, "{line:?}");
    }
}

/// Every source a line can come from, filled with made-up secrets: none of
/// them may go out, with every line put in, the GPU's name too.
#[test]
fn made_up_secrets_in_every_source_never_go_out() {
    const SECRETS: &[&str] = &[
        "erika",
        "Erika",
        "Mustermann",
        "anna",
        "laptop",
        "/home",
        "\\Users",
        "nas.example",
        "10.0.0.7",
        "sk-test-4f9a",
        "Quarterly",
        "Profile Secret",
        "Prompt Secret",
        "@",
        "8443",
    ];
    // Each value passes the characters its line keeps, where a secret can:
    // `anna-laptop` is a word a distribution's id or a desktop could be.
    let secret_facts = |os: Os| Facts {
        version: "0.10.1-anna-laptop".into(),
        commit: "sk-test-4f9a".into(),
        os,
        os_version: "15.6 C:\\Users\\Erika Mustermann".into(),
        distribution: Some("anna-laptop".into()),
        arch: "anna_laptop".into(),
        installed: Installed::Unknown,
        model: Some(SelectedModel {
            id: "/home/erika/models/Erika Mustermann.gguf".into(),
            own_file: true,
            files_here: true,
            architecture: Some("anna-laptop".into()),
            quantization_of: Some("anna-laptop".into()),
        }),
        place: Some(DictationPlace::Server {
            name: "https://nas.example:8443 sk-test-4f9a".into(),
        }),
        ran_on: Some(RanOn::Gpu),
        gpu_name: Some("anna-laptop GPU of Erika Mustermann at /home/erika".into()),
        last_notice: Some(
            Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation).with_detail(Some(
                "Quarterly report.docx — Word, profile Profile Secret, 10.0.0.7".into(),
            )),
        ),
        window_fault: None,
        accessibility: (os == Os::MacOs).then_some(Accessibility::Granted),
        display: (os == Os::Linux).then(|| (Session::Wayland, Some("anna-laptop".into()))),
    };
    let gpus = [
        "anna-laptop GPU of Erika Mustermann at /home/erika",
        "NVIDIA anna@laptop",
        "AMD /home/anna",
        "Intel(R) C:\\Users\\Erika",
    ];
    // A model that isn't an own file, under an id a person chose.
    let models = [
        None,
        Some(SelectedModel {
            id: "anna-laptop".into(),
            own_file: false,
            files_here: true,
            architecture: Some("anna-laptop".into()),
            quantization_of: None,
        }),
        Some(SelectedModel {
            id: "anna-laptop".into(),
            own_file: false,
            files_here: false,
            architecture: None,
            quantization_of: None,
        }),
    ];
    for os in [Os::MacOs, Os::Windows, Os::Linux, Os::Other] {
        let facts = secret_facts(os);
        // Also a server that is DanyWhere's own and one this computer
        // stands in for, whose model name comes from the file.
        let places = [
            facts.place.clone(),
            Some(DictationPlace::LocalServerDown {
                model: "Erika Mustermann".into(),
                reason: ServerNeeded::Unreachable,
            }),
            Some(DictationPlace::Local {
                model: "/home/erika/models/Erika Mustermann.gguf".into(),
            }),
            Some(DictationPlace::NoServerNoFiles {
                model: "Erika Mustermann".into(),
            }),
            Some(DictationPlace::ServerDoesNotOfferNoFiles {
                model: "Erika Mustermann".into(),
            }),
            Some(DictationPlace::NoServerDoesNotRunHere {
                model: "Erika Mustermann".into(),
            }),
        ];
        for place in places {
            for gpu in gpus {
                for model in models.iter().cloned() {
                    let facts = Facts {
                        place: place.clone(),
                        gpu_name: Some(gpu.into()),
                        model: model.or_else(|| facts.model.clone()),
                        ..facts.clone()
                    };
                    let report = report(&facts);
                    assert!(report
                        .lines
                        .iter()
                        .any(|line| line.field == ReportField::Gpu));
                    let address = whole_address(&report);
                    let decoded: String = query_of(&address)
                        .into_iter()
                        .map(|(key, value)| format!("{key}={value}\n"))
                        .collect();
                    let text: String = report
                        .lines
                        .iter()
                        .map(|line| format!("{}\n", line.text))
                        .collect();
                    for secret in SECRETS {
                        for (what, out) in [
                            ("text", &text),
                            ("address", &address),
                            ("decoded address", &decoded),
                        ] {
                            assert!(
                                !out.contains(secret),
                                "{secret:?} in the {what} on {os:?}: {out}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_forms_fields_are_the_reports() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../.github/ISSUE_TEMPLATE/bug_report.yml"
    );
    let form = std::fs::read_to_string(path).expect("the issue form is there");
    let ids: Vec<&str> = form
        .lines()
        .filter_map(|line| line.trim().strip_prefix("id: "))
        .map(str::trim)
        .collect();
    let reported: Vec<&str> = ReportField::ALL.iter().map(|field| field.id()).collect();
    // The form has the person's own description first, then every line of
    // the report, in its order.
    assert_eq!(ids.first().copied(), Some("description"));
    assert_eq!(ids[1..].to_vec(), reported);
    // Its description stays empty for the person: no field is filled by the
    // address that the report doesn't fill.
    assert!(!reported.contains(&"description"));
    assert!(form.contains("Everybody can read this report"));
}

/// A report asked for from a notice's panel holds that notice's code, also
/// when a newer one came meanwhile, and none of the made-up secrets its
/// detail and the newer one's carry.
#[test]
fn a_report_asked_from_a_notice_holds_its_code_and_none_of_its_detail() {
    use crate::events::testing::RecordingSink;
    use crate::notices::{for_report_asked, NoticeAsked, NoticeStore};
    let (store, sink) = (NoticeStore::default(), RecordingSink::default());
    store.raise(
        &sink,
        Notice::new(NoticeCode::SettingsReset, NoticeSource::SettingsFile).with_detail(Some(
            "/home/erika/.config/DanyWhere/settings_store.json.unreadable sk-test-4f9a".into(),
        )),
    );
    store.raise(
        &sink,
        Notice::new(NoticeCode::DictationInterrupted, NoticeSource::Dictation).with_detail(Some(
            "Quarterly report.docx — Word, profile Profile Secret, 10.0.0.7".into(),
        )),
    );
    let facts = Facts {
        last_notice: for_report_asked(
            &store,
            Some(NoticeAsked::Notice {
                code: NoticeCode::SettingsReset,
                source: NoticeSource::SettingsFile,
            }),
        ),
        ..linux()
    };
    let report = report(&facts);
    assert_eq!(
        value_of(&report, ReportField::LastNotice).as_deref(),
        Some("SettingsReset (SettingsFile)")
    );
    for secret in [
        "erika",
        "sk-test",
        "Quarterly",
        "Profile Secret",
        "10.0.0.7",
        "DictationInterrupted",
    ] {
        assert!(
            report
                .lines
                .iter()
                .all(|line| !line.text.contains(secret) && !line.query.contains(secret)),
            "{secret} went out"
        );
    }
}

/// A report asked for from a message only the window showed names that
/// fault, with "window" as its source, and no notice the store holds,
/// whatever came meanwhile.
#[test]
fn a_report_asked_from_a_window_s_message_names_its_fault() {
    use crate::events::testing::RecordingSink;
    use crate::notices::{
        for_report_asked, window_fault_asked, NoticeAsked, NoticeStore, WindowFault,
    };
    let (store, sink) = (NoticeStore::default(), RecordingSink::default());
    store.raise(
        &sink,
        Notice::new(NoticeCode::SettingsReset, NoticeSource::SettingsFile)
            .with_detail(Some("/home/erika/settings_store.json".into())),
    );
    let asked = Some(NoticeAsked::Window {
        fault: WindowFault::HistoryNotChanged,
    });
    let facts = Facts {
        last_notice: for_report_asked(&store, asked),
        window_fault: window_fault_asked(asked),
        ..linux()
    };
    let report = report(&facts);
    assert_eq!(
        value_of(&report, ReportField::LastNotice).as_deref(),
        Some("HistoryNotChanged (window)")
    );
    assert!(report
        .lines
        .iter()
        .all(|line| !line.text.contains("SettingsReset") && !line.text.contains("erika")));
}
