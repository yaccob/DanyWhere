//! DanyWhere: the two spoken-language detectors side by side, on recordings
//! a person names: transcribe.cpp's (the GGUF, in this process) and the
//! speech helper's (Sharplight, SpeechBrain's folder). An ignored test that
//! measures, run on a build machine with both models and the helper:
//!
//! ```text
//! DANYWHERE_LANGID_GGUF=<lang-id-voxlingua107-ecapa-F16.gguf>
//! DANYWHERE_LANGID_FOLDER=<the folder of voxlingua107-ecapa>
//! DANYWHERE_LIVE_HOST=<danywhere-live-host>
//! DANYWHERE_LANGID_CLIPS=<a folder of 16 kHz mono WAVs named <language>__<name>.wav>
//! DANYWHERE_LANGID_ALLOWED=<the allowed codes, e.g. de,en>
//! <the crate's test program> --ignored --exact \
//!   language_detection::compare::tests::the_two_detectors_on_the_same_speech --nocapture
//! ```
//!
//! Each clip goes through what Auto does with a recording: VAD as the
//! factory sets it, the first window of speech, the allowed languages. One
//! line `LANGID …` per clip, then `LANGID-SUM …`.

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Instant;

    use crate::language_detection::identifier::{
        HelperIdentifier, LanguageIdentifier, TranscribeCppIdentifier,
    };
    use crate::language_detection::speech::speech_head;
    use crate::speech_host::HostEngine;
    use danywhere_core::app_paths::{AppPaths, SystemDirs};

    fn env_path(name: &str) -> PathBuf {
        PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} names nothing")))
    }

    fn top(candidates: &[(String, f32)]) -> (String, f32) {
        candidates
            .first()
            .cloned()
            .unwrap_or_else(|| ("none".to_string(), 0.0))
    }

    #[test]
    #[ignore = "measures with models a build machine has; see the module's doc"]
    fn the_two_detectors_on_the_same_speech() {
        let gguf = env_path("DANYWHERE_LANGID_GGUF");
        let folder = env_path("DANYWHERE_LANGID_FOLDER");
        let helper = env_path("DANYWHERE_LIVE_HOST");
        let clips = env_path("DANYWHERE_LANGID_CLIPS");
        let allowed: Vec<String> = std::env::var("DANYWHERE_LANGID_ALLOWED")
            .expect("DANYWHERE_LANGID_ALLOWED names the allowed codes")
            .split(',')
            .map(|code| code.trim().to_string())
            .collect();

        let old = TranscribeCppIdentifier::new(Arc::new(move || Some(gguf.clone())));
        let new = HelperIdentifier::new(
            HostEngine::new(helper, None),
            Arc::new(move || Some(folder.clone())),
        );
        let settings = danywhere_core::settings::get_default_settings();
        let paths = AppPaths::new(SystemDirs::default(), None, None);

        let mut names: Vec<PathBuf> = std::fs::read_dir(&clips)
            .expect("the clips' folder")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "wav"))
            .collect();
        names.sort();
        assert!(!names.is_empty(), "no clips in {}", clips.display());

        let (mut clips_run, mut agree, mut old_right, mut new_right) = (0, 0, 0, 0);
        let (mut old_ms, mut new_ms, mut max_gap) = (Vec::new(), Vec::new(), 0.0_f32);
        for path in names {
            let name = path.file_stem().unwrap().to_string_lossy().to_string();
            let truth = name.split("__").next().unwrap_or_default().to_string();
            let audio = danywhere_storage::recording::read_wav_samples(&path).expect("a WAV");
            let mut vad =
                danywhere_audio::recorder::create_smoothed_detector(settings.vad_backend, &paths)
                    .expect("the factory's VAD");
            let speech = speech_head(
                &mut vad,
                &audio,
                settings.language_detection_window_samples(),
            )
            .expect("speech");

            let started = Instant::now();
            let before = old
                .identify(&speech, &allowed)
                .ok()
                .expect("transcribe.cpp answers");
            let before_ms = started.elapsed().as_secs_f64() * 1000.0;
            let started = Instant::now();
            let after = new
                .identify(&speech, &allowed)
                .ok()
                .expect("the helper answers");
            let after_ms = started.elapsed().as_secs_f64() * 1000.0;

            let (before_top, before_p) = top(&before.candidates);
            let (after_top, after_p) = top(&after.candidates);
            // The largest difference of a language's share between the two.
            let gap = before
                .candidates
                .iter()
                .map(|(code, p)| {
                    let other = after
                        .candidates
                        .iter()
                        .find(|(c, _)| c == code)
                        .map_or(0.0, |(_, q)| *q);
                    (p - other).abs()
                })
                .fold(0.0_f32, f32::max);
            println!(
                "LANGID clip={name} truth={truth} speech_s={:.2} old={before_top} p={before_p:.4} \
                 mass={:.4} ms={before_ms:.0} new={after_top} p={after_p:.4} mass={:.4} \
                 ms={after_ms:.0} agree={} gap={gap:.4}",
                speech.len() as f32 / 16_000.0,
                before.allowed_mass,
                after.allowed_mass,
                before_top == after_top,
            );
            clips_run += 1;
            agree += usize::from(before_top == after_top);
            old_right += usize::from(before_top == truth);
            new_right += usize::from(after_top == truth);
            old_ms.push(before_ms);
            new_ms.push(after_ms);
            max_gap = max_gap.max(gap);
        }
        let median = |times: &mut Vec<f64>| {
            times.sort_by(f64::total_cmp);
            times[times.len() / 2]
        };
        println!(
            "LANGID-SUM allowed={} clips={clips_run} agree={agree} old_right={old_right} \
             new_right={new_right} old_median_ms={:.0} new_median_ms={:.0} new_first_ms={:.0} \
             max_gap={max_gap:.4}",
            allowed.join(","),
            median(&mut old_ms.clone()),
            median(&mut new_ms.clone()),
            new_ms.first().copied().unwrap_or_default(),
        );
    }
}
