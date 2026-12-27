//! Aufnahme-Kern von VICA, ohne Tauri-Abhaengigkeit.

// Bausteine aus dem Spike enthalten mehr, als die Testversion nutzt.
#![allow(dead_code)]

pub mod audio;
pub mod audiorec;
pub mod config;
pub mod glass;
pub mod korrektur;
pub mod layered;
pub mod markup;
pub mod monitors;
pub mod palette;
pub mod postfach;
pub mod shot;
pub mod sprache;
pub mod ui;
pub mod util;
pub mod video;

pub use ui::{start, Cmd, Handle, Out};
