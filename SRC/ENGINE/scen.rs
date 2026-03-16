//! Compatibility shim for legacy module naming.
//!
//! The original C++ project used `SCEN`, and the Rust port uses `scene.rs`.
//! This module re-exports the `scene` types under the `scen` module name.

pub use super::scene::*;
