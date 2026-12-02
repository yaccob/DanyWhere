//! DanyWhere: a dictation as a whole, in tests: its start
//! (`dictation_start`) and its end (`dictation_flow`) put together with
//! adapters that need no app (History in a folder of its own, the
//! `AudioRecordingManager` over a fake microphone, post-processing against
//! a local server) and fakes for the rest. In the app layer since step 1g
//! of the backend rework: the core's flow is tested here together with
//! the adapters, so the core's folders keep only tests of the core.

pub(crate) mod fakes;
mod flow;
mod instruction;
mod start;
