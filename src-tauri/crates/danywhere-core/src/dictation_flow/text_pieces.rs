//! DanyWhere: the text pieces a dictation took, from the end of its
//! recording until it is over (`ContextCollection::take_at_end_by`,
//! `ContextCollection::dictation_over_after`), and the context pieces that
//! went along with its post-processing (`ContextCollection::context_over`):
//! what becomes of both is the rule of the exit it took
//! (`ExitValues::pieces`), read from its snapshot.

use std::sync::Arc;

use super::ports::Deliver;
use crate::dictation_record::DeliveryWay;
use crate::notices::{Notice, NoticeCode, NoticeSource};
use crate::post_process_failure::PostProcessFailure;

/// DanyWhere: the notice after a post-processing that failed (`failure`)
/// for a dictation with the text pieces `taken`: where they stay
/// (`pieces_kept`) it says so, and whether what was spoken went in or,
/// nothing being spoken (`nothing_inserted`), nothing did; for disabled
/// text pieces an instruction alone worked on, that they stay disabled.
pub(super) fn failed_notice(
    failure: &PostProcessFailure,
    taken: &crate::context_collection::TextPieces,
    pieces_kept: bool,
    nothing_inserted: bool,
) -> Notice {
    use crate::post_process_failure::PiecesKept;
    if !pieces_kept {
        return failure.notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation);
    }
    let kept = if taken.pieces().iter().all(|piece| piece.disabled) {
        PiecesKept::StayDisabled
    } else if nothing_inserted {
        PiecesKept::NothingInserted
    } else {
        PiecesKept::SpokenInserted
    };
    failure.notice_with_pieces_kept(NoticeCode::PostProcessFailed, NoticeSource::Dictation, kept)
}

/// DanyWhere: the text pieces a dictation reserved when its recording
/// ended (`ContextCollection::take_at_end_by`), until it is over: shared by
/// its end and its paste thread, and handed back to the collection with
/// how it ended once both let go, whichever way it ends, with the exit's
/// rule for what becomes of them and of the context pieces that went
/// along (`workflow::Pieces`). Without a result that went in it ends as
/// failed, which gives them back.
pub(crate) struct PiecesHeld {
    pub(super) taken: crate::context_collection::TextPieces,
    /// The exit's rule (`ExitValues::pieces`).
    rule: crate::workflow::Pieces,
    /// The context pieces that went along with its post-processing.
    context_ids: Vec<String>,
    outcome: std::sync::Mutex<crate::context_collection::Outcome>,
    over: std::sync::Mutex<Option<PiecesOver>>,
    /// They were left out of the dictation's text ([`Self::left_out`]).
    left_out: std::sync::atomic::AtomicBool,
    /// Its post-processing gave a result, which the context went into
    /// ([`Self::context_used`]).
    context_used: std::sync::atomic::AtomicBool,
}

type PiecesOver = Box<
    dyn FnOnce(
            &crate::context_collection::listing::PiecesUsed<'_>,
            crate::context_collection::Outcome,
        ) + Send,
>;

impl PiecesHeld {
    /// What `snapshot`'s dictation took, told to `ports` once it is over.
    pub(crate) fn new<P: Deliver + Send + 'static>(
        ports: P,
        snapshot: &crate::dictation_snapshot::DictationSnapshot,
    ) -> Arc<Self> {
        Arc::new(Self {
            taken: snapshot.text_pieces.clone(),
            rule: snapshot.taken.pieces.clone(),
            context_ids: if snapshot.pieces_go() {
                snapshot.collected_ids.clone()
            } else {
                Vec::new()
            },
            outcome: std::sync::Mutex::new(crate::context_collection::Outcome::Failed),
            over: std::sync::Mutex::new(Some(Box::new(move |used, outcome| {
                ports.text_pieces_over(used, outcome)
            }))),
            left_out: std::sync::atomic::AtomicBool::new(false),
            context_used: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Its post-processing gave a result with the context pieces that went
    /// along: once it went in, the exit's context rule applies to them.
    pub(super) fn context_used(&self) {
        self.context_used
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The pieces were left out of the dictation's text (nothing was heard,
    /// or an instruction alone isn't post-processed): whatever becomes of
    /// that text, they stay collected.
    pub(super) fn left_out(&self) {
        self.left_out
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// How the dictation ended, told once its text went where it goes.
    pub(super) fn ended(&self, outcome: crate::context_collection::Outcome) {
        if self.left_out.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        *self
            .outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = outcome;
    }
}

impl Drop for PiecesHeld {
    fn drop(&mut self) {
        let over = self
            .over
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let context_used = *self.context_used.get_mut() && !self.context_ids.is_empty();
        if let Some(over) = over.filter(|_| !self.taken.is_empty() || context_used) {
            let outcome = *self
                .outcome
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            over(
                &crate::context_collection::listing::PiecesUsed {
                    text: &self.taken,
                    text_after: &self.rule.text.after,
                    context_ids: &self.context_ids,
                    context_after: &self.rule.context.after,
                    context_used,
                },
                outcome,
            );
        }
    }
}

/// DanyWhere: what becomes of the text pieces of a dictation whose text
/// went `way`: in, on the clipboard or kept in History, the exit's rule
/// applies to them (disabled out of the box, `context_collection::disabled`);
/// else they stay new. A cancel that
/// came while the text went in changes nothing: `way` says where the text is. After a post-processing that
/// failed they stay too, since only what was spoken went in
/// (`pieces_kept`), and after "End Without Inserting" whose text went
/// nowhere (`copied` false: no copy was made, as something newer was copied
/// or the copy failed, and no waiting service call took it).
pub(super) fn pieces_outcome(
    way: DeliveryWay,
    pieces_kept: bool,
    copied: bool,
) -> crate::context_collection::Outcome {
    use crate::context_collection::Outcome;
    if pieces_kept {
        return Outcome::PostProcessingWithoutResult;
    }
    if way == DeliveryWay::Copied && !copied {
        return Outcome::Failed;
    }
    match way {
        DeliveryWay::InputMethod | DeliveryWay::Pasted | DeliveryWay::Service => Outcome::Inserted,
        DeliveryWay::Clipboard | DeliveryWay::Copied | DeliveryWay::SelectionKept => {
            Outcome::Copied
        }
        DeliveryWay::Kept => Outcome::Kept,
        DeliveryWay::Blocked | DeliveryWay::Failed => Outcome::Failed,
    }
}

/// DanyWhere: a spoken instruction alone, with nothing said before its key
/// and no new text piece, works on the disabled text, all of it in its
/// order, where the exit's text rule says so (`AfterUse::of`, which says
/// so by every rule; a rule that doesn't take text along took no disabled
/// text either, `ContextCollection::take_at_end_by`): the snapshot takes it as
/// its text pieces, as the text worked on last
/// (`TextPieces::as_last_text`), which the request carries apart from a
/// text to work on and the command uses only where it needs an existing
/// text (`llm_request::names::LAST_TEXT`). They stay as they are
/// whatever becomes of the dictation: it reserved none of them.
/// `said_before`: whether something was said before the instruction's key
/// (`HeardBefore::said`); `instruction_heard`: whether an instruction was
/// heard after it.
pub(super) fn with_disabled_for_instruction(
    snapshot: &mut crate::dictation_snapshot::DictationSnapshot,
    said_before: bool,
    instruction_heard: bool,
) {
    let rule = crate::context_collection::AfterUse::of(&snapshot.taken.pieces.text.after);
    if rule.instruction_takes_disabled(
        instruction_heard,
        said_before,
        !snapshot.text_pieces.is_empty(),
    ) && !snapshot.disabled_text_pieces.is_empty()
    {
        log::info!(
            "The spoken instruction alone works on the {} text pieces disabled",
            snapshot.disabled_text_pieces.pieces().len()
        );
        // As the text worked on last, which the instruction uses only
        // where it needs an existing text (`llm_request::names::LAST_TEXT`).
        snapshot.text_pieces = std::mem::take(&mut snapshot.disabled_text_pieces).as_last_text();
    }
}

/// DanyWhere: what a dictation's post-processing made of its text pieces
/// `taken` and what was `spoken`: where it failed, only what was spoken
/// goes in and the pieces stay (true); where it gave a text, its step in
/// History counts the pieces its request carried.
pub(super) fn settle(
    processed: &mut crate::post_processing::ProcessedTranscription,
    taken: &crate::context_collection::TextPieces,
    spoken: &str,
) -> bool {
    if taken.is_empty() {
        return false;
    }
    if processed.post_process_failure.is_some() {
        processed.final_text = spoken.to_string();
        return true;
    }
    // History's "text pieces used" only where they went as the text: the
    // text worked on last may have had nothing to do with the result.
    if processed.post_processed_text.is_some() && !taken.are_last_text() {
        processed.post_process_details.text_pieces =
            u32::try_from(taken.pieces().len()).unwrap_or(u32::MAX);
    }
    false
}

/// DanyWhere: why a dictation's text pieces were left out of its text: they
/// go in only with something to go in with, and stay collected for the next
/// dictation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LeftOut {
    /// Nothing was heard: the dictation ends as without them, with the
    /// notice it has today (a muted microphone, say).
    NothingHeard,
    /// An instruction alone in a profile that never post-processes would
    /// put the pieces in as they are: nothing goes in, and the notice says
    /// why.
    NotPostProcessed,
}

impl LeftOut {
    /// Why `snapshot`'s text pieces are left out, with `spoken` heard and an
    /// instruction heard after its key if `instruction`; `None`: they go in.
    pub(super) fn of(
        snapshot: &crate::dictation_snapshot::DictationSnapshot,
        spoken: &str,
        instruction: bool,
    ) -> Option<Self> {
        if snapshot.text_pieces.is_empty() || !spoken.trim().is_empty() {
            return None;
        }
        match (instruction, snapshot.post_process) {
            (false, _) => Some(Self::NothingHeard),
            (true, false) => Some(Self::NotPostProcessed),
            (true, true) => None,
        }
    }

    /// The notice of a dictation that came to no text this way, where it
    /// has one of its own.
    pub(super) fn notice(self) -> Option<crate::notices::Notice> {
        use crate::notices::{Notice, NoticeCode, NoticeSource};
        (self == Self::NotPostProcessed).then(|| {
            log::info!("The instruction alone wasn't post-processed; its text pieces stay.");
            Notice::new(NoticeCode::InstructionGaveNoText, NoticeSource::Dictation)
                .with_detail(super::nothing_back::NothingBack::NotPostProcessed.detail())
        })
    }
}
