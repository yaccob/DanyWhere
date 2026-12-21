use std::sync::{Arc, PoisonError};
use std::time::Duration;

use danywhere_core::post_process_place::ServerOffer;
use danywhere_core::server_protocol::{Limits, Refused};
use danywhere_core::sharplight_server::{post_process_offer_of, ListedModel};
use danywhere_core::speech_model_map::SpeechModelMap;
use danywhere_core::speech_server::ServerDown;
use log::info;
use tokio::sync::watch;

use super::clock::LinkClock;
use super::model_list::ask_models;
use super::rhythm::{forgotten_at, wait_after, Rhythm};
use super::{
    ask_map, down_of, known, no_map, BearerFault, Shared, SharplightClient, SharplightTarget,
    Status,
};
use crate::server_client::{Down, Hello, LinkState};

/// What a server the link is in `state` with post-processes with, by its
/// host; `None` while it reaches none.
pub(super) fn offer_in(state: &LinkState) -> Option<ServerOffer> {
    match state {
        LinkState::Connected(hello) => Some(ServerOffer {
            server: hello.server.clone(),
            post_process: hello.post_process.clone(),
        }),
        _ => None,
    }
}

/// The map a server's file gave: where the file is, the map, and the file
/// as read, which the kept offer holds.
struct ReadMap {
    at: String,
    map: Arc<SpeechModelMap>,
    raw: String,
}

/// The state of a link connected to `target`, whose list named `listed`,
/// read through `map` (the server's, else the app's own): the hello, the
/// names, and the map as far as the server lists its models.
fn connected_with(
    target: &SharplightTarget,
    listed: &[ListedModel],
    map: Option<&ReadMap>,
) -> (LinkState, Vec<String>, Arc<SpeechModelMap>) {
    // The map knows the server's models by the names its list gives; the
    // kinds are the post-processing's.
    let names: Vec<String> = listed.iter().map(|model| model.name.clone()).collect();
    let offered = Arc::new(match map {
        Some(read) => read.map.offered(&names),
        None => SpeechModelMap::built_in().offered(&names),
    });
    let hello = Hello {
        server: target.endpoint.host().to_string(),
        version: String::new(),
        models: offered.offer(),
        limits: Limits::default(),
        // DanyWhere (user, 2026-12-11, 225 b): its chat models post-process
        // as a DanyWhere server's own models do.
        post_process: post_process_offer_of(listed),
    };
    (LinkState::Connected(hello), names, offered)
}

/// The state of a link whose sign-in has ended: refused, as a server that
/// doesn't take it says, with the sign-in's fault.
fn end_sign_in(status: &mut Status) {
    status.state = LinkState::Down(down_of(BearerFault::Expired));
    status.fault = Some(BearerFault::Expired);
    status.set_aside = false;
    status.listed.clear();
    status.map = no_map();
}

/// Puts the link where it was before the failure that `forgotten_at` is
/// about, as a start with the kept offer does: connected with what `target`
/// offered last, and not asked yet.
fn forget_failure(client: &SharplightClient, target: &SharplightTarget, map: Option<&ReadMap>) {
    let Some(known) = client.0.known.of(&target.fingerprint()) else {
        return;
    };
    let (state, names, offered) = connected_with(target, &known.listed, map);
    client.0.status.send_modify(|status| {
        *status = Status {
            state,
            listed: names,
            map: offered,
            reached_anew: true,
            // A dictation that starts at this moment still waits.
            use_waits: status.use_waits,
            ..Status::off()
        };
    });
    info!(
        "Nothing asks the Sharplight server at {} any more; its last offer counts again \
         until a dictation starts or someone looks",
        target.endpoint.host()
    );
}

/// The link's task: asks the server that is set for its model list when
/// there is a reason (see the module's doc), until every clone of the
/// client is dropped.
pub(super) async fn poll(
    shared: std::sync::Weak<Shared>,
    mut targets: watch::Receiver<Option<SharplightTarget>>,
    rhythm: Rhythm,
) {
    let Some((mut wishes, clock)) = shared
        .upgrade()
        .map(|shared| (shared.wish.subscribe(), shared.clock.clone()))
    else {
        return;
    };
    // The target the link's state is of.
    let mut asked: Option<SharplightTarget> = None;
    // The last map the server's file gave, and when the file was last
    // asked for.
    let mut map: Option<ReadMap> = None;
    let mut map_asked: Option<std::time::Instant> = None;
    // Whether the link asks now, or only takes in what changed.
    let mut ask = true;
    // When the link looks at the sign-in's dates next.
    let mut sign_in_due = clock.now() + rhythm.sign_in_check;
    loop {
        clock.wakes();
        let target = targets.borrow_and_update().clone();
        let Some(client) = shared.upgrade().map(SharplightClient) else {
            return;
        };
        let mut forget = None;
        let wait = match target {
            None => {
                asked = None;
                client.0.status.send_replace(Status::off());
                None
            }
            Some(target) => {
                if asked.as_ref() != Some(&target) {
                    // Another server's file is no map of this one.
                    if map.as_ref().map(|read| read.at.as_str())
                        != Some(target.endpoint.speech_models().as_str())
                    {
                        map = None;
                        map_asked = None;
                    }
                    asked = Some(target.clone());
                    ask = !take_known(&client, &target, &mut map, &mut map_asked);
                }
                if ask {
                    // This ask meets whatever was wished before it.
                    client.0.wish.send_replace(None);
                    wishes.borrow_and_update();
                    client.0.status.send_if_modified(|status| {
                        status.asking = true;
                        false
                    });
                    let changed =
                        ask_once(&client, &target, &targets, &mut map, &mut map_asked).await;
                    // A target changed meanwhile: what came back is the
                    // old one's, and a wait for it waits for the next ask.
                    if changed {
                        client.0.status.send_if_modified(|status| {
                            status.asking = false;
                            false
                        });
                        continue;
                    }
                }
                let known = client.0.known.of(&target.fingerprint()).is_some();
                let used = *client.0.used.lock().unwrap_or_else(PoisonError::into_inner);
                let status = client.0.status.borrow();
                forget = forgotten_at(&rhythm, &status, known, used);
                Some(wait_after(&rhythm, &status, known, used))
            }
        };
        drop(client);
        ask = false;
        let Some(wait) = wait else {
            // A test that moves the clock learns that the link waits for
            // nothing but its target.
            let pokes = clock.pokes();
            if !targets.has_changed().unwrap_or(true) {
                clock.rests(pokes, None, None);
            }
            tokio::select! {
                changed = targets.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    ask = true;
                }
                _ = clock.poked_after(pokes) => {}
            }
            continue;
        };
        let last = shared
            .upgrade()
            .and_then(|shared| shared.status.borrow().asked_at);
        // Whether the last ask is older than `at_most`; never asked counts
        // as old.
        let older = |at_most: Duration| last.is_none_or(|at| clock.since(at) >= at_most);
        let due = wait.map(|wait| {
            let since = last.map_or(Duration::ZERO, |at| clock.since(at));
            clock.now() + wait.saturating_sub(since)
        });
        loop {
            // A test that moves the clock learns that the link waits for
            // nothing but it, its target and wishes, and until when.
            let pokes = clock.pokes();
            let next = [due, forget, Some(sign_in_due)].into_iter().flatten().min();
            let pending = targets.has_changed().unwrap_or(true)
                || wishes.has_changed().unwrap_or(true)
                || next.is_some_and(|next| next <= clock.now());
            if !pending {
                clock.rests(pokes, next, asked.as_ref());
            }
            tokio::select! {
                _ = clock.poked_after(pokes) => {}
                changed = targets.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    // Another target: it is asked at once unless its offer
                    // is known; the same one set again counts as a look.
                    if targets.borrow().as_ref() != asked.as_ref() {
                        break;
                    }
                    // The same person signed in again after the sign-in
                    // ended: nothing else would ask for a while.
                    let ended = shared.upgrade().is_some_and(|shared| {
                        shared.status.borrow().fault == Some(BearerFault::Expired)
                    });
                    if ended || older(rhythm.gap) {
                        ask = true;
                        break;
                    }
                }
                changed = wishes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let wish = *wishes.borrow_and_update();
                    if wish.is_some_and(older) {
                        ask = true;
                        break;
                    }
                    // A wish the last ask met is forgotten, so it makes no
                    // later one stricter; one that came meanwhile stays.
                    if wish.is_some() {
                        if let Some(shared) = shared.upgrade() {
                            shared.wish.send_if_modified(|now| {
                                let met = *now == wish;
                                if met {
                                    *now = None;
                                }
                                met
                            });
                        }
                    }
                }
                _ = sleep_until(&clock, due) => {
                    ask = true;
                    break;
                }
                _ = sleep_until(&clock, forget) => {
                    let Some(client) = shared.upgrade().map(SharplightClient) else {
                        return;
                    };
                    // Whoever looks in front wants to know it: ask.
                    if client.looked_at() {
                        ask = true;
                    } else if let Some(target) = &asked {
                        forget_failure(&client, target, map.as_ref());
                    }
                    break;
                }
                _ = clock.sleep_until(sign_in_due) => {
                    sign_in_due = clock.now() + rhythm.sign_in_check;
                    // A sign-in whose dates say it has run its time ends
                    // without a request.
                    let Some(shared) = shared.upgrade() else {
                        return;
                    };
                    if asked.as_ref().is_some_and(SharplightTarget::ended) {
                        let told = shared.status.send_if_modified(|status| {
                            if status.fault == Some(BearerFault::Expired) {
                                return false;
                            }
                            end_sign_in(status);
                            true
                        });
                        if told {
                            info!("The sign-in to the Sharplight server has run its time; the person signs in again");
                        }
                    }
                }
            }
        }
    }
}

/// Sleeps until `due` by `clock`; for ever without one.
async fn sleep_until(clock: &LinkClock, due: Option<std::time::Instant>) {
    match due {
        Some(due) => clock.sleep_until(due).await,
        None => std::future::pending().await,
    }
}

/// Takes the offer kept for `target`, which the link was just set to: the
/// link is connected with it at once, or ended where the sign-in's dates
/// say so; whether there was one. Without one the link is connecting.
fn take_known(
    client: &SharplightClient,
    target: &SharplightTarget,
    map: &mut Option<ReadMap>,
    map_asked: &mut Option<std::time::Instant>,
) -> bool {
    let Some(known) = client.0.known.of(&target.fingerprint()) else {
        client.0.status.send_modify(|status| {
            *status = Status {
                state: LinkState::Connecting,
                ..Status::off()
            };
        });
        return false;
    };
    // The kept map counts as read now.
    let at = target.endpoint.speech_models();
    if let Some(raw) = known.map {
        match SpeechModelMap::parse(raw.as_bytes()) {
            Ok(read) => {
                *map = Some(ReadMap {
                    at,
                    map: Arc::new(read),
                    raw,
                })
            }
            Err(why) => info!("The kept map of speech models isn't read ({why})"),
        }
    }
    *map_asked = Some(client.0.clock.now());
    let before = client.0.status.borrow().state.clone();
    if target.ended() {
        client.0.status.send_modify(|status| {
            *status = Status::off();
            end_sign_in(status);
        });
        info!("The sign-in to the Sharplight server has run its time; the person signs in again");
        return true;
    }
    let (state, names, offered) = connected_with(target, &known.listed, map.as_ref());
    client.0.status.send_modify(|status| {
        *status = Status {
            state,
            listed: names,
            map: offered,
            ..Status::off()
        };
    });
    let after = client.0.status.borrow().state.clone();
    if let Some((level, line)) = state_line(&before, &after, target) {
        log::log!(
            level,
            "{line} (kept from before; asked again when a dictation starts or someone looks)"
        );
    }
    true
}

/// Asks `target` for its model list, and its map where that is due, and
/// takes in what came back; whether the target changed meanwhile, which
/// leaves the state as it was.
async fn ask_once(
    client: &SharplightClient,
    target: &SharplightTarget,
    targets: &watch::Receiver<Option<SharplightTarget>>,
    map: &mut Option<ReadMap>,
    map_asked: &mut Option<std::time::Instant>,
) -> bool {
    let rhythm = client.0.rhythm;
    let answer = ask_models(&client.0.http, target, rhythm.models_limit).await;
    if targets.has_changed().unwrap_or(false) {
        return true;
    }
    let before = client.0.status.borrow().state.clone();
    // The map: read at once from a server not reached the ask before, else
    // when the last reading is older than `map_every`; one that can't be
    // read leaves the last one read in place (the app's own while there was
    // none).
    let reached_anew = !matches!(before, LinkState::Connected(_));
    if answer.is_ok()
        && (reached_anew
            || map_asked.is_none_or(|asked| client.0.clock.since(asked) >= rhythm.map_every))
    {
        let address = target.endpoint.speech_models();
        match ask_map(&client.0.http, &address).await {
            Ok((read, raw)) => {
                if map.as_ref().map(|known| known.map.as_ref()) != Some(&read) {
                    info!(
                        "The Sharplight server's map of speech models: {} models from {address}",
                        read.models.len()
                    );
                }
                *map = Some(ReadMap {
                    at: address,
                    map: Arc::new(read),
                    raw,
                });
            }
            Err(why) => info!(
                "The Sharplight server's map of speech models at {address} isn't read ({why}); {} applies",
                if map.is_some() { "the last one read" } else { "the app's own" }
            ),
        }
        *map_asked = Some(client.0.clock.now());
        if targets.has_changed().unwrap_or(false) {
            return true;
        }
    }
    let fingerprint = target.fingerprint();
    match &answer {
        Ok(listed) => client.0.known.keep(known::KnownOffer {
            target: fingerprint,
            listed: listed.clone(),
            map: map.as_ref().map(|read| read.raw.clone()),
        }),
        // The server doesn't let the person in (any more): the wait for it
        // begins again, also after a start.
        Err(failed) if failed.fault == Some(BearerFault::NotUnlocked) => {
            client.0.known.forget(&fingerprint)
        }
        Err(_) => {}
    }
    let connected = answer
        .as_ref()
        .ok()
        .map(|listed| connected_with(target, listed, map.as_ref()));
    client.0.status.send_modify(|status| {
        match (connected, &answer) {
            (Some((state, names, offered)), _) => {
                status.state = state;
                status.failures = 0;
                status.fault = None;
                status.listed = names;
                status.map = offered;
            }
            (None, Err(failed)) => {
                status.state = LinkState::Down(failed.down);
                status.failures = status.failures.saturating_add(1);
                status.fault = failed.fault;
                status.listed.clear();
                status.map = no_map();
            }
            (None, Ok(_)) => {}
        }
        status.asked_at = Some(client.0.clock.stamp());
        status.set_aside = false;
        status.asking = false;
        status.for_use = std::mem::take(&mut status.use_waits);
        status.reached_anew = reached_anew && matches!(status.state, LinkState::Connected(_));
        // The server answers again where the link had it down: what an
        // earlier piece was refused for is over.
        if status.reached_anew {
            status.piece_fault = None;
        }
    });
    let after = client.0.status.borrow().state.clone();
    if let Some((level, line)) = state_line(&before, &after, target) {
        log::log!(level, "{line}");
    }
    false
}

/// The line the log gets when the link's state is another one than
/// `before`: where the server stands, by its host, what it offers or why it
/// isn't used; never the key. `None` while the state stays as it was, so a
/// server that keeps refusing doesn't add a line at every ask.
pub(super) fn state_line(
    before: &LinkState,
    after: &LinkState,
    target: &SharplightTarget,
) -> Option<(log::Level, String)> {
    if before == after {
        return None;
    }
    let host = target.endpoint.host();
    let down = |why: &str| {
        Some((
            log::Level::Warn,
            format!("The Sharplight server at {host} {why}"),
        ))
    };
    match after {
        LinkState::Off | LinkState::Connecting => None,
        LinkState::Connected(hello) => {
            let offered: Vec<&str> = hello.models.iter().map(|model| model.id.as_str()).collect();
            let offer = if offered.is_empty() {
                "none of the app's models".to_string()
            } else {
                offered.join(", ")
            };
            Some((
                log::Level::Info,
                format!("The Sharplight server at {host} answers; on offer: {offer}"),
            ))
        }
        LinkState::Down(Down::Refused(Refused::Unauthorized)) => {
            down("refuses the app's key (401 or 403)")
        }
        LinkState::Down(Down::Refused(other)) => down(&format!("refuses the app ({other:?})")),
        LinkState::Down(Down::Busy) => down("is busy (429 or 503)"),
        LinkState::Down(Down::Unreachable) => {
            down("doesn't answer, or something in between answers in its place")
        }
        LinkState::Down(Down::NotAServer) => down("answers, but is not a Sharplight server"),
        LinkState::Down(Down::Invalid) => down("has an address the app can't ask"),
    }
}

/// Calls `told` each time `status` says that the link's state is another
/// one than `seen`, the one it was told of last, until the link's task ends.
pub(super) async fn each_state(
    mut status: watch::Receiver<Status>,
    mut seen: (LinkState, Option<ServerDown>),
    told: impl Fn(),
) {
    if status.borrow_and_update().shown() != seen {
        seen = status.borrow().shown();
        told();
    }
    while status.changed().await.is_ok() {
        let now = status.borrow_and_update().shown();
        if now != seen {
            seen = now;
            told();
        }
    }
}
