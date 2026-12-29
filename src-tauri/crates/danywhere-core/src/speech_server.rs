//! DanyWhere: a DanyWhere server as the app uses it. With a server's address
//! in the settings (`server_address`, the page Server of the application
//! settings; empty as it comes) and the switch `server_enabled` on, as it
//! comes ([`server_in_use`]), the app holds a session with it
//! ([`crate::server_protocol`]) and lets it do what it offers: show a
//! recording's words, and write its text.
//!
//! This module holds what is decided about that:
//!
//! - **Nothing set is nothing changed.** Without a session ([`ServerLink`])
//!   every question here gets the answer it had before there were servers.
//! - **The way back goes one way only:** from the server to this computer,
//!   never the other way round. A server that can't begin a recording's
//!   preview leaves it to this computer's own ([`PreviewThroughServer`]).
//! - **Nothing comes back in the middle of a stream.** A preview the server
//!   began and then lost keeps the words it has shown; the recording's text
//!   doesn't depend on them.

use std::sync::{Arc, Mutex, PoisonError};

use crate::live_preview::{
    PreviewEngine, PreviewSink, PreviewStream, PreviewText, PreviewUnavailable, PREVIEW_MODEL_ID,
};
use crate::recognition::RunEngine;
use crate::server_dictation::{why, Blocked, ServerCredential, ServerNeeded};
use crate::server_protocol::OfferedModel;
use crate::speech_engine::{SpeechEngine, SpeechStream, StreamRequest};

/// What the app knows of the server it holds a session with.
pub trait ServerLink: Send + Sync {
    /// Whether the settings name a server at all, reached or not.
    fn wanted(&self) -> bool;

    /// The models the server offers, while a session with it is open;
    /// `None` while none is: no server is set, it isn't reached yet, it
    /// refused the app, or the connection is gone. Cheap: every dictation's
    /// start asks.
    fn offer(&self) -> Option<Vec<OfferedModel>>;

    /// The server's name, as its operator set it, while a session with it
    /// is open; `None` while none is. History keeps it with what the server
    /// computed.
    fn name(&self) -> Option<String>;

    /// Why no session is open, once the link knows: the server wasn't
    /// reached, or it refused the app. `None` while a session is open, while
    /// the first connection is still being made, and while no server is
    /// set. Cheap, like [`offer`](Self::offer).
    fn down(&self) -> Option<ServerDown> {
        None
    }

    /// Why no session is open as the link last found it, a failure that a
    /// dictation's start set aside included ([`down`](Self::down) leaves
    /// that out until the link asked again): for what shows where a
    /// dictation goes, which doesn't change at each start.
    fn last_down(&self) -> Option<ServerDown> {
        self.down()
    }

    /// While the server answers, or where the link's ask after the piece
    /// didn't reach it, why it refused a dictation's last piece, where the
    /// link keeps that (a Sharplight server's: busy, a page in between, a
    /// token refused, until the next dictation begins at most): what the
    /// end of that dictation and its notice say, before
    /// [`ServerDown::Unreachable`] ([`why_no_text`]). Never what shows
    /// where the next dictation goes, which asks the server first all the
    /// same.
    fn refused_piece(&self) -> Option<ServerDown> {
        None
    }

    /// Calls `told` each time the link finds the server unreachable from
    /// now on, as an ask a dictation's start waited for learnt it: for the
    /// transcription, which then takes back a model the server holds while
    /// the person still speaks. Never for a failure a dictation's start set
    /// aside, nor for an ask a look made or one the link made by itself. A
    /// link without asks of its own, a DanyWhere server's, tells nothing.
    fn when_away(&self, told: Arc<dyn Fn() + Send + Sync>) {
        let _ = told;
    }

    /// Calls `told` each time an ask of the link reaches the server again
    /// from now on: one that finds it answering after the link knew it
    /// down or knew nothing yet, or one a dictation asked for that finds it
    /// answering; and each time the link forgets a failure nothing asks
    /// about any more: for the transcription, which then lets a model this
    /// computer holds only because the server wasn't reached go back to the
    /// server at its next use. A link without asks of its own, a DanyWhere
    /// server's, tells nothing (the app tells the transcription when its
    /// session opens).
    fn when_reached_again(&self, told: Arc<dyn Fn() + Send + Sync>) {
        let _ = told;
    }

    /// Calls `told` once an ask of the link that is under way, or that
    /// somebody just wished for, has answered (a limit at most), at once
    /// where none is: for what is said of a failure that made the link ask
    /// ([`last_down`](Self::last_down) then names why). A link without asks
    /// of its own, a DanyWhere server's, calls it at once.
    fn once_settled(&self, told: Box<dyn FnOnce() + Send>) {
        told();
    }

    /// Which of the server's models writes and shows which language, as
    /// far as it lists them now: a Sharplight server's map
    /// (`speech_model_map`); `None` for a DanyWhere server and while no
    /// model list is known.
    fn speech_map(&self) -> Option<Arc<crate::speech_model_map::SpeechModelMap>> {
        None
    }
}

/// Why the server behind `link` gave a dictation that just ended no text:
/// why the link has it down, else why it refused the dictation's piece. A
/// server that refused the piece was reached: where only the link's ask
/// after it got no answer (a server under load, a connection that broke),
/// the refusal is the reason, not that the server isn't reached. `None`
/// where the link knows neither.
pub fn why_no_text(link: &dyn ServerLink) -> Option<ServerDown> {
    match link.last_down() {
        None | Some(ServerDown::Unreachable) => link.refused_piece().or(link.last_down()),
        down => down,
    }
}

/// Why no session with a server is open, as far as its link knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerDown {
    /// Nothing answered at the address, the connection ended, the address
    /// is none, or what answered is no server the app speaks with.
    Unreachable,
    /// The server doesn't let the app in with its key or sign-in: a
    /// DanyWhere server that doesn't know the access key, a Sharplight
    /// server the user isn't signed in to or not unlocked for.
    Unauthorized,
    /// The server answered and opened no session for another reason: no
    /// version in common, or the key has as many sessions open as it may.
    Refused,
    /// The server is there and busy; the link asks again.
    Busy,
}

/// The preview's model as a server offers it: by its id in the catalog.
pub fn preview_model() -> Option<&'static str> {
    crate::catalog::catalog_id(PREVIEW_MODEL_ID)
}

/// Whether the server behind `link` shows the words of a recording with
/// `model` now.
pub fn offers_live(link: &dyn ServerLink, model: &str) -> bool {
    link.offer().is_some_and(|offer| {
        offer
            .iter()
            .any(|offered| offered.id == model && offered.live)
    })
}

/// Whether the server behind `link` writes the text of a recording with
/// `model` now.
pub fn offers_whole(link: &dyn ServerLink, model: &str) -> bool {
    link.offer().is_some_and(|offer| {
        offer
            .iter()
            .any(|offered| offered.id == model && offered.whole)
    })
}

/// A server's recognition of whole recordings: its engine, and what says
/// whether it takes a model. The server holds its models itself, so a model
/// it takes is loaded nowhere on this computer until the server fails it:
/// then this computer loads the model and runs the same audio
/// (`danywhere_transcription::transcription`), and a notice says so.
pub struct ServerRecognition {
    engine: Arc<dyn RunEngine>,
    link: Arc<dyn ServerLink>,
    credential: Arc<dyn Fn() -> ServerCredential + Send + Sync>,
}

impl ServerRecognition {
    /// The recognition that runs its recordings in `engine`, on the server
    /// behind `link`, which it asks with an access key until
    /// [`with_credential`](Self::with_credential) says otherwise.
    pub fn new(engine: Arc<dyn RunEngine>, link: Arc<dyn ServerLink>) -> Self {
        Self {
            engine,
            link,
            credential: Arc::new(|| ServerCredential::AccessKey),
        }
    }

    /// The same recognition, with what the app asks the server with now
    /// told by `credential` (the app's sign-in): it says why the server
    /// doesn't let the app in ([`reason`](Self::reason)).
    pub fn with_credential(
        mut self,
        credential: Arc<dyn Fn() -> ServerCredential + Send + Sync>,
    ) -> Self {
        self.credential = credential;
        self
    }

    /// Why the server didn't take a dictation just now, as the link knows
    /// it and in the words a dictation without the model's files reads
    /// (`server_dictation::why`), a refused piece's reason included
    /// ([`why_no_text`]): `Unknown` where the link knows it
    /// answering and nothing more (it failed a run, or doesn't offer the
    /// model).
    pub fn reason(&self) -> ServerNeeded {
        match why_no_text(self.link.as_ref()) {
            Some(down) => why(Blocked::Down(down), (self.credential)()),
            None => ServerNeeded::Unknown,
        }
    }

    /// What the app asks the server with now (the app's sign-in).
    pub fn credential(&self) -> ServerCredential {
        (self.credential)()
    }

    /// The engine itself, for the transcription to load and run with.
    pub fn engine(&self) -> &dyn RunEngine {
        self.engine.as_ref()
    }

    /// [`engine`](Self::engine), for a run on a thread of its own.
    pub fn shared_engine(&self) -> Arc<dyn RunEngine> {
        self.engine.clone()
    }

    /// What the app knows of the server, for the rules that ask it
    /// (`server_dictation`).
    pub fn link(&self) -> &dyn ServerLink {
        self.link.as_ref()
    }

    /// Whether the settings name a server at all. Without one nothing here
    /// is asked, and nothing changes.
    pub fn wanted(&self) -> bool {
        self.link.wanted()
    }

    /// Whether a session with the server is open now.
    pub fn reachable(&self) -> bool {
        self.link.offer().is_some()
    }

    /// The server's name while a session with it is open
    /// ([`ServerLink::name`]).
    pub fn name(&self) -> Option<String> {
        self.link.name()
    }

    /// Whether the server takes the catalog's model `catalog_id` now: a
    /// session is open and it offers the model for whole recordings. A model
    /// that isn't the catalog's (`None`) is no server's. Cheap, and it
    /// starts nothing.
    pub fn takes(&self, catalog_id: Option<&str>) -> bool {
        catalog_id.is_some_and(|model| offers_whole(self.link.as_ref(), model))
    }

    /// Whether the server, once it holds the catalog's model `catalog_id`,
    /// wants it told the language although it finds it itself: it takes
    /// the model now ([`takes`](Self::takes)) and its map marks it
    /// (`speech_model_map::MapModel::needs_language`), which is what its
    /// load then says (`recognition::Loaded::needs_language`). Cheap.
    pub fn needs_language(&self, catalog_id: Option<&str>) -> bool {
        let Some(catalog_id) = catalog_id.filter(|_| self.takes(catalog_id)) else {
            return false;
        };
        self.link.speech_map().is_some_and(|map| {
            map.model_of(catalog_id)
                .is_some_and(|model| model.whole && model.needs_language)
        })
    }
}

/// The server the settings want used: its address and the app's access key,
/// without the spaces around them. `None` while there is none: no address is
/// set, the switch "Use Server" (`server_enabled`, the page Server) is off,
/// which keeps the address and the key stored for the next time, or the
/// settings choose a Sharplight server instead
/// (`crate::sharplight_server::sharplight_in_use`).
pub fn server_in_use(settings: &crate::settings::AppSettings) -> Option<(&str, &str)> {
    let address = settings.server_address.trim();
    (settings.server_kind == crate::sharplight_server::ServerKind::Danywhere
        && settings.server_enabled
        && !address.is_empty())
    .then(|| (address, settings.server_access_key.expose().trim()))
}

/// Who transcribes with a speech model now, while a DanyWhere server is in
/// use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ServerModelPlace {
    /// The server: a session is open, and it offers the model.
    Server,
    /// This computer: no session with the server is open.
    NoSession,
    /// This computer: the server is there and doesn't offer the model.
    NotOffered,
    /// This computer: the server isn't asked, since the model is no model of
    /// the catalog (a file of the user's).
    NotAsked,
    /// This computer: the server isn't asked, since the model is chosen for
    /// this computer (`model_choice`).
    ChosenHere,
}

/// Who transcribes with the model the app knows as `model_id` at its next
/// use, as far as the link tells now: what the transcription decides when
/// it loads the model (`danywhere_transcription::transcription`), said
/// beforehand for the page Server and the tray. `None` while no server is in
/// use: nothing is to be said then. Cheap, and it starts nothing.
pub fn place_of(link: &dyn ServerLink, model_id: &str) -> Option<ServerModelPlace> {
    if !link.wanted() {
        return None;
    }
    if crate::model_choice::stays_here(model_id) {
        return Some(ServerModelPlace::ChosenHere);
    }
    // A file of the user's is no model a server knows: the transcription
    // asks by the catalog's id, with or without a session.
    let Some(catalog_id) = crate::catalog::catalog_id(model_id) else {
        return Some(ServerModelPlace::NotAsked);
    };
    Some(match link.offer() {
        None => ServerModelPlace::NoSession,
        Some(offer) => {
            if offer
                .iter()
                .any(|offered| offered.id == catalog_id && offered.whole)
            {
                ServerModelPlace::Server
            } else {
                ServerModelPlace::NotOffered
            }
        }
    })
}

/// A speech model the settings chose while a DanyWhere server is in use: who
/// chose it, and who transcribes with it now.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct ServerModel {
    /// The choice: the model by the id the app knows it under, with the place
    /// it is chosen for (`model_choice`).
    pub model: String,
    /// The defaults chose it.
    pub defaults: bool,
    /// The profiles that chose it as a value of their own, by their ids, in
    /// the settings' order.
    pub profiles: Vec<String>,
    pub place: ServerModelPlace,
}

/// The speech models the defaults and the profiles chose, each once, with
/// who transcribes with it now ([`place_of`]): the defaults' model first,
/// then the others in the profiles' order. A profile that follows the
/// defaults' model is not named: it is the defaults'. Empty while no server
/// is in use.
pub fn chosen_models(
    settings: &crate::settings::AppSettings,
    link: &dyn ServerLink,
) -> Vec<ServerModel> {
    let mut chosen: Vec<ServerModel> = Vec::new();
    // Notes that the defaults (`profile`: `None`) or a profile chose `model`.
    let mut note = |model: &str, profile: Option<&str>| {
        // Nothing chosen yet (before the first model was ever picked).
        if model.is_empty() {
            return;
        }
        let Some(place) = place_of(link, model) else {
            return;
        };
        let at = match chosen.iter().position(|known| known.model == model) {
            Some(at) => at,
            None => {
                chosen.push(ServerModel {
                    model: model.to_string(),
                    defaults: false,
                    profiles: Vec::new(),
                    place,
                });
                chosen.len() - 1
            }
        };
        match profile {
            None => chosen[at].defaults = true,
            Some(id) => chosen[at].profiles.push(id.to_string()),
        }
    };
    use crate::profiles::{values_of, DEFAULT_PROFILE_ID};
    // What is in use is read with its latest values (`values_of`).
    if let Some(defaults) = values_of(settings, DEFAULT_PROFILE_ID) {
        note(&defaults.selected_model, None);
    }
    for profile in &settings.profiles {
        if profile.id == DEFAULT_PROFILE_ID || !profile.own.contains("selected_model") {
            continue;
        }
        if let Some(values) = values_of(settings, &profile.id) {
            note(&values.selected_model, Some(&profile.id));
        }
    }
    chosen
}

/// A recording's preview from a server where it offers the preview's model,
/// and from this computer's own preview everywhere else. Only for a
/// recording that goes to the server to be transcribed: the preview of one
/// this computer transcribes stays here
/// ([`on_this_computer`](PreviewEngine::on_this_computer)), and which of
/// the two it is the transcription decides, by the answer the overlay's
/// cloud gives too (`crate::server_sign::audio_goes_to_server`).
pub struct PreviewThroughServer {
    /// The server's streams (`danywhere_transcription::server_client`).
    server: Arc<dyn SpeechEngine>,
    link: Arc<dyn ServerLink>,
    /// This computer's own preview, which needs its helper, its model and
    /// their preparation here.
    own: Arc<dyn PreviewEngine>,
}

impl PreviewThroughServer {
    /// The preview that asks the server behind `link` first, whose streams
    /// `server` begins, and `own` wherever the server doesn't show words.
    pub fn new(
        server: Arc<dyn SpeechEngine>,
        link: Arc<dyn ServerLink>,
        own: Arc<dyn PreviewEngine>,
    ) -> Self {
        Self { server, link, own }
    }

    /// Whether the server shows a recording's words now.
    fn through_server(&self) -> bool {
        preview_model().is_some_and(|model| offers_live(self.link.as_ref(), model))
    }
}

/// What the log says when a server shows a dictation's words, and when it
/// began no stream. The same preview runs in a DanyWhere server and in a
/// Sharplight server (`server_choice::ChosenStreams`), so neither line
/// names the kind.
const PREVIEW_IN_SERVER: &str = "Live preview: the server shows this dictation's words";
const PREVIEW_NOT_IN_SERVER: &str =
    "Live preview: the server began no stream; this computer's preview is asked";

impl PreviewEngine for PreviewThroughServer {
    fn ready(&self) -> Result<(), PreviewUnavailable> {
        if self.through_server() {
            // Nothing of this computer's is needed: no helper, no model.
            return Ok(());
        }
        self.own.ready()
    }

    fn begin(&self, language: Option<&str>, text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
        if !self.through_server() {
            return self.own.begin(language, text);
        }
        // Shared, so that this computer's preview gets the text's way out
        // when the server begins nothing after all (its connection went
        // between the question and the stream).
        let text = Arc::new(Mutex::new(text));
        if let Some(stream) = begin_in_server(self.server.as_ref(), language, Arc::clone(&text)) {
            log::info!("{PREVIEW_IN_SERVER}");
            return Some(stream);
        }
        log::info!("{PREVIEW_NOT_IN_SERVER}");
        self.own.begin(
            language,
            Box::new(move |committed, tentative| {
                let text = text.lock().unwrap_or_else(PoisonError::into_inner);
                text(committed, tentative);
            }),
        )
    }

    fn goes_to_server(&self) -> bool {
        self.through_server()
    }

    fn on_this_computer(&self) -> Option<&dyn PreviewEngine> {
        Some(self.own.as_ref())
    }

    fn rewarm(&self) {
        self.own.rewarm();
    }

    fn unload(&self) {
        self.own.unload();
    }
}

/// One recording's preview in a server's stream.
struct ServerPreviewStream(Box<dyn SpeechStream>);

impl PreviewStream for ServerPreviewStream {
    fn feed(&mut self, pcm: &[f32]) {
        self.0.feed(pcm);
    }

    fn through_server(&self) -> bool {
        true
    }
}

/// Begins a recording's preview in `server`: its updates reach `text` as
/// the confirmed and the tentative text. `None` when the server takes no
/// stream now.
fn begin_in_server(
    server: &dyn SpeechEngine,
    language: Option<&str>,
    text: Arc<Mutex<PreviewSink>>,
) -> Option<Box<dyn PreviewStream>> {
    let shown = Mutex::new(PreviewText::default());
    let stream = server.begin_stream(
        &StreamRequest {
            language: language.map(str::to_string),
        },
        Box::new(move |update| {
            let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
            shown.apply(update);
            let text = text.lock().unwrap_or_else(PoisonError::into_inner);
            text(shown.committed.as_str(), shown.tentative.as_str());
        }),
    )?;
    Some(Box::new(ServerPreviewStream(stream)))
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{ServerDown, ServerLink};
    use crate::server_protocol::OfferedModel;
    use crate::speech_model_map::SpeechModelMap;
    use std::sync::{Arc, Mutex, PoisonError};

    #[derive(Default)]
    struct Known {
        /// The settings name a server.
        wanted: bool,
        /// The offer of the session that is open.
        offer: Option<Vec<OfferedModel>>,
        /// Why no session is open, once the link knows.
        down: Option<ServerDown>,
        /// Why the server refused the last piece, told while a session is
        /// open or the server isn't reached.
        piece_refused: Option<ServerDown>,
        /// The server's map of its models (a Sharplight server's), told
        /// while a session is open.
        map: Option<Arc<SpeechModelMap>>,
    }

    /// A link to a server that a test sets, opens, changes and loses. As it
    /// comes, no server is set.
    #[derive(Clone, Default)]
    pub struct FakeLink(Arc<Mutex<Known>>);

    impl FakeLink {
        /// A server is set, and no session with it is open (yet).
        pub fn set(&self) {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).wanted = true;
        }

        /// A server is set, and a session is open with it; it offers
        /// `models`.
        pub fn connected(&self, models: Vec<OfferedModel>) {
            let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            known.wanted = true;
            known.offer = Some(models);
            known.down = None;
        }

        /// The server's map of its models is `map`
        /// ([`ServerLink::speech_map`]), told while a session is open.
        pub fn with_map(&self, map: SpeechModelMap) {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).map = Some(Arc::new(map));
        }

        /// No session is open (any more); the server stays set.
        pub fn gone(&self) {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).offer = None;
        }

        /// A server is set, no session is open, and the link knows why:
        /// `why`.
        pub fn down_for(&self, why: ServerDown) {
            let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            known.wanted = true;
            known.offer = None;
            known.down = Some(why);
        }

        /// What the link says of the session stays, and the server refused
        /// a dictation's last piece for `why` ([`ServerLink::refused_piece`]); `None`: a piece
        /// went through since.
        pub fn piece_refused(&self, why: Option<ServerDown>) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .piece_refused = why;
        }

        /// No server is set (any more), and no session is open.
        pub fn off(&self) {
            let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            known.wanted = false;
            known.offer = None;
            known.down = None;
        }
    }

    impl ServerLink for FakeLink {
        fn wanted(&self) -> bool {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).wanted
        }

        fn offer(&self) -> Option<Vec<OfferedModel>> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .offer
                .clone()
        }

        fn name(&self) -> Option<String> {
            self.offer().map(|_| SERVER_NAME.to_string())
        }

        fn down(&self) -> Option<ServerDown> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).down
        }

        fn refused_piece(&self) -> Option<ServerDown> {
            let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            (known.offer.is_some() || known.down == Some(ServerDown::Unreachable))
                .then_some(known.piece_refused)
                .flatten()
        }

        fn speech_map(&self) -> Option<Arc<SpeechModelMap>> {
            let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            known.offer.as_ref().and(known.map.clone())
        }
    }

    /// What a [`FakeLink`]'s server calls itself while a session is open.
    pub const SERVER_NAME: &str = "trooper-frankfurt";

    /// A model of a server's offer that shows words (`live`) or writes text
    /// (`whole`).
    pub fn offered(id: &str, live: bool, whole: bool) -> OfferedModel {
        OfferedModel {
            id: id.to_string(),
            live,
            whole,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{offered, FakeLink};
    use super::*;

    #[test]
    fn the_previews_lines_name_no_kind_of_server() {
        // The same preview runs in a DanyWhere server and in a Sharplight
        // server.
        for line in [PREVIEW_IN_SERVER, PREVIEW_NOT_IN_SERVER] {
            assert!(!line.contains("DanyWhere"), "{line}");
            assert!(line.contains("the server"), "{line}");
        }
    }
    use crate::live_preview::testing::RecordingPreview;
    use crate::speech_engine::testing::RecordingEngine;
    use crate::speech_engine::StreamUpdate;

    const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
    const TEXT: &str = "parakeet-ultra";

    struct Rig {
        preview: PreviewThroughServer,
        server: RecordingEngine,
        link: FakeLink,
        own: RecordingPreview,
    }

    fn rig() -> Rig {
        let server = RecordingEngine::default();
        let link = FakeLink::default();
        let own = RecordingPreview::default();
        Rig {
            preview: PreviewThroughServer::new(
                Arc::new(server.clone()),
                Arc::new(link.clone()),
                Arc::new(own.clone()),
            ),
            server,
            link,
            own,
        }
    }

    /// What a sink was shown: the committed and the tentative text of each
    /// update.
    type Shown = Arc<Mutex<Vec<(String, String)>>>;

    /// A sink that keeps what it was shown.
    fn kept() -> (PreviewSink, Shown) {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let shown = Arc::clone(&shown);
            Box::new(move |committed: &str, tentative: &str| {
                shown
                    .lock()
                    .unwrap()
                    .push((committed.to_string(), tentative.to_string()));
            })
        };
        (sink, shown)
    }

    #[test]
    fn the_previews_model_is_offered_by_its_id_in_the_catalog() {
        assert_eq!(preview_model(), Some(PREVIEW));
    }

    #[test]
    fn a_server_offers_a_model_for_what_it_says_and_only_while_a_session_is_open() {
        let link = FakeLink::default();
        assert!(!offers_live(&link, PREVIEW), "no session is open");
        assert!(!offers_whole(&link, TEXT));
        link.connected(vec![
            offered(PREVIEW, true, false),
            offered(TEXT, false, true),
        ]);
        assert!(offers_live(&link, PREVIEW));
        assert!(offers_whole(&link, TEXT));
        assert!(!offers_whole(&link, PREVIEW), "it only shows words");
        assert!(!offers_live(&link, TEXT), "it only writes text");
        assert!(!offers_live(&link, "another-model"));
        link.gone();
        assert!(!offers_live(&link, PREVIEW), "the connection is gone");
    }

    #[test]
    fn a_server_takes_a_catalog_model_it_offers_for_whole_recordings() {
        let link = FakeLink::default();
        let runs = crate::recognition::testing::RecordingRuns::default();
        let recognition = ServerRecognition::new(Arc::new(runs.clone()), Arc::new(link.clone()));
        assert!(!recognition.wanted(), "no server is set");
        assert!(!recognition.reachable());
        assert!(!recognition.takes(Some(TEXT)));
        link.set();
        assert!(recognition.wanted());
        assert!(!recognition.reachable(), "no session is open");
        assert!(!recognition.takes(Some(TEXT)));
        link.connected(vec![
            offered(PREVIEW, true, false),
            offered(TEXT, false, true),
        ]);
        assert!(recognition.wanted());
        assert!(recognition.reachable());
        assert!(recognition.takes(Some(TEXT)));
        assert!(!recognition.takes(Some(PREVIEW)), "it only shows words");
        assert!(!recognition.takes(Some("another-model")));
        assert!(!recognition.takes(None), "a file of the user's");
        link.gone();
        assert!(recognition.wanted(), "the server is still set");
        assert!(!recognition.reachable());
        assert!(!recognition.takes(Some(TEXT)), "the connection is gone");
        // Asking loads and runs nothing.
        assert!(runs.loads().is_empty());
        assert!(runs.runs().is_empty());
    }

    /// The id the app knows the catalog's model `catalog_id` under.
    fn app_id(catalog_id: &str) -> &'static str {
        crate::catalog::app_model_id(catalog_id).expect("a model of the catalog")
    }

    /// A file the user put into the models folder.
    const OWN_FILE: &str = "my-finetune.gguf";

    fn settings_with_server(address: &str, key: &str) -> crate::settings::AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_address = address.to_string();
        settings.server_access_key = crate::settings::Secret::new(key);
        settings
    }

    #[test]
    fn the_settings_want_a_server_used_while_it_has_an_address_and_the_switch_is_on() {
        // As the settings come: the switch is on, and no address is set.
        let fresh = crate::settings::get_default_settings();
        assert!(fresh.server_enabled);
        assert_eq!(server_in_use(&fresh), None);

        let mut settings = settings_with_server(" wss://studio.example:8443 ", " annas-key\n");
        assert_eq!(
            server_in_use(&settings),
            Some(("wss://studio.example:8443", "annas-key"))
        );
        // Switched off: no server is in use, and what was typed stays.
        settings.server_enabled = false;
        assert_eq!(server_in_use(&settings), None);
        assert_eq!(settings.server_address, " wss://studio.example:8443 ");
        assert_eq!(settings.server_access_key.expose(), " annas-key\n");
        // Switched on again, it is the same server.
        settings.server_enabled = true;
        assert_eq!(
            server_in_use(&settings),
            Some(("wss://studio.example:8443", "annas-key"))
        );
        // An address of spaces is none, whatever the switch says.
        let blank = settings_with_server("   ", "annas-key");
        assert_eq!(server_in_use(&blank), None);
        // A server without a key is still a server to dial: it says itself
        // whether it lets the app in.
        let keyless = settings_with_server("studio.example:8443", "");
        assert_eq!(server_in_use(&keyless), Some(("studio.example:8443", "")));
    }

    #[test]
    fn without_a_server_in_use_nothing_is_said_of_any_model() {
        let link = FakeLink::default();
        assert_eq!(place_of(&link, app_id(TEXT)), None);
        assert_eq!(place_of(&link, OWN_FILE), None);
        assert_eq!(
            chosen_models(&crate::settings::get_default_settings(), &link),
            Vec::new()
        );
    }

    #[test]
    fn who_transcribes_with_a_model_follows_the_session_and_the_servers_offer() {
        let link = FakeLink::default();
        // A server is set, and no session is open (yet, or any more).
        link.set();
        assert_eq!(
            place_of(&link, app_id(TEXT)),
            Some(ServerModelPlace::NoSession)
        );
        // A session: the server writes text with one model and only shows
        // words with another.
        link.connected(vec![
            offered(PREVIEW, true, false),
            offered(TEXT, false, true),
        ]);
        assert_eq!(
            place_of(&link, app_id(TEXT)),
            Some(ServerModelPlace::Server)
        );
        assert_eq!(
            place_of(&link, app_id(PREVIEW)),
            Some(ServerModelPlace::NotOffered),
            "it only shows words with it"
        );
        assert_eq!(
            place_of(&link, app_id("whisper-large-v3-turbo")),
            Some(ServerModelPlace::NotOffered)
        );
        // The session lost, every model of the catalog is this computer's
        // for the server's sake.
        link.gone();
        assert_eq!(
            place_of(&link, app_id(TEXT)),
            Some(ServerModelPlace::NoSession)
        );
    }

    #[test]
    fn a_model_file_of_the_users_is_never_a_servers_whatever_the_session() {
        let link = FakeLink::default();
        link.set();
        assert_eq!(place_of(&link, OWN_FILE), Some(ServerModelPlace::NotAsked));
        // Not even a server that offers a model of that very name is asked:
        // the transcription asks by the catalog's id, which a file of the
        // user's doesn't have.
        link.connected(vec![offered(OWN_FILE, false, true)]);
        assert_eq!(place_of(&link, OWN_FILE), Some(ServerModelPlace::NotAsked));
        link.gone();
        assert_eq!(place_of(&link, OWN_FILE), Some(ServerModelPlace::NotAsked));
    }

    #[test]
    fn the_chosen_models_are_the_defaults_and_each_profiles_own_one_each_once() {
        let mut settings = crate::settings::get_default_settings();
        settings.selected_model = app_id(TEXT).to_string();
        crate::profiles::ensure_profiles(&mut settings);
        // "work" follows the defaults' model, "mail" and "notes" chose the
        // same other one, "lab" a file of the user's, and "again" chose the
        // defaults' model as a value of its own.
        let turbo = app_id("whisper-large-v3-turbo");
        let follows = crate::profiles::profile_for_test(&settings, "work", "Work", |_| {});
        let mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
            values.selected_model = turbo.to_string();
        });
        let notes = crate::profiles::profile_for_test(&settings, "notes", "Notes", |values| {
            values.selected_model = turbo.to_string();
        });
        let lab = crate::profiles::profile_for_test(&settings, "lab", "Lab", |values| {
            values.selected_model = OWN_FILE.to_string();
        });
        let mut again = crate::profiles::profile_for_test(&settings, "again", "Again", |_| {});
        again.own.insert("selected_model".to_string());
        settings.profiles.extend([follows, mail, notes, lab, again]);

        let link = FakeLink::default();
        link.connected(vec![
            offered(PREVIEW, true, false),
            offered(TEXT, false, true),
        ]);
        let model = |model: &str, defaults: bool, profiles: &[&str], place| ServerModel {
            model: model.to_string(),
            defaults,
            profiles: profiles.iter().map(|id| id.to_string()).collect(),
            place,
        };
        assert_eq!(
            chosen_models(&settings, &link),
            vec![
                model(app_id(TEXT), true, &["again"], ServerModelPlace::Server),
                model(
                    turbo,
                    false,
                    &["mail", "notes"],
                    ServerModelPlace::NotOffered
                ),
                model(OWN_FILE, false, &["lab"], ServerModelPlace::NotAsked),
            ]
        );
        // The session lost: the same models, each with what holds now.
        link.gone();
        assert_eq!(
            chosen_models(&settings, &link),
            vec![
                model(app_id(TEXT), true, &["again"], ServerModelPlace::NoSession),
                model(
                    turbo,
                    false,
                    &["mail", "notes"],
                    ServerModelPlace::NoSession
                ),
                model(OWN_FILE, false, &["lab"], ServerModelPlace::NotAsked),
            ]
        );
    }

    #[test]
    fn the_profile_in_use_is_read_with_its_latest_model_and_no_model_is_no_row() {
        // The flat fields hold the latest values of what is in use.
        let mut settings = crate::settings::get_default_settings();
        settings.selected_model = app_id(TEXT).to_string();
        crate::profiles::ensure_profiles(&mut settings);
        let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
            values.selected_model = OWN_FILE.to_string();
        });
        settings.default_values = Some(crate::profiles::default_values(&settings));
        settings.active_profile_id = "mail".to_string();
        settings.selected_model = app_id("whisper-large-v3-turbo").to_string();
        mail.values.selected_model = OWN_FILE.to_string();
        settings.profiles.push(mail);

        let link = FakeLink::default();
        link.connected(vec![offered(TEXT, false, true)]);
        let chosen = chosen_models(&settings, &link);
        assert_eq!(chosen.len(), 2, "{chosen:?}");
        assert_eq!(chosen[0].model, app_id(TEXT));
        assert!(chosen[0].defaults);
        assert_eq!(chosen[0].place, ServerModelPlace::Server);
        assert_eq!(chosen[1].model, app_id("whisper-large-v3-turbo"));
        assert_eq!(chosen[1].profiles, vec!["mail".to_string()]);
        assert_eq!(chosen[1].place, ServerModelPlace::NotOffered);

        // Defaults without a model (before one was ever chosen) are no row.
        let mut none = crate::settings::get_default_settings();
        none.selected_model = String::new();
        crate::profiles::ensure_profiles(&mut none);
        assert_eq!(chosen_models(&none, &link), Vec::new());
    }

    #[test]
    fn the_frontend_reads_a_models_place_in_snake_case() {
        let row = ServerModel {
            model: OWN_FILE.to_string(),
            defaults: true,
            profiles: vec!["mail".to_string()],
            place: ServerModelPlace::NotOffered,
        };
        assert_eq!(
            serde_json::to_value(&row).unwrap(),
            serde_json::json!({
                "model": OWN_FILE,
                "defaults": true,
                "profiles": ["mail"],
                "place": "not_offered",
            })
        );
        let places = [
            ServerModelPlace::Server,
            ServerModelPlace::NoSession,
            ServerModelPlace::NotOffered,
            ServerModelPlace::NotAsked,
        ];
        assert_eq!(
            serde_json::to_value(places).unwrap(),
            serde_json::json!(["server", "no_session", "not_offered", "not_asked"])
        );
    }

    #[test]
    fn without_a_server_the_preview_is_this_computers_as_before() {
        let rig = rig();
        assert_eq!(rig.preview.ready(), Ok(()));
        let (sink, shown) = kept();
        let mut stream = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        stream.feed(&[0.0; 512]);
        assert!(rig.own.show("Heute", " ist"));
        assert_eq!(rig.own.languages(), vec![Some("de".to_string())]);
        assert_eq!(rig.own.samples(), 512);
        assert_eq!(
            *shown.lock().unwrap(),
            vec![("Heute".to_string(), " ist".to_string())]
        );
        // The server was asked nothing.
        assert!(rig.server.requests().is_empty());
        assert_eq!(rig.server.samples(), 0);

        rig.own.make_unavailable(PreviewUnavailable::NoModel);
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NoModel));
    }

    #[test]
    fn a_server_that_offers_the_previews_model_shows_the_recordings_words() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        let (sink, shown) = kept();
        let mut stream = rig.preview.begin(Some("de"), sink).expect("the server's");
        stream.feed(&[0.0; 512]);
        stream.feed(&[0.0; 256]);
        assert_eq!(
            rig.server.requests(),
            vec![StreamRequest {
                language: Some("de".to_string())
            }]
        );
        assert_eq!(rig.server.samples(), 768);
        assert!(rig.server.report(StreamUpdate::Partial("Heu".to_string())));
        assert!(rig.server.report(StreamUpdate::Final("Heute".to_string())));
        assert!(rig.server.report(StreamUpdate::Partial(" ist".to_string())));
        assert_eq!(
            *shown.lock().unwrap(),
            vec![
                (String::new(), "Heu".to_string()),
                ("Heute".to_string(), String::new()),
                ("Heute".to_string(), " ist".to_string()),
            ]
        );
        // This computer's own preview began nothing and loaded nothing.
        assert!(rig.own.languages().is_empty());
        assert_eq!(rig.own.samples(), 0);
        // The recording's end ends the server's stream.
        drop(stream);
        assert_eq!(rig.server.ended(), 1);
    }

    #[test]
    fn a_recording_without_a_language_leaves_it_to_the_servers_model() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        let (sink, _) = kept();
        let _stream = rig.preview.begin(None, sink).expect("the server's");
        assert_eq!(
            rig.server.requests(),
            vec![StreamRequest { language: None }]
        );
    }

    #[test]
    fn with_a_server_the_preview_is_ready_whatever_this_computer_lacks() {
        let rig = rig();
        rig.own.make_unavailable(PreviewUnavailable::NoHelper);
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NoHelper));
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        assert_eq!(rig.preview.ready(), Ok(()));
        let (sink, _) = kept();
        assert!(rig.preview.begin(Some("en"), sink).is_some());
        assert_eq!(rig.server.requests().len(), 1);
        // The connection gone, what this computer lacks counts again.
        rig.link.gone();
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NoHelper));
    }

    #[test]
    fn a_server_that_does_not_show_words_leaves_the_preview_to_this_computer() {
        let rig = rig();
        // It has the model, but only to write text; and another one live.
        rig.link.connected(vec![
            offered(PREVIEW, false, true),
            offered("another-model", true, false),
        ]);
        let (sink, _) = kept();
        let _stream = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        assert!(rig.server.requests().is_empty());
        assert_eq!(rig.own.languages(), vec![Some("de".to_string())]);
        rig.own.make_unavailable(PreviewUnavailable::NotPrepared);
        assert_eq!(rig.preview.ready(), Err(PreviewUnavailable::NotPrepared));
    }

    #[test]
    fn a_server_that_begins_no_stream_hands_the_recording_to_this_computers_preview() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        // The connection went between the question and the stream.
        rig.server.refuse_to_start();
        let (sink, shown) = kept();
        let mut stream = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        stream.feed(&[0.0; 512]);
        assert_eq!(rig.own.languages(), vec![Some("de".to_string())]);
        assert_eq!(rig.own.samples(), 512);
        assert!(rig.own.show("Heute", ""));
        assert_eq!(
            *shown.lock().unwrap(),
            vec![("Heute".to_string(), String::new())]
        );
    }

    #[test]
    fn warming_up_again_and_letting_go_are_this_computers_previews_alone() {
        let rig = rig();
        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        rig.preview.rewarm();
        rig.preview.unload();
        assert_eq!(rig.own.rewarms(), 1);
        assert_eq!(rig.own.unloads(), 1);
        // The server holds its models itself.
        assert_eq!(rig.server.rewarms(), 0);
        assert_eq!(rig.server.unloads(), 0);
    }

    // DanyWhere: History says whether a DanyWhere server got a recording
    // (`history_versions::VersionStep::server`).
    #[test]
    fn a_preview_in_the_server_says_that_the_recording_goes_there_and_this_computers_does_not() {
        let rig = rig();
        let (sink, _shown) = kept();
        let own = rig
            .preview
            .begin(Some("de"), sink)
            .expect("the own preview");
        assert!(!own.through_server());
        drop(own);

        rig.link.connected(vec![offered(PREVIEW, true, false)]);
        let (sink, _shown) = kept();
        let stream = rig.preview.begin(Some("de"), sink).expect("the server's");
        assert!(stream.through_server());
    }

    #[test]
    fn a_servers_recognition_names_the_server_while_a_session_is_open() {
        let link = FakeLink::default();
        let runs = crate::recognition::testing::RecordingRuns::default();
        let recognition = ServerRecognition::new(Arc::new(runs), Arc::new(link.clone()));
        assert_eq!(recognition.name(), None);
        link.set();
        assert_eq!(recognition.name(), None);
        link.connected(vec![offered(TEXT, false, true)]);
        assert_eq!(recognition.name().as_deref(), Some(testing::SERVER_NAME));
        link.gone();
        assert_eq!(recognition.name(), None);
        link.connected(Vec::new());
        link.off();
        assert!(!recognition.wanted());
        assert_eq!(recognition.name(), None);
    }
}
