//! Shreiber's engine: the speech models, the microphone, model downloads, typing into other
//! apps and the opt-in Contribute queue. The desktop app (desktop/) is built on it.

pub mod asr;
pub mod audio;
pub mod dictate;
pub mod freebench;
pub mod frontier;
pub mod model;
#[cfg(feature = "omni")]
pub(crate) mod omni;
pub mod paths;
pub mod share;
pub(crate) mod wordcheck;
