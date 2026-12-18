//! Independent G-code verification, replay, cross-check, and neutral program IR for PatioCNC.
//!
//! This crate intentionally has zero dependencies on `patiocnc-core`, `toolpath`, `post`, or any
//! external crate, enforcing at compile time that verification cannot depend on generation logic:
//!
//! ```compile_fail,E0432
//! use patiocnc_core::toolpath;
//! ```
//!
//! ```compile_fail,E0432
//! use patiocnc_core::post;
//! ```
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod motion;
pub mod moves;
pub mod program;
pub mod role;
pub mod text;
pub mod units;
