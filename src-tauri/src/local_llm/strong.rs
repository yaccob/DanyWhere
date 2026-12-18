//! DanyWhere: whether this computer is strong enough for the first setup to
//! start on it (`danywhere_core::local_models::strong`), asked of
//! Sharplight before any model is loaded or downloaded: the helper's
//! `--recommend` ([`super::recommend`]) with one candidate, Gemma 4 12B and
//! Whisper Large v3 Turbo together. It lists the devices and their free
//! memory, well under a second on a Mac, up to about a second on Windows
//! and Linux; never on the main thread. Without a helper here (an Intel
//! Mac, a processor without AVX2, a build without it) nothing starts and
//! the answer is no.

use super::recommend::{self, Candidate, ProcessRecommender, Recommendation};
use super::{engine, offer, PATHS};
use danywhere_core::local_models::strong::{self, Graphics, TOGETHER_ID};
use danywhere_core::local_models::{self, Catalog};

/// The candidate both models make together; `None` where the catalog
/// lacks Gemma 4 12B.
pub fn candidate(catalog: &Catalog) -> Option<Candidate> {
    let model = catalog.model(strong::POST_PROCESS_MODEL)?;
    Some(Candidate {
        id: TOGETHER_ID.to_string(),
        family: model.family.clone(),
        // Only the memory counts: what is left to download doesn't.
        download_bytes: 1,
        memory_bytes: strong::together(catalog)?,
        // Gemma's number holds its context, Whisper's its buffers.
        memory_includes_context: true,
    })
}

/// Whether the helper's `answer` makes this computer strong enough.
pub fn strong_by(answer: Option<&Recommendation>) -> bool {
    let Some(answer) = answer else {
        return false;
    };
    let graphics = answer
        .machine
        .gpu
        .as_ref()
        .map(|gpu| Graphics::of(&gpu.id, gpu.unified));
    let verdict = answer.fit_of(TOGETHER_ID).map(offer::verdict_of);
    strong::strong(graphics, verdict)
}

/// Whether this computer is strong enough now, as the helper says.
pub fn strong_now() -> bool {
    let answer = match (PATHS.get(), candidate(local_models::bundled())) {
        (Some(paths), Some(together)) if engine::runs_here() => {
            recommend::recommend_here(&ProcessRecommender::for_paths(paths), paths, &[together])
        }
        _ => None,
    };
    let strong = strong_by(answer.as_ref());
    log::info!(
        "Strong enough for the setup to start on this computer: {strong} (judged by Sharplight: {})",
        answer.is_some()
    );
    strong
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_llm::recommend::{CandidateFit, Gpu, Machine, Misfit, Placement};

    const GIB: u64 = 1024 * 1024 * 1024;

    /// What Sharplight.Hosting answers for `asked` on `machine`, by its rule
    /// (0.6.0-alpha, as read in its documentation): on the graphics where
    /// the need is at most 90 % of what a load may place there now, else on
    /// the processor where it is at most 40 % of the system's memory and 3
    /// GiB, else nowhere.
    fn sharplight_answers(machine: Machine, asked: &Candidate) -> Recommendation {
        let need = asked.memory_bytes;
        let device = match &machine.gpu {
            Some(gpu) if need <= gpu.free_bytes / 10 * 9 => Placement::Gpu,
            _ if need <= (machine.system_memory_bytes / 10 * 4).min(3 * GIB) => Placement::Cpu,
            _ => Placement::None,
        };
        let fits = device != Placement::None;
        Recommendation {
            sharplight: "test".to_string(),
            machine,
            candidates: vec![CandidateFit {
                id: asked.id.clone(),
                fits,
                device,
                reason: (!fits).then_some(Misfit::Memory),
                need_bytes: need,
                download_bytes: asked.download_bytes,
                message: String::new(),
            }],
        }
    }

    /// A computer with `memory` GiB and graphics `id` on which a load may
    /// place `free` bytes now, sharing the memory where `unified`.
    fn computer(memory: u64, gpu: Option<(&str, u64, bool)>) -> Machine {
        Machine {
            gpu: gpu.map(|(id, free, unified)| Gpu {
                id: id.to_string(),
                name: "a GPU".to_string(),
                total_bytes: free,
                usable_bytes: free,
                free_bytes: free,
                free_now_bytes: None,
                unified,
            }),
            gpu_count: u32::from(gpu.is_some()),
            system_memory_bytes: memory * GIB,
            system_free_bytes: None,
            disk_free_bytes: None,
            disk_reserve_bytes: 0,
            memory_budget_bytes: 0,
            cpu_only: gpu.is_none(),
        }
    }

    #[test]
    fn the_candidate_is_both_models_memory_and_nothing_to_download() {
        let together = candidate(local_models::bundled()).unwrap();
        assert_eq!(together.id, TOGETHER_ID);
        assert_eq!(together.family, "gemma");
        assert_eq!(
            together.memory_bytes,
            8_424_914_374 + strong::WHISPER_ON_GPU_BYTES
        );
        assert_eq!(together.download_bytes, 1);
        assert!(together.memory_includes_context);
    }

    /// The usual computers, each with what a load may place on its graphics
    /// now: measured (M) where a helper said it, else estimated (S). Both
    /// models need 9 820 778 745 bytes, 9.15 GiB, so the graphics need
    /// 10.17 GiB free.
    #[test]
    fn the_usual_computers() {
        let mac = |memory: u64, free: u64| computer(memory, Some(("metal:0", free, true)));
        let card = |free: u64| computer(32, Some(("vulkan:0", free, false)));
        let integrated = |memory: u64| computer(memory, Some(("vulkan:0", memory * GIB / 2, true)));
        let rows: Vec<(&str, Machine, bool)> = vec![
            // S: two thirds of the memory, as llama.cpp logged on an M1.
            ("Mac, Apple silicon, 8 GB", mac(8, 8 * GIB * 2 / 3), false),
            // M: the helper on an M1 Pro, 2026-12-04 (recommend.rs's ANSWER);
            // budget 10.66 GiB, 1.51 GiB to spare.
            ("Mac, Apple silicon, 16 GB", mac(16, 12_713_050_112), true),
            // M: Metal's working set on an M6, 2026-12-18.
            (
                "Mac, Apple silicon, 24 GB",
                mac(24, 17_760 * GIB / 1000),
                true,
            ),
            // S: three quarters of the memory.
            ("Mac, Apple silicon, 32 GB", mac(32, 24 * GIB), true),
            ("Mac, Apple silicon, 48 GB", mac(48, 36 * GIB), true),
            ("Mac, Apple silicon, 64 GB", mac(64, 48 * GIB), true),
            // S: the card's memory less half a GiB the desktop holds.
            ("graphics card, 8 GB", card(15 * GIB / 2), false),
            ("graphics card, 12 GB", card(23 * GIB / 2), true),
            ("graphics card, 16 GB", card(31 * GIB / 2), true),
            ("graphics card, 24 GB", card(47 * GIB / 2), true),
            // S: half the memory as Vulkan's shared memory; Sharplight says
            // it fits from 32 GB on, which doesn't count.
            ("integrated graphics, 16 GB", integrated(16), false),
            ("integrated graphics, 32 GB", integrated(32), false),
            ("integrated graphics, 64 GB", integrated(64), false),
            (
                "no GPU (or ARM64, where the helpers compute on the processor)",
                computer(32, None),
                false,
            ),
        ];
        let together = candidate(local_models::bundled()).unwrap();
        for (name, machine, expected) in rows {
            let answer = sharplight_answers(machine, &together);
            assert_eq!(strong_by(Some(&answer)), expected, "{name}");
        }
    }

    #[test]
    fn without_an_answer_or_one_about_something_else_it_isn_t_strong() {
        assert!(!strong_by(None));
        let together = candidate(local_models::bundled()).unwrap();
        let mut answer =
            sharplight_answers(computer(32, Some(("vulkan:0", 24 * GIB, false))), &together);
        assert!(strong_by(Some(&answer)));
        answer.candidates[0].id = "gemma-4-12b".to_string();
        assert!(!strong_by(Some(&answer)));
    }
}
