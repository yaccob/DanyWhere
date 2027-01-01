//! DanyWhere: the port `Deliver` of `FakePorts`, with what was typed during
//! the dictation: each way a text takes is told as an event, none is taken.

use super::*;
use danywhere_core::typed_keys::{HeldEvents, TypedKeys};

impl HeldEvents for FakePorts {
    fn held_events(&self) -> Option<usize> {
        self.record(Event::AskedForTyped);
        Some(self.script().typed_waits.into())
    }
}

impl TypedKeys for FakePorts {
    fn delivery_begins(&self, _session: u64) {}
    fn wait_until_in(&self) {}
    fn delivery_ends(&self, _session: u64) {}
    fn release(&self, _until: Instant) {
        self.record(Event::LetTypedOut);
    }
    fn drop_typed(&self, since: Instant, until: Instant) {
        self.record(Event::DroppedTyped(since, until));
    }
    fn draining(&self) -> bool {
        false
    }
}

impl Deliver for FakePorts {
    fn insert_service_available(&self) -> bool {
        let _visit = self.0.whereabouts.enter("insert_service_available");
        self.script().service_available
    }

    fn app_in_front(&self) -> Option<String> {
        let _visit = self.0.whereabouts.enter("app_in_front");
        self.script().app_in_front.clone()
    }

    fn copies_instead_of_pasting(&self, _session: u64) -> bool {
        let _visit = self.0.whereabouts.enter("copies_instead_of_pasting");
        self.script().copy_requested
    }

    fn call_waiting(&self) -> bool {
        let _visit = self.0.whereabouts.enter("call_waiting");
        self.script().call_waiting
    }

    fn redo_for_app_in_front(
        &self,
        dictation: &OnItsWay,
        show: &dyn Fn(Working),
    ) -> Option<ForInsert> {
        let _visit = self.0.whereabouts.enter("redo_for_app_in_front");
        let entry = dictation.entry();
        self.record(Event::RedoLookedAt(entry.id));
        if !self.script().history_apart {
            self.is_what_history_has(entry);
        }
        let shows = self.script().redo_shows.clone();
        for working in shows {
            show(working);
        }
        self.0.insert.redo();
        self.script().redo.clone()
    }

    fn apply_hook(&self, text: String) -> impl std::future::Future<Output = String> + Send {
        let _visit = self.0.whereabouts.enter("apply_hook");
        self.record(Event::Hook(text.clone()));
        let pend = self.cancel_if(CancelAt::Hook);
        let hook = self.script().hook;
        async move {
            if pend {
                std::future::pending::<()>().await;
            }
            match hook {
                Some(hook) => hook(&text),
                None => text,
            }
        }
    }

    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, danywhere_core::insertion::InsertError> {
        let _visit = self.0.whereabouts.enter("paste");
        let sends_keys = values
            .as_ref()
            .is_some_and(|values| danywhere_core::insertion::sends_keys(values.paste_method));
        self.record(Event::Paste {
            text: text.clone(),
            values,
            append_text: append_text.to_string(),
        });
        self.cancel_if(CancelAt::Pasting);
        let script = self.script();
        if sends_keys && !script.input_simulation {
            return Err("Enigo state not initialized".into());
        }
        let (pastes, pasted) = (script.pastes.clone(), script.paste.clone());
        // It may take as long as the person holds a key.
        drop(script);
        pastes.map_or(pasted, |pastes| pastes(&text))
    }

    fn leave_on_clipboard(&self, text: &str) -> Result<(), String> {
        let _visit = self.0.whereabouts.enter("leave_on_clipboard");
        self.record(Event::LeftOnClipboard(text.to_string()));
        self.script().clipboard.clone()
    }

    fn text_pieces_over(
        &self,
        used: &danywhere_core::context_collection::listing::PiecesUsed<'_>,
        outcome: danywhere_core::context_collection::Outcome,
    ) {
        let _visit = self.0.whereabouts.enter("text_pieces_over");
        // How the text pieces' dictation ended: a dictation that took
        // context alone tells it only for its context.
        if !used.text.is_empty() {
            self.0
                .pieces_over
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(outcome);
        }
        let collection = self
            .0
            .collection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(collection) = collection {
            danywhere_core::context_collection::listing::pieces_over(
                &collection,
                used,
                outcome,
                &danywhere_core::events::testing::RecordingSink::default(),
            );
        }
    }

    fn deliver_to_waiting_call(&self, text: &str) -> bool {
        let _visit = self.0.whereabouts.enter("deliver_to_waiting_call");
        if self.script().service_takes {
            self.record(Event::ServiceInserted(text.to_string()));
        }
        self.script().service_takes
    }

    fn field_waiting(&self) -> bool {
        let _visit = self.0.whereabouts.enter("field_waiting");
        self.script().field_waiting
    }

    fn deliver_to_field(&self, text: Option<String>) {
        let _visit = self.0.whereabouts.enter("deliver_to_field");
        self.record(Event::Field(text));
    }

    fn put_on_clipboard_if_requested(&self, _session: u64, text: &str) -> Option<ClipboardReason> {
        let _visit = self.0.whereabouts.enter("put_on_clipboard_if_requested");
        let reason = self.script().clipboard_reason.clone()?;
        self.record(Event::PutOnClipboard(text.to_string()));
        Some(reason)
    }

    /// Added and inserting as the script says now; its calls go into the
    /// dictation's events.
    fn input_method(&self) -> Arc<dyn InputMethod> {
        let _visit = self.0.whereabouts.enter("input_method");
        let (added, insert) = {
            let script = self.script();
            (
                script.input_method_added,
                script.input_method_insert.clone(),
            )
        };
        let events = Arc::clone(&self.0.events);
        Arc::new(FakeInputMethod::new(added, insert, move |call| {
            events.lock().unwrap().push(Event::InputMethod(call));
        }))
    }

    fn insertion_place(&self) -> danywhere_core::insertion_place::InsertionPlace {
        let _visit = self.0.whereabouts.enter("insertion_place");
        let recorded = self
            .0
            .events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        self.0
            .places_asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(recorded);
        self.script()
            .insertion_place
            .clone()
            .unwrap_or_else(danywhere_core::insertion_place::InsertionPlace::not_known)
    }

    fn delivery_turn(&self) -> Option<&danywhere_core::end_run::DeliveryTurn> {
        let _visit = self.0.whereabouts.enter("delivery_turn");
        Some(&self.0.delivery_turn)
    }

    fn key_window(&self) -> Option<danywhere_core::own_keys::FrontWindow> {
        let _visit = self.0.whereabouts.enter("key_window");
        self.record(Event::KeyWindow);
        Some(danywhere_core::own_keys::FrontWindow::named(
            "the application in front",
        ))
    }

    fn typed_keys(&self) -> Option<Arc<dyn TypedKeys>> {
        Some(Arc::new(self.clone()))
    }

    /// Fails as a paste that sends keys does without Accessibility.
    fn press_keys(
        &self,
        keys: Vec<AppendKey>,
        window: Option<danywhere_core::own_keys::FrontWindow>,
        _after: danywhere_core::own_keys::After,
    ) -> Result<(), String> {
        let _visit = self.0.whereabouts.enter("press_keys");
        assert!(window.is_some(), "the keys get the place");
        self.record(Event::PressKeys(keys));
        if self.script().input_simulation {
            Ok(())
        } else {
            Err("Enigo state not initialized".to_string())
        }
    }

    fn app_to_restart_for_input_method(&self) -> Option<String> {
        let _visit = self.0.whereabouts.enter("app_to_restart_for_input_method");
        self.0.restart_asks.fetch_add(1, Ordering::SeqCst);
        self.script().app_to_restart.clone()
    }
}
