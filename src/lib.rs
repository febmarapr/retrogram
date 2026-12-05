//! Retrogram: a faithful CPU port of the classic (2012–2015) Instagram Android
//! photo filters and editing tools.
//!
//! The filter and tool math is ported line by line from the GLSL shaders inside
//! the Instagram 7.1.0 APK (`libscrambler.so`, decrypted with `cargo run --bin extract`).
//! Comments that start with `GLSL:` quote the original code.

// Shader constants are copied verbatim from the GLSL (including `3.14159`); keep them exact.
#![allow(clippy::excessive_precision, clippy::approx_constant)]

pub mod assets;
pub mod engine;
pub mod export;
pub mod extract;
pub mod video;
