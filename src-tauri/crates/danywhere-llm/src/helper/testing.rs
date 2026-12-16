//! A stand-in for the helper `danywhere-llm-host`: a launcher that starts no
//! process but a local HTTP server on a port of its own (`http_stub`), which
//! it names as the helper does, and which answers the readiness question
//! with the launch's key and whatever a test scripted. For this crate's
//! tests and, with the feature `test-support`, for those of other crates.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{LaunchSpec, Launcher, Process};
use crate::http_stub::{Exchange, HttpStub};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How the stand-in behaves after a launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behaviour {
    /// The readiness question answers 503 this many times, then 200.
    LoadsAfter(usize),
    /// The process ends before it answers.
    Exits,
    /// The process says that memory was missing and ends before it
    /// answers.
    ExitsOutOfMemory,
    /// It runs but never names a port, so it never answers.
    Hangs,
    /// It names its port, where the readiness question refuses the
    /// launch's key: it knows another one.
    KnowsAnotherKey,
}

/// A launched stand-in.
struct FakeProcess {
    alive: Arc<AtomicBool>,
    stub: Option<HttpStub>,
    /// The port it named.
    port: Option<u16>,
    /// It said that memory was missing.
    out_of_memory: bool,
}

impl Process for FakeProcess {
    fn is_running(&mut self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn stop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        // Its port is free once the stub is gone.
        self.stub.take();
    }

    fn ran_out_of_memory(&mut self) -> bool {
        self.out_of_memory
    }

    fn port(&mut self) -> Option<u16> {
        self.port
    }
}

/// Launches stand-ins and keeps what it was asked to launch.
pub struct FakeLauncher {
    behaviour: Mutex<Behaviour>,
    exchange: Exchange,
    launches: AtomicUsize,
    specs: Mutex<Vec<LaunchSpec>>,
    alive: Mutex<Vec<Arc<AtomicBool>>>,
    ports: Mutex<Vec<u16>>,
}

impl FakeLauncher {
    pub fn new(behaviour: Behaviour) -> Self {
        Self {
            behaviour: Mutex::new(behaviour),
            exchange: Exchange::default(),
            launches: AtomicUsize::new(0),
            specs: Mutex::new(Vec::new()),
            alive: Mutex::new(Vec::new()),
            ports: Mutex::new(Vec::new()),
        }
    }

    /// What the stand-ins answer and were asked, whichever launch it was.
    pub fn exchange(&self) -> &Exchange {
        &self.exchange
    }

    /// How the next launches behave.
    pub fn behave(&self, behaviour: Behaviour) {
        *lock(&self.behaviour) = behaviour;
    }

    pub fn launches(&self) -> usize {
        self.launches.load(Ordering::SeqCst)
    }

    /// What each launch was given, in their order.
    pub fn specs(&self) -> Vec<LaunchSpec> {
        lock(&self.specs).clone()
    }

    /// The ports the stand-ins named, in the order of their launches (only
    /// those that named one).
    pub fn ports(&self) -> Vec<u16> {
        lock(&self.ports).clone()
    }

    /// Whether each launch's process runs, in their order.
    pub fn alive(&self) -> Vec<Arc<AtomicBool>> {
        lock(&self.alive).clone()
    }

    /// The readiness questions (and health paths) the stand-ins were asked, in their order.
    pub fn health_paths(&self) -> Vec<String> {
        self.exchange.health_paths()
    }

    /// Ends the process of launch `at` as a crash would: nobody stopped it.
    pub fn crash(&self, at: usize) {
        lock(&self.alive)[at].store(false, Ordering::SeqCst);
    }
}

impl Launcher for FakeLauncher {
    fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>> {
        self.launches.fetch_add(1, Ordering::SeqCst);
        lock(&self.specs).push(spec.clone());
        let alive = Arc::new(AtomicBool::new(true));
        lock(&self.alive).push(Arc::clone(&alive));
        let behaviour = *lock(&self.behaviour);
        let stub = match behaviour {
            Behaviour::LoadsAfter(unavailable) => {
                self.exchange.refuse_health(unavailable);
                self.exchange.require_key(&spec.api_key);
                Some(HttpStub::on(0, self.exchange.clone())?)
            }
            Behaviour::KnowsAnotherKey => {
                self.exchange.refuse_health(0);
                self.exchange.require_key("another key");
                Some(HttpStub::on(0, self.exchange.clone())?)
            }
            Behaviour::Exits | Behaviour::ExitsOutOfMemory => {
                alive.store(false, Ordering::SeqCst);
                None
            }
            Behaviour::Hangs => None,
        };
        let port = stub.as_ref().map(HttpStub::port);
        lock(&self.ports).extend(port);
        Ok(Box::new(FakeProcess {
            alive,
            stub,
            port,
            out_of_memory: behaviour == Behaviour::ExitsOutOfMemory,
        }))
    }
}
