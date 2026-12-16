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
        Ok(Delivered::ThroughInputMethod) => DeliveryWay::InputMethod,
        Ok(Delivered::KeptForSelection) => DeliveryWay::SelectionKept,
        Ok(Delivered::AsBefore(PasteOutcome::Blocked)) => DeliveryWay::Blocked,
        Ok(Delivered::AsBefore(PasteOutcome::Pasted)) => match insertion {
            Insertion::Paste => DeliveryWay::Pasted,
            _ if inserted_by_service => DeliveryWay::Service,
            _ if put_on_clipboard => DeliveryWay::Clipboard,
            Insertion::LeaveOnClipboard => DeliveryWay::Clipboard,
            _ => DeliveryWay::Kept,
        },
    }
}
