//! Windows system adapters. No Win32 or COM type escapes this boundary.
mod apartment;
pub(crate) mod applications;
pub(crate) mod audio;
pub(crate) mod audio_sessions;
pub(crate) mod keyboard;
pub(crate) mod media;
pub(crate) mod monitor;
pub(crate) mod notifications;
pub(crate) mod process;
pub(crate) mod shell;
pub(crate) mod window_events;
pub(crate) mod windowing;
