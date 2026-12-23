//! DanyWhere: the model a Sharplight server post-processes the dictations
//! with, chosen by the app itself once the server lets the person in (the
//! user's 253 a, 2026-12-11: Gemma 4 26B is the model of DanyWhere's server
//! for post-processing; sidecar
//! qa/2026-12-11_1644_auftrag-nachbearbeitung-ueber-den-server-ab-werk.md).
//!
//! As it comes, `server_post_processing` is off, and a tester on the
//! server's way was asked for free services or a subscription although the
//! server post-processes. The app asks [`apply`] whenever the link to the
//! server changes, as it does for the speech model (`server_model_choice`),
//! so the choice follows the unlock, a restart and a switch of the kind of
//! server to Sharplight, whatever is open.
//!
//! A choice of the person's is never overwritten: the setting is filled
//! only while it is off and was never set by the person
//! (`server_post_processing_chosen`), or names a model the server doesn't
//! offer (any more).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::post_process_place::ServerPostProcessing;
use crate::server_protocol::PostProcessOffer;
use crate::settings::AppSettings;
use crate::sharplight_server::ServerKind;

/// The model of a server's own that DanyWhere post-processes with where the
/// server offers it (the user's 253 a): Gemma 4 26B A4B, by the alias of
/// DanyWhere's server. It followed his prompt in 19 of his 20 dictations,
/// Gemma 4 12B in 15 to 16, and took 3.7 s against 6.6 s (sidecar
/// qa/2026-12-11_1525_auftrag-gemma-4-26b-auf-den-enterprise-server.md).
pub const PREFERRED_MODEL: &str = "gemma-4-26b-a4b";

/// The model the server post-processes with as it comes: [`PREFERRED_MODEL`]
/// where `offer` names it, else the first model it offers, else none.
pub fn preferred_model(offer: &PostProcessOffer) -> Option<&str> {
    offer
        .models
        .iter()
        .find(|model| model.id == PREFERRED_MODEL)
        .or_else(|| offer.models.first())
        .map(|model| model.id.as_str())
}

/// The person's choice of `server_post_processing` on one server: the
/// server by its kind and its host ([`server_key`]: what the connection
/// reaches, however the address was typed, without a port, a user, a
/// password, a path or a query, and without a scheme but for handing on
/// chosen without encryption, `ws://host` or `http://host`), and the value
/// chosen there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ServerChoice {
    pub kind: ServerKind,
    pub address: String,
    pub value: ServerPostProcessing,
}

/// At most this many servers keep a choice; the one left longest ago goes
/// first.
const CHOICES_KEPT: usize = 8;

/// What the person set `server_post_processing` to, by a click of theirs:
/// the value, and the note that it was theirs on the server in use, so the
/// app never fills it again there ([`apply`]).
pub fn set_by_person(settings: &mut AppSettings, value: ServerPostProcessing) {
    settings.server_post_processing = value;
    settings.server_post_processing_chosen = true;
    keep_current(settings);
}

/// Whether the person chose `server_post_processing` themselves for the
/// server the settings use now ([`set_by_person`]): a choice belongs to the
/// server it was made on, and [`follow_server`] keeps the note for the
/// server in use.
pub fn chosen_by_person(settings: &AppSettings) -> bool {
    settings.server_post_processing_chosen
}

/// A server as far as a choice for it goes: its kind, its host
/// ([`server_key`]) and whether its address is encrypted ([`encrypted`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Server {
    kind: ServerKind,
    key: String,
    encrypted: bool,
}

impl Server {
    /// The same server, however its address is written.
    fn is(&self, other: &Server) -> bool {
        self.kind == other.kind && self.key == other.key
    }
}

/// The server the settings use, as far as a choice for it goes.
fn server_of(settings: &AppSettings) -> Server {
    let address = match settings.server_kind {
        ServerKind::Sharplight => &settings.sharplight_address,
        ServerKind::Danywhere => &settings.server_address,
    };
    Server {
        kind: settings.server_kind,
        key: server_key(address),
        encrypted: encrypted(address),
    }
}

/// `address` read as the connection reads it: a DanyWhere server's address
/// without a scheme is `ws://`, as `danywhere-transcription`'s
/// `server_client::wire` dials it.
fn read(address: &str) -> Option<url::Url> {
    let address = address.trim();
    let url = if address.contains("://") {
        address.to_string()
    } else {
        format!("ws://{address}")
    };
    url::Url::parse(&url).ok()
}

/// The server an address reaches, as far as a choice for it goes: its
/// host, in lower case, read as the connection reads it ([`read`]). The
/// scheme and the port are left out, so http and https or another port on
/// the same host keep the choice (but see [`encrypted`]); a user and a
/// password before an `@`, a path, a query and a fragment never count and
/// are never kept. Empty where the address names no host.
pub fn server_key(address: &str) -> String {
    read(address)
        .and_then(|url| {
            url.host_str()
                .map(|host| host.trim_matches(['[', ']']).to_lowercase())
        })
        .unwrap_or_default()
}

/// Whether the connection to `address` is encrypted: `wss://` (a DanyWhere
/// server's) or `https://` (a Sharplight server's). An address without a
/// scheme is `ws://` ([`read`]), and one that doesn't read is none. The
/// same for every host, `localhost` and the local network included: a
/// change of the scheme is the person's, and choosing again takes one
/// click.
fn encrypted(address: &str) -> bool {
    read(address).is_some_and(|url| matches!(url.scheme(), "wss" | "https"))
}

/// Whether `choice` was made over an encrypted connection. A choice is kept
/// by its host alone, except handing on chosen without encryption, which
/// keeps the scheme before it ([`kept_address`]); an entry an earlier build
/// kept with its whole address says it by its scheme.
fn made_encrypted(choice: &ServerChoice) -> bool {
    !choice.address.contains("://") || encrypted(&choice.address)
}

/// The address a choice of `value` on the server `key` is kept under: the
/// host, and for handing on chosen without encryption the scheme without
/// it before the host (`ws://` for a DanyWhere server, `http://` for a
/// Sharplight server), so that it comes back over such an address
/// ([`held_back`]). Never a port, a user, a password, a path or a query.
fn kept_address(
    kind: ServerKind,
    key: &str,
    made_encrypted: bool,
    value: &ServerPostProcessing,
) -> String {
    // An IPv6 host keeps its brackets, so that it reads again.
    let host = if key.contains(':') {
        format!("[{key}]")
    } else {
        key.to_string()
    };
    if made_encrypted || *value != ServerPostProcessing::Forward {
        return host;
    }
    let scheme = match kind {
        ServerKind::Danywhere => "ws",
        ServerKind::Sharplight => "http",
    };
    format!("{scheme}://{host}")
}

/// Whether `value`, chosen over encryption or not (`made_encrypted`), is
/// held back on `server`: handing on, which sends the profile's provider's
/// key through the server, chosen over an encrypted connection, never goes
/// out over one without encryption until the person chooses it there. A
/// model of the server's own sends no key and is never held back.
fn held_back(value: &ServerPostProcessing, made_encrypted: bool, server: &Server) -> bool {
    *value == ServerPostProcessing::Forward && made_encrypted && !server.encrypted
}

/// Whether `choice` is what a server of its kind gets without a choice of
/// the person's ([`follow_server`] on the way to a server without one):
/// Off on a DanyWhere server. Off on a Sharplight server is no such value,
/// since the app fills a model in there ([`model_to_choose`]).
fn is_factorys(kind: ServerKind, value: &ServerPostProcessing) -> bool {
    kind == ServerKind::Danywhere && *value == ServerPostProcessing::Off
}

/// The choices as they are kept: each server by its key ([`server_key`],
/// with the scheme for handing on chosen without encryption,
/// [`kept_address`]), an entry an earlier build kept with its whole
/// address read anew (its last for a server counts), none for an address
/// without a host, and none that holds what the server gets anyway
/// ([`is_factorys`]). Whether anything changed.
pub fn tidy(settings: &mut AppSettings) -> bool {
    let before = settings.server_post_processing_choices.clone();
    let mut kept: Vec<ServerChoice> = Vec::new();
    for choice in &before {
        let key = server_key(&choice.address);
        kept.retain(|other| other.kind != choice.kind || server_key(&other.address) != key);
        if key.is_empty() || is_factorys(choice.kind, &choice.value) {
            continue;
        }
        kept.push(ServerChoice {
            kind: choice.kind,
            address: kept_address(choice.kind, &key, made_encrypted(choice), &choice.value),
            value: choice.value.clone(),
        });
    }
    let over = kept.len().saturating_sub(CHOICES_KEPT);
    kept.drain(..over);
    let changed = kept != before;
    settings.server_post_processing_choices = kept;
    changed
}

/// A setting stored before the note `server_post_processing_chosen` came
/// (2026-12-11): the app filled nothing in then, so a model of the
/// server's own or handing on that is set was the person's, on the server
/// set then. Called by the migrations only where the stored settings lack
/// the note; whether it changed anything.
pub fn note_from_before(settings: &mut AppSettings) -> bool {
    if settings.server_post_processing_chosen
        || settings.server_post_processing == ServerPostProcessing::Off
    {
        return false;
    }
    settings.server_post_processing_chosen = true;
    true
}

/// Notes `value` as the person's choice for `server`, made over encryption
/// or not (`made_encrypted`), in place of an earlier one for it.
fn keep_choice(
    settings: &mut AppSettings,
    server: &Server,
    value: ServerPostProcessing,
    made_encrypted: bool,
) {
    let choices = &mut settings.server_post_processing_choices;
    choices.retain(|choice| !is_for(choice, server));
    choices.push(ServerChoice {
        kind: server.kind,
        address: kept_address(server.kind, &server.key, made_encrypted, &value),
        value,
    });
    tidy(settings);
}

/// Notes what `settings` hold now as the person's choice on the server
/// they use, made over its connection as it is.
fn keep_current(settings: &mut AppSettings) {
    let server = server_of(settings);
    let value = settings.server_post_processing.clone();
    let encrypted = server.encrypted;
    keep_choice(settings, &server, value, encrypted);
}

/// Notes `before`'s choice for the server it used, as the person made it:
/// where the same value is kept for that server already, over the
/// connection it was made over then, else over the one `before` used.
fn keep_before(before: &AppSettings, after: &mut AppSettings) {
    let old = server_of(before);
    let value = before.server_post_processing.clone();
    let made = choice_for(before, &old)
        .filter(|(kept, _)| *kept == value)
        .map_or(old.encrypted, |(_, made)| made);
    keep_choice(after, &old, value, made);
}

fn is_for(choice: &ServerChoice, server: &Server) -> bool {
    choice.kind == server.kind && server_key(&choice.address) == server.key
}

/// The value the person chose on `server`, as `settings` keep it, and
/// whether it was chosen over an encrypted connection.
fn choice_for(settings: &AppSettings, server: &Server) -> Option<(ServerPostProcessing, bool)> {
    settings
        .server_post_processing_choices
        .iter()
        .find(|choice| is_for(choice, server))
        .map(|choice| (choice.value.clone(), made_encrypted(choice)))
}

/// After a change of the settings from `before` to `after`: where the
/// change names another server (another kind, another host: a sign-in
/// to another server), the person's choice for the old one is kept with
/// that server, and the new one's counts: its value comes back and the app
/// leaves it ([`model_to_choose`]); a server the person chose nothing on
/// has none, and the app may fill the setting for it; handing on to the
/// profile's provider is off there. Where the address of the same server
/// goes from encryption to none (`wss://` to `ws://`, `https://` to
/// `http://`), handing on chosen over encryption is off until the person
/// chooses it again or the address is encrypted again ([`held_back`],
/// [`forward_held_back`]); the other way, and another port, keep the
/// choice. A choice made in the same change is the new server's. The
/// switch "Use Server", a key or a sign-in to the same server change
/// nothing. A setting stored before choices had their server holds the
/// note alone: it is the choice of the server set then, and is kept with
/// it once the server changes. Called by every change of the settings
/// (`settings::update`), so a settings file loses nothing that wasn't
/// changed. The choices kept are tidied ([`tidy`]) with every change.
pub fn follow_server(before: &AppSettings, after: &mut AppSettings) {
    follow(before, after);
    tidy(after);
}

fn follow(before: &AppSettings, after: &mut AppSettings) {
    let old = server_of(before);
    let new = server_of(after);
    let chosen_now = after.server_post_processing_chosen
        && (!before.server_post_processing_chosen
            || after.server_post_processing_choices != before.server_post_processing_choices);
    if chosen_now {
        // Made with this change: the new server's, and the old one keeps
        // what it had, wherever in the change the choice was noted.
        if !old.is(&new) {
            let old_choice = choice_for(before, &old).or_else(|| {
                before
                    .server_post_processing_chosen
                    .then(|| (before.server_post_processing.clone(), old.encrypted))
            });
            after
                .server_post_processing_choices
                .retain(|choice| !is_for(choice, &old));
            if let Some((value, made)) = old_choice {
                keep_choice(after, &old, value, made);
            }
        }
        keep_current(after);
        return;
    }
    if old == new {
        return;
    }
    if before.server_post_processing_chosen {
        keep_before(before, after);
    }
    match choice_for(after, &new) {
        Some((value, made)) if !held_back(&value, made, &new) => {
            after.server_post_processing = value;
            after.server_post_processing_chosen = true;
        }
        None if old.is(&new) => {
            // The same server, its scheme changed, and nothing the person
            // chose kept for it (the app's model): it stays.
        }
        _ => {
            // What a server without a choice gets: Off, which the app
            // fills with a model of a Sharplight server's own. Another
            // server's model or handing on (which sends the text and the
            // provider's key) goes there only where the person chose it,
            // and handing on chosen over encryption not over a connection
            // without it.
            after.server_post_processing_chosen = false;
            after.server_post_processing = ServerPostProcessing::Off;
        }
    }
}

/// Whether handing on to the profile's provider, chosen on the server in
/// use over an encrypted connection, is off since the server's address has
/// no encryption ([`held_back`]), for the page Server to say why: it comes
/// back once the address is encrypted again, or the person chooses again.
pub fn forward_held_back(settings: &AppSettings) -> bool {
    let server = server_of(settings);
    !settings.server_post_processing_chosen
        && settings.server_post_processing == ServerPostProcessing::Off
        && choice_for(settings, &server)
            .is_some_and(|(value, made)| held_back(&value, made, &server))
}

/// The model the app chooses for post-processing now, by its id in the
/// server's offer, or `None` to leave the setting as it is. Only while the
/// settings use a Sharplight server (`sharplight_in_use`) and its link is
/// open (`offer`: what it offers now), and only where the setting can be
/// filled: it is off and was never set by the person, or it names a model
/// the server doesn't offer. Handing on to the profile's provider was the
/// person's choice and stays.
pub fn model_to_choose(settings: &AppSettings, offer: Option<&PostProcessOffer>) -> Option<String> {
    crate::sharplight_server::sharplight_in_use(settings)?;
    let offer = offer?;
    let fillable = match &settings.server_post_processing {
        ServerPostProcessing::Off => !chosen_by_person(settings),
        ServerPostProcessing::Model { id } => !offer.models.iter().any(|model| &model.id == id),
        ServerPostProcessing::Forward => false,
    };
    if !fillable {
        return None;
    }
    preferred_model(offer).map(str::to_string)
}

/// Chooses the model [`model_to_choose`] names, in `settings`: the setting
/// names it, and where it was off, the defaults become usable as a finished
/// setup makes them (`post_process_setup::make_usable_unasked`: the factory
/// prompt active where none is, "On Request" where they never
/// post-processed, unless that would replace a workflow a person changed),
/// so the same dictations are post-processed as after a setup on the page
/// "Improve your texts". `Ok(Some(id))` with the model chosen, `Ok(None)`
/// where the setting stays.
pub fn apply(
    settings: &mut AppSettings,
    offer: Option<&PostProcessOffer>,
) -> Result<Option<String>, String> {
    let Some(id) = model_to_choose(settings, offer) else {
        return Ok(None);
    };
    let mut next = settings.clone();
    if next.server_post_processing == ServerPostProcessing::Off {
        crate::post_process_setup::make_usable_unasked(&mut next)?;
    }
    next.server_post_processing = ServerPostProcessing::Model { id: id.clone() };
    *settings = next;
    Ok(Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post_process_setup::with_defaults;
    use crate::server_protocol::OfferedLlm;
    use crate::settings::PostProcessMode;

    /// DanyWhere's server as it offers its chat models on 2026-12-11.
    const TODAY: [&str; 2] = ["gemma-4-12b", "gemma-4-26b-a4b"];

    fn offering(ids: &[&str]) -> PostProcessOffer {
        PostProcessOffer {
            models: ids
                .iter()
                .map(|id| OfferedLlm { id: id.to_string() })
                .collect(),
            ..PostProcessOffer::default()
        }
    }

    /// Settings on the server's way: a Sharplight server in use, the
    /// setting `server_post_processing` as it comes.
    fn on_the_server() -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.server_enabled = true;
        settings.sharplight_address = "https://api.danywhere.net/v1".to_string();
        settings
    }

    fn model(id: &str) -> ServerPostProcessing {
        ServerPostProcessing::Model { id: id.to_string() }
    }

    /// The defaults' active prompts, by their ids.
    fn active_prompts(settings: &AppSettings) -> Vec<String> {
        crate::prompt_library::requested(&with_defaults(settings))
            .iter()
            .map(|prompt| prompt.id.clone())
            .collect()
    }

    #[test]
    fn gemma_26b_is_preferred_where_the_server_offers_it() {
        assert_eq!(preferred_model(&offering(&TODAY)), Some(PREFERRED_MODEL));
        assert_eq!(
            preferred_model(&offering(&["gemma-4-26b-a4b", "gemma-4-12b"])),
            Some(PREFERRED_MODEL)
        );
    }

    #[test]
    fn else_the_first_model_the_server_offers() {
        assert_eq!(
            preferred_model(&offering(&["gemma-4-12b", "another"])),
            Some("gemma-4-12b")
        );
        assert_eq!(preferred_model(&offering(&[])), None);
    }

    #[test]
    fn a_setting_never_set_is_filled_with_gemma_26b() {
        let settings = on_the_server();
        assert_eq!(settings.server_post_processing, ServerPostProcessing::Off);
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&TODAY))).as_deref(),
            Some(PREFERRED_MODEL)
        );
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&["gemma-4-12b"]))).as_deref(),
            Some("gemma-4-12b")
        );
    }

    #[test]
    fn applying_it_sets_the_model() {
        let mut settings = on_the_server();
        let chosen = apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        assert_eq!(chosen.as_deref(), Some(PREFERRED_MODEL));
        assert_eq!(settings.server_post_processing, model(PREFERRED_MODEL));
        // Not the person's choice: a model gone later is replaced again.
        assert!(!settings.server_post_processing_chosen);
        assert_eq!(apply(&mut settings, Some(&offering(&TODAY))), Ok(None));
    }

    #[test]
    fn the_same_dictations_post_process_as_after_a_setup_on_the_page() {
        // As it comes no prompt is active, and a dictation that asks for
        // post-processing would fail for want of one.
        let mut settings = on_the_server();
        assert!(active_prompts(&settings).is_empty());
        let mut set_up = settings.clone();
        crate::post_process_setup::make_usable(&mut set_up).expect("usable");

        apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        let layer = with_defaults(&settings);
        assert_eq!(active_prompts(&settings), active_prompts(&set_up));
        assert!(!active_prompts(&settings).is_empty());
        assert_eq!(
            layer.post_process_mode,
            with_defaults(&set_up).post_process_mode
        );
        // "On Request": a dictation that asks post-processes, another one
        // doesn't, as after a setup.
        assert!(layer.post_process_mode.post_processes(true));
        assert!(!layer.post_process_mode.post_processes(false));
    }

    #[test]
    fn defaults_that_never_post_processed_do_on_request_as_after_a_setup() {
        let mut settings = on_the_server();
        crate::profile_layers::set_value(
            &mut settings,
            &crate::profile_layers::Scope::Defaults,
            "post_process_mode",
            serde_json::to_value(PostProcessMode::Never).unwrap(),
        )
        .unwrap();
        apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        assert_eq!(
            with_defaults(&settings).post_process_mode,
            PostProcessMode::WithInstructionKey
        );
    }

    #[test]
    fn off_set_by_the_person_stays_off() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, ServerPostProcessing::Off);
        assert!(settings.server_post_processing_chosen);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
        let before = serde_json::to_value(&settings).unwrap();
        assert_eq!(apply(&mut settings, Some(&offering(&TODAY))), Ok(None));
        assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    }

    #[test]
    fn a_model_the_server_offers_stays_whoever_chose_it() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, model("gemma-4-12b"));
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
        // Also one the app chose once.
        settings.server_post_processing_chosen = false;
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn a_model_the_server_no_longer_offers_is_replaced() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, model("gemma-3-27b"));
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&TODAY))).as_deref(),
            Some(PREFERRED_MODEL)
        );
        // Only the model: the prompts stay as the person left them.
        let prompts = active_prompts(&settings);
        apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        assert_eq!(settings.server_post_processing, model(PREFERRED_MODEL));
        assert_eq!(active_prompts(&settings), prompts);
    }

    #[test]
    fn handing_on_stays() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, ServerPostProcessing::Forward);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn nothing_without_an_open_link_or_a_model_on_offer() {
        let settings = on_the_server();
        assert_eq!(model_to_choose(&settings, None), None);
        assert_eq!(model_to_choose(&settings, Some(&offering(&[]))), None);
        // A model gone while the link is down stays until it is open again.
        let mut gone = on_the_server();
        gone.server_post_processing = model("gemma-3-27b");
        assert_eq!(model_to_choose(&gone, None), None);
    }

    #[test]
    fn nothing_without_a_sharplight_server_in_use() {
        let mut danywhere = on_the_server();
        danywhere.server_kind = ServerKind::Danywhere;
        assert_eq!(model_to_choose(&danywhere, Some(&offering(&TODAY))), None);
        let mut switched_off = on_the_server();
        switched_off.server_enabled = false;
        assert_eq!(
            model_to_choose(&switched_off, Some(&offering(&TODAY))),
            None
        );
    }

    #[test]
    fn switching_the_kind_to_sharplight_fills_it() {
        let mut settings = on_the_server();
        settings.server_kind = ServerKind::Danywhere;
        assert_eq!(apply(&mut settings, Some(&offering(&TODAY))), Ok(None));
        settings.server_kind = ServerKind::Sharplight;
        assert_eq!(
            apply(&mut settings, Some(&offering(&TODAY))),
            Ok(Some(PREFERRED_MODEL.to_string()))
        );
    }

    #[test]
    fn the_setting_reads_without_the_note_as_never_set() {
        let mut stored = serde_json::to_value(on_the_server()).unwrap();
        stored
            .as_object_mut()
            .unwrap()
            .remove("server_post_processing_chosen");
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert!(!settings.server_post_processing_chosen);
    }

    // ---- A choice belongs to the server it was made on -----------------------

    use crate::settings::testing::MemoryFile;

    fn chosen(file: &MemoryFile) -> bool {
        crate::settings::load(file).server_post_processing_chosen
    }

    /// A file on the service whose person turned post-processing on the
    /// server off by a click.
    fn turned_off_by_the_person() -> MemoryFile {
        let file = MemoryFile::default();
        crate::settings::update(&file, |settings| {
            *settings = on_the_server();
            set_by_person(settings, ServerPostProcessing::Off);
            Ok(())
        })
        .expect("stored");
        file
    }

    #[test]
    fn a_choice_stays_while_the_server_does() {
        let file = turned_off_by_the_person();
        for change in [
            (|s: &mut AppSettings| s.server_enabled = false) as fn(&mut AppSettings),
            |s| s.server_enabled = true,
            |s| s.word_list_llm_check = true,
            |s| s.sharplight_address = " https://api.danywhere.net/v1/ ".to_string(),
        ] {
            crate::settings::update(&file, |settings| {
                change(settings);
                Ok(())
            })
            .expect("stored");
            assert!(chosen(&file));
        }
        let settings = crate::settings::load(&file);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn signed_in_to_another_server_the_old_choice_no_longer_counts() {
        for (name, change) in [
            (
                "another Sharplight server",
                (|s: &mut AppSettings| {
                    s.sharplight_address = "https://sharplight.example/v1".to_string()
                }) as fn(&mut AppSettings),
            ),
            ("a DanyWhere server instead", |s| {
                s.server_kind = ServerKind::Danywhere;
                s.server_address = "wss://server.example:8443".to_string();
            }),
        ] {
            let file = turned_off_by_the_person();
            crate::settings::update(&file, |settings| {
                change(settings);
                Ok(())
            })
            .expect("stored");
            assert!(!chosen(&file), "{name}");
        }
        // On the other Sharplight server the app fills the model in.
        let file = turned_off_by_the_person();
        crate::settings::update(&file, |settings| {
            settings.sharplight_address = "https://sharplight.example/v1".to_string();
            Ok(())
        })
        .expect("stored");
        let settings = crate::settings::load(&file);
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&TODAY))).as_deref(),
            Some(PREFERRED_MODEL)
        );
    }

    #[test]
    fn handing_on_stays_behind_with_the_server_it_was_chosen_on() {
        let file = MemoryFile::default();
        change(&file, |settings| {
            *settings = on_the_server();
            settings.server_kind = ServerKind::Danywhere;
            settings.server_address = "wss://one.example:8443".to_string();
            set_by_person(settings, ServerPostProcessing::Forward);
        });
        change(&file, |settings| {
            settings.server_address = "wss://two.example:8443".to_string();
        });
        let settings = crate::settings::load(&file);
        assert_eq!(settings.server_post_processing, ServerPostProcessing::Off);
        assert!(!chosen(&file));
        // Back on the first server it counts again.
        change(&file, |settings| {
            settings.server_address = "wss://one.example:8443".to_string();
        });
        let settings = crate::settings::load(&file);
        assert_eq!(
            settings.server_post_processing,
            ServerPostProcessing::Forward
        );
        assert!(chosen(&file));
    }

    #[test]
    fn a_choice_made_with_the_change_of_server_is_the_new_servers() {
        // Never chosen before: the choice that comes with the new address
        // is the new server's.
        let file = MemoryFile::default();
        crate::settings::update(&file, |settings| {
            *settings = on_the_server();
            Ok(())
        })
        .expect("stored");
        crate::settings::update(&file, |settings| {
            settings.sharplight_address = "https://sharplight.example/v1".to_string();
            set_by_person(settings, ServerPostProcessing::Off);
            Ok(())
        })
        .expect("stored");
        assert!(chosen(&file));
    }

    fn change(file: &MemoryFile, change: impl FnOnce(&mut AppSettings)) {
        crate::settings::update(file, |settings| {
            change(settings);
            Ok(())
        })
        .expect("stored");
    }

    #[test]
    fn back_on_the_server_it_was_made_on_the_choice_counts_again() {
        // The kind away and back: the person's Off stays, and the app
        // fills nothing in.
        let file = turned_off_by_the_person();
        change(&file, |s| s.server_kind = ServerKind::Danywhere);
        change(&file, |s| s.server_kind = ServerKind::Sharplight);
        assert!(chosen(&file));
        let settings = crate::settings::load(&file);
        assert_eq!(settings.server_post_processing, ServerPostProcessing::Off);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn a_model_the_app_filled_in_on_another_server_gives_way_to_the_choice_back_home() {
        // Signed in to another Sharplight server, where the app fills the
        // model in; back on the first one, the person's Off is what counts.
        let file = turned_off_by_the_person();
        change(&file, |s| {
            s.sharplight_address = "https://sharplight.example/v1".to_string()
        });
        change(&file, |s| {
            apply(s, Some(&offering(&TODAY))).expect("applies");
        });
        assert_eq!(
            crate::settings::load(&file).server_post_processing,
            model(PREFERRED_MODEL)
        );
        change(&file, |s| {
            s.sharplight_address = "https://api.danywhere.net/v1".to_string()
        });
        let settings = crate::settings::load(&file);
        assert!(chosen(&file));
        assert_eq!(settings.server_post_processing, ServerPostProcessing::Off);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn a_choice_on_each_of_two_servers_stays_with_each() {
        let file = turned_off_by_the_person();
        change(&file, |s| {
            s.sharplight_address = "https://sharplight.example/v1".to_string();
        });
        change(&file, |s| set_by_person(s, model("gemma-4-12b")));
        change(&file, |s| {
            s.sharplight_address = "https://api.danywhere.net/v1".to_string()
        });
        assert_eq!(
            crate::settings::load(&file).server_post_processing,
            ServerPostProcessing::Off
        );
        change(&file, |s| {
            s.sharplight_address = "https://sharplight.example/v1".to_string()
        });
        assert!(chosen(&file));
        assert_eq!(
            crate::settings::load(&file).server_post_processing,
            model("gemma-4-12b")
        );
    }

    #[test]
    fn a_choice_stored_before_choices_had_their_server_is_the_one_set_then() {
        // A file of an older build: the note alone, no server beside it.
        let mut stored = serde_json::to_value({
            let mut settings = on_the_server();
            settings.server_post_processing_chosen = true;
            settings
        })
        .expect("json");
        stored
            .as_object_mut()
            .expect("object")
            .remove("server_post_processing_choices");
        let file = MemoryFile::holding(stored);
        assert!(chosen(&file));
        change(&file, |s| {
            s.sharplight_address = "https://sharplight.example/v1".to_string()
        });
        assert!(!chosen(&file));
        change(&file, |s| {
            s.sharplight_address = "https://api.danywhere.net/v1".to_string()
        });
        assert!(chosen(&file));
        let settings = crate::settings::load(&file);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn a_stored_choice_is_kept_as_it_was() {
        let mut stored = on_the_server();
        set_by_person(&mut stored, ServerPostProcessing::Off);
        let file = MemoryFile::holding(serde_json::to_value(&stored).expect("json"));
        assert!(chosen(&file));
        assert_eq!(
            model_to_choose(&crate::settings::load(&file), Some(&offering(&TODAY))),
            None
        );
    }

    // ---- The same server, however its address is written ---------------------

    /// The person's Off on a DanyWhere server at `address`.
    fn danywhere_choice_at(address: &str, value: ServerPostProcessing) -> MemoryFile {
        let file = MemoryFile::default();
        change(&file, |settings| {
            *settings = on_the_server();
            settings.server_kind = ServerKind::Danywhere;
            settings.server_address = address.to_string();
            set_by_person(settings, value);
        });
        file
    }

    #[test]
    fn the_same_server_written_differently_keeps_the_choice() {
        for (from, to) in [
            ("server.example:8443", "ws://server.example:8443"),
            ("ws://server.example:8443", "wss://server.example:8443/"),
            ("wss://server.example:8443", "wss://Server.Example:9443"),
            ("wss://server.example", "wss://anna:secret@server.example"),
        ] {
            let file = danywhere_choice_at(from, ServerPostProcessing::Forward);
            change(&file, |settings| settings.server_address = to.to_string());
            assert!(chosen(&file), "{from} -> {to}");
            assert_eq!(
                crate::settings::load(&file).server_post_processing,
                ServerPostProcessing::Forward,
                "{from} -> {to}"
            );
        }
        // A Sharplight server from http to https, or on another port.
        for to in [
            "https://api.danywhere.net/v1",
            "http://api.danywhere.net:8080/v1",
        ] {
            let file = turned_off_by_the_person();
            change(&file, |s| s.sharplight_address = to.to_string());
            assert!(chosen(&file), "{to}");
        }
    }

    #[test]
    fn another_host_is_another_server_however_it_is_written() {
        for (from, to) in [
            ("server.example:8443", "ws://other.example:8443"),
            ("wss://server.example", "wss://server.example.other.example"),
            ("wss://server.example", "wss://server.example@other.example"),
        ] {
            let file = danywhere_choice_at(from, ServerPostProcessing::Forward);
            change(&file, |settings| settings.server_address = to.to_string());
            assert!(!chosen(&file), "{from} -> {to}");
            assert_eq!(
                crate::settings::load(&file).server_post_processing,
                ServerPostProcessing::Off,
                "{from} -> {to}"
            );
        }
    }

    // ---- Handing on, and a connection without encryption ---------------------

    fn stored_value(file: &MemoryFile) -> ServerPostProcessing {
        crate::settings::load(file).server_post_processing
    }

    #[test]
    fn handing_on_chosen_over_encryption_is_off_once_the_address_has_none() {
        // Handing on sends the profile's key: chosen over wss://, it never
        // goes out over ws:// (or an address without a scheme, which is
        // ws://) until the person chooses it there.
        for (from, to) in [
            ("wss://server.example", "ws://server.example"),
            ("wss://server.example:8443", "server.example:8443"),
            ("wss://server.example", "ws://server.example:9000"),
            ("wss://127.0.0.1:8443", "ws://127.0.0.1:8443"),
            ("wss://[::1]:8443", "ws://[::1]:8443"),
        ] {
            let file = danywhere_choice_at(from, ServerPostProcessing::Forward);
            change(&file, |s| s.server_address = to.to_string());
            assert_eq!(
                stored_value(&file),
                ServerPostProcessing::Off,
                "{from} -> {to}"
            );
            assert!(!chosen(&file), "{from} -> {to}");
            assert!(
                forward_held_back(&crate::settings::load(&file)),
                "{from} -> {to}"
            );
        }
    }

    #[test]
    fn handing_on_held_back_comes_back_with_encryption() {
        let file = danywhere_choice_at("wss://server.example", ServerPostProcessing::Forward);
        change(&file, |s| {
            s.server_address = "ws://server.example".to_string()
        });
        // Another port without encryption holds it back still.
        change(&file, |s| {
            s.server_address = "ws://server.example:81".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Off);
        change(&file, |s| {
            s.server_address = "wss://server.example".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Forward);
        assert!(chosen(&file));
        assert!(!forward_held_back(&crate::settings::load(&file)));
    }

    #[test]
    fn handing_on_held_back_ends_with_a_choice_of_the_person_s() {
        let file = danywhere_choice_at("wss://server.example", ServerPostProcessing::Forward);
        change(&file, |s| {
            s.server_address = "ws://server.example".to_string()
        });
        change(&file, |s| set_by_person(s, ServerPostProcessing::Forward));
        assert_eq!(stored_value(&file), ServerPostProcessing::Forward);
        assert!(!forward_held_back(&crate::settings::load(&file)));
        let file = danywhere_choice_at("wss://server.example", ServerPostProcessing::Forward);
        change(&file, |s| {
            s.server_address = "ws://server.example".to_string()
        });
        change(&file, |s| set_by_person(s, ServerPostProcessing::Off));
        assert!(!forward_held_back(&crate::settings::load(&file)));
        // Off chosen over ws:// is Off over wss:// too.
        change(&file, |s| {
            s.server_address = "wss://server.example".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Off);
    }

    #[test]
    fn handing_on_chosen_without_encryption_stays_with_it_or_without() {
        for (from, to) in [
            ("ws://server.example", "wss://server.example"),
            ("ws://server.example", "ws://server.example:9000"),
            ("server.example", "ws://server.example"),
            ("wss://server.example", "wss://server.example:9443"),
        ] {
            let file = danywhere_choice_at(from, ServerPostProcessing::Forward);
            change(&file, |s| s.server_address = to.to_string());
            assert_eq!(
                stored_value(&file),
                ServerPostProcessing::Forward,
                "{from} -> {to}"
            );
            assert!(chosen(&file), "{from} -> {to}");
            assert!(!forward_held_back(&crate::settings::load(&file)));
        }
    }

    #[test]
    fn handing_on_chosen_without_encryption_comes_back_from_another_server() {
        let file = danywhere_choice_at("ws://server.example", ServerPostProcessing::Forward);
        change(&file, |s| {
            s.server_address = "wss://other.example".to_string()
        });
        change(&file, |s| {
            s.server_address = "ws://server.example".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Forward);
        // Chosen over wss://, it comes back there and not over ws://.
        let file = danywhere_choice_at("wss://server.example", ServerPostProcessing::Forward);
        change(&file, |s| {
            s.server_address = "wss://other.example".to_string()
        });
        change(&file, |s| {
            s.server_address = "ws://server.example".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Off);
        assert!(forward_held_back(&crate::settings::load(&file)));
        change(&file, |s| {
            s.server_address = "wss://other.example".to_string()
        });
        change(&file, |s| {
            s.server_address = "wss://server.example".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Forward);
    }

    #[test]
    fn an_ipv6_server_keeps_its_choice_while_another_is_used() {
        for (address, value) in [
            ("wss://[::1]:8443", ServerPostProcessing::Forward),
            ("ws://[::1]:8443", ServerPostProcessing::Forward),
            ("wss://[fd00::5]", model("gemma-4-12b")),
        ] {
            let file = danywhere_choice_at(address, value.clone());
            change(&file, |s| {
                s.server_address = "wss://other.example".to_string()
            });
            change(&file, |s| s.server_address = address.to_string());
            assert_eq!(stored_value(&file), value, "{address}");
            assert!(chosen(&file), "{address}");
        }
    }

    #[test]
    fn a_model_of_the_server_s_own_stays_without_encryption() {
        // No key goes along with it, so the scheme changes nothing.
        let file = danywhere_choice_at("wss://server.example", model("gemma-4-12b"));
        change(&file, |s| {
            s.server_address = "ws://server.example".to_string()
        });
        assert_eq!(stored_value(&file), model("gemma-4-12b"));
        assert!(!forward_held_back(&crate::settings::load(&file)));
    }

    #[test]
    fn a_sharplight_server_from_https_to_http_holds_handing_on_back_too() {
        let file = MemoryFile::default();
        change(&file, |s| {
            *s = on_the_server();
            set_by_person(s, ServerPostProcessing::Forward);
        });
        change(&file, |s| {
            s.sharplight_address = "http://api.danywhere.net/v1".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Off);
        assert!(forward_held_back(&crate::settings::load(&file)));
        change(&file, |s| {
            s.sharplight_address = "https://api.danywhere.net/v1".to_string()
        });
        assert_eq!(stored_value(&file), ServerPostProcessing::Forward);
    }

    #[test]
    fn handing_on_kept_for_a_server_says_whether_it_was_chosen_without_encryption() {
        let file = danywhere_choice_at(
            "ws://one.example:81/x?token=abc",
            ServerPostProcessing::Forward,
        );
        change(&file, |s| {
            s.server_address = "wss://two.example".to_string()
        });
        let settings = crate::settings::load(&file);
        let kept: Vec<&str> = settings
            .server_post_processing_choices
            .iter()
            .map(|choice| choice.address.as_str())
            .collect();
        assert_eq!(kept, ["ws://one.example"]);
        let mut again = settings.clone();
        assert!(!tidy(&mut again));
    }

    #[test]
    fn a_model_stored_before_the_note_counts_as_chosen_on_the_server_set_then() {
        for value in [model("gemma-4-12b"), ServerPostProcessing::Forward] {
            let mut stored = serde_json::to_value({
                let mut settings = on_the_server();
                settings.server_post_processing = value.clone();
                settings
            })
            .expect("json");
            let object = stored.as_object_mut().expect("object");
            object.remove("server_post_processing_chosen");
            object.remove("server_post_processing_choices");
            let file = MemoryFile::holding(stored);
            assert!(chosen(&file), "{value:?}");
            // So the app fills nothing in over it, and it goes with its
            // server and comes back with it.
            change(&file, |s| {
                s.sharplight_address = "https://sharplight.example/v1".to_string()
            });
            assert!(!chosen(&file), "{value:?}");
            change(&file, |s| {
                s.sharplight_address = "https://api.danywhere.net/v1".to_string()
            });
            assert!(chosen(&file), "{value:?}");
            assert_eq!(crate::settings::load(&file).server_post_processing, value);
        }
    }

    // ---- What the settings file keeps of earlier servers ---------------------

    fn stored_text(file: &MemoryFile) -> String {
        file.stored().expect("stored").to_string()
    }

    #[test]
    fn a_kept_server_holds_neither_a_password_nor_a_token() {
        let file = danywhere_choice_at(
            "wss://anna:geheim@one.example:8443/annaspfad?token=abc123#x",
            ServerPostProcessing::Forward,
        );
        change(&file, |s| {
            s.server_address = "wss://two.example:8443".to_string()
        });
        let text = stored_text(&file);
        for secret in ["anna", "geheim", "token=", "abc123", "annaspfad"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        // And the choice still comes back with its server.
        change(&file, |s| {
            s.server_address = "wss://one.example".to_string()
        });
        assert!(chosen(&file));
    }

    #[test]
    fn a_server_whose_choice_is_the_factorys_anyway_is_not_kept() {
        // Off on a DanyWhere server is what it gets without a choice.
        let file = danywhere_choice_at("wss://one.example", ServerPostProcessing::Off);
        change(&file, |s| {
            s.server_address = "wss://two.example".to_string()
        });
        let text = stored_text(&file);
        assert!(!text.contains("one.example"), "{text}");
        // Back there it is Off, as it was.
        change(&file, |s| {
            s.server_address = "wss://one.example".to_string()
        });
        assert_eq!(
            crate::settings::load(&file).server_post_processing,
            ServerPostProcessing::Off
        );
        // Off on a Sharplight server is the person's (the app would fill a
        // model in) and stays.
        let file = turned_off_by_the_person();
        change(&file, |s| {
            s.sharplight_address = "https://sharplight.example/v1".to_string()
        });
        assert!(stored_text(&file).contains("api.danywhere.net"));
    }

    #[test]
    fn choices_kept_by_an_earlier_build_are_tidied_at_the_load() {
        let mut stored = serde_json::to_value(on_the_server()).expect("json");
        stored["server_post_processing_choices"] = serde_json::json!([
            { "kind": "danywhere", "address": "wss://anna:geheim@one.example:8443", "value": { "kind": "forward" } },
            { "kind": "sharplight", "address": "https://two.example/v1?key=abc123", "value": { "kind": "off" } },
            { "kind": "danywhere", "address": "wss://three.example", "value": { "kind": "off" } },
        ]);
        let file = MemoryFile::holding(stored);
        let settings = crate::settings::load(&file);
        let kept: Vec<(ServerKind, String)> = settings
            .server_post_processing_choices
            .iter()
            .map(|choice| (choice.kind, choice.address.clone()))
            .collect();
        assert_eq!(
            kept,
            vec![
                (ServerKind::Danywhere, "one.example".to_string()),
                (ServerKind::Sharplight, "two.example".to_string()),
            ]
        );
        let text = stored_text(&file);
        for secret in ["anna", "geheim", "abc123", "three.example"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}
