//! DanyWhere: how a dictation's text went, from how the paste thread
//! delivered it (`deliver_dictation`), for History's record and for its
//! text pieces.

use super::Delivered;
use crate::delivery::Insertion;
use crate::dictation_record::DeliveryWay;
use crate::insertion::PasteOutcome;

/// DanyWhere: how a dictation's text went, for History's record (V6): from
/// how `deliver_text` `delivered` it, how it is inserted where the input
/// method has no part (`insertion`), and what came after: a waiting service
/// call that took it, or the clipboard.
pub(super) fn delivery_way(
    copy_requested: bool,
    delivered: Result<Delivered, ()>,
    insertion: Insertion,
    inserted_by_service: bool,
    put_on_clipboard: bool,
) -> DeliveryWay {
    if copy_requested {
        return DeliveryWay::Copied;
    }
    match delivered {
        Err(()) => DeliveryWay::Failed,
        Ok(Delivered::ThroughInputMethod | Delivered::MayHaveArrived) => DeliveryWay::InputMethod,
        Ok(Delivered::OnClipboard) => DeliveryWay::Clipboard,
        Ok(Delivered::KeptInHistory) => DeliveryWay::Kept,
        Ok(Delivered::AsBefore(PasteOutcome::Blocked)) => DeliveryWay::Blocked,
        // Such a dictation ends before anything asks.
        Ok(Delivered::AsBefore(PasteOutcome::Cancelled)) => DeliveryWay::Kept,
        Ok(Delivered::AsBefore(PasteOutcome::Pasted)) => match insertion {
            Insertion::Paste => DeliveryWay::Pasted,
            _ if inserted_by_service => DeliveryWay::Service,
            _ if put_on_clipboard => DeliveryWay::Clipboard,
            Insertion::LeaveOnClipboard => DeliveryWay::Clipboard,
            _ => DeliveryWay::Kept,
        },
    }
}

/// DanyWhere: whether the exit's own step said where the text goes, the
/// clipboard or History only (`end_run`): then no waiting "Insert Last
/// Dictation" call gets it and nothing else puts it on the clipboard, since
/// the text would be inserted after all, or copied twice.
pub(super) fn placed_by_step(delivered: &Result<Delivered, crate::insertion::InsertError>) -> bool {
    matches!(
        delivered,
        Ok(Delivered::OnClipboard | Delivered::KeptInHistory)
    )
}

#[cfg(test)]
mod tests {
    use super::{placed_by_step, Delivered};
    use crate::insertion::PasteOutcome;

    #[test]
    fn only_a_step_that_placed_the_text_keeps_it_from_a_waiting_call() {
        assert!(placed_by_step(&Ok(Delivered::OnClipboard)));
        assert!(placed_by_step(&Ok(Delivered::KeptInHistory)));
        for delivered in [
            Ok(Delivered::AsBefore(PasteOutcome::Pasted)),
            Ok(Delivered::AsBefore(PasteOutcome::Blocked)),
            Ok(Delivered::ThroughInputMethod),
            Ok(Delivered::MayHaveArrived),
            Err("failed".into()),
        ] {
            assert!(!placed_by_step(&delivered), "{delivered:?}");
        }
    }
}
