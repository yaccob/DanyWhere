//! A fake of the app for tests of core functions that reach it through
//! several ports at once (strand W4b): the settings in memory, the events,
//! the overlay and the tray, the notices and the machinery, each recorded.

use std::time::Duration;

use crate::app_profiles::OverlayProfile;
use crate::events::testing::RecordingSink;
use crate::events::{CoreEvent, EventSink};
use crate::machinery::testing::RecordingMachinery;
use crate::machinery::{Machinery, MicrophoneStep};
use crate::notices::{Notice, NoticeStore, NoticeStoreHost};
use crate::settings::testing::MemoryFile;
use crate::settings::{AppSettings, SettingsFile};
use crate::settings_access::SettingsAccess;
use crate::surface::testing::RecordingSurface;
use crate::surface::Surface;
use crate::tray_state::TrayIconState;

/// The app with every port faked.
#[derive(Default)]
pub struct FakeApp {
    pub file: MemoryFile,
    pub sink: RecordingSink,
    pub surface: RecordingSurface,
    pub notices: NoticeStore,
    pub machinery: RecordingMachinery,
}

impl FakeApp {
    /// An app whose stored settings are `settings`.
    pub fn with(settings: &AppSettings) -> Self {
        Self {
            file: MemoryFile::holding(serde_json::to_value(settings).expect("serializes")),
            ..Self::default()
        }
    }

    /// The stored settings, as the next read gives them.
    pub fn settings(&self) -> AppSettings {
        crate::settings_access::read(self)
    }
}

/// The memory file, lent.
struct Lent<'a>(&'a MemoryFile);

impl SettingsFile for Lent<'_> {
    fn read(&self) -> Option<serde_json::Value> {
        self.0.read()
    }
    fn write(&self, value: serde_json::Value) {
        self.0.write(value);
    }
    fn changed(&self) {
        self.0.changed();
    }
    fn kept_workflows(&self) -> Option<serde_json::Value> {
        self.0.kept_workflows()
    }
    fn keep_workflows(&self, value: serde_json::Value) {
        self.0.keep_workflows(value);
    }
}

impl SettingsAccess for FakeApp {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        Box::new(Lent(&self.file))
    }
}

impl EventSink for FakeApp {
    fn send(&self, event: CoreEvent) {
        self.sink.send(event);
    }
}

impl NoticeStoreHost for FakeApp {
    fn notice_store(&self) -> &NoticeStore {
        &self.notices
    }
}

impl Machinery for FakeApp {
    fn load_model(&self, id: &str) {
        self.machinery.load_model(id);
    }
    fn run_microphone_steps(&self, steps: Vec<MicrophoneStep>) {
        self.machinery.run_microphone_steps(steps);
    }
    fn sync_profile_shortcuts(&self, before: &AppSettings, after: &AppSettings) {
        self.machinery.sync_profile_shortcuts(before, after);
    }
    fn sync_post_process_shortcuts(&self, settings: &AppSettings) {
        self.machinery.sync_post_process_shortcuts(settings);
    }
}

impl Surface for FakeApp {
    fn dictation_in_progress(&self) -> bool {
        self.surface.dictation_in_progress()
    }
    fn dictation_phase(&self) -> TrayIconState {
        self.surface.dictation_phase()
    }
    fn refresh_tray(&self) {
        self.surface.refresh_tray();
    }
    fn rebuild_tray_menu(&self) {
        self.surface.rebuild_tray_menu();
    }
    fn overlay_session_showing(&self) -> bool {
        self.surface.overlay_session_showing()
    }
    fn show_transcribing_overlay(&self) {
        self.surface.show_transcribing_overlay();
    }
    fn show_processing_overlay(&self) {
        self.surface.show_processing_overlay();
    }
    fn hide_overlay(&self) {
        self.surface.hide_overlay();
    }
    fn hide_overlay_after(&self, linger: crate::live_text_end::Linger) {
        self.surface.hide_overlay_after(linger);
    }
    fn show_clipboard_notice(&self, duration: Duration) {
        self.surface.show_clipboard_notice(duration);
    }
    fn show_ready_notice(&self, keys: Option<String>, duration: Duration) {
        self.surface.show_ready_notice(keys, duration);
    }
    fn hide_ready_notice(&self) {
        self.surface.hide_ready_notice();
    }
    fn show_not_ready_notice(&self, duration: Duration) {
        self.surface.show_not_ready_notice(duration);
    }
    fn show_one_profile_notice(&self, duration: Duration) {
        self.surface.show_one_profile_notice(duration);
    }
    fn show_profile_notice(&self, profile: OverlayProfile, duration: Duration) {
        self.surface.show_profile_notice(profile, duration);
    }
    fn show_overlay_notice(&self, notice: &Notice) {
        self.surface.show_overlay_notice(notice);
    }
    fn owe_overlay_notice(&self, notice: &Notice) -> bool {
        self.surface.owe_overlay_notice(notice)
    }
    fn dismiss_overlay_notice(&self) {
        self.surface.dismiss_overlay_notice();
    }
    fn set_dictation_profile(
        &self,
        look: &AppSettings,
        profile: Option<OverlayProfile>,
        run: Option<crate::server_sign::SignRun<'_>>,
    ) {
        self.surface.set_dictation_profile(look, profile, run);
    }
    fn redo_at_end_sign(
        &self,
        session: u64,
        look: &AppSettings,
        profile: Option<OverlayProfile>,
        run: crate::server_sign::SignRun<'_>,
    ) -> Option<u64> {
        self.surface.redo_at_end_sign(session, look, profile, run)
    }
    fn redo_sign(
        &self,
        session: u64,
        outside: Option<&AppSettings>,
        profile: Option<OverlayProfile>,
        run: crate::server_sign::SignRun<'_>,
    ) -> Option<u64> {
        self.surface.redo_sign(session, outside, profile, run)
    }
    fn redo_sign_over(&self, run: u64) {
        self.surface.redo_sign_over(run);
    }
    fn set_dictation_context(&self, sends: bool) {
        self.surface.set_dictation_context(sends);
    }
    fn set_waiting_keys(&self, keys: u32) {
        self.surface.set_waiting_keys(keys);
    }
    fn set_dictation_pieces(&self, pieces: Option<crate::collected_pill::DictationPieces>) {
        self.surface.set_dictation_pieces(pieces);
    }
    fn update_overlay_position(&self) {
        self.surface.update_overlay_position();
    }
    fn set_overlay_enabled(&self, enabled: bool) {
        self.surface.set_overlay_enabled(enabled);
    }
    fn show_levels(&self, levels: &[f32]) {
        self.surface.show_levels(levels);
    }
    fn work_step(&self, session: Option<u64>, limit: std::time::Duration) {
        self.surface.work_step(session, limit);
    }
}
