//! DanyWhere: the app's side of the core's ports, over the `AppHandle` and
//! its managers: what a dictation's start (`dictation_start`) and its end
//! (`dictation_flow`) ask of the app. The core defines the ports; the app
//! layer implements them here, so the core's folders hold no app code
//! (step 1g of the backend rework).

pub(crate) mod dictation_flow;
pub(crate) mod dictation_start;
