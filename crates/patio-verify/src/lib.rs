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
//!
//! ```compile_fail,E0432
//! use patiocnc_core::ProjectData;
//! ```
//!
//! ```compile_fail,E0432
//! use rhai;
//! ```
//!
//! ```compile_fail,E0432
//! use i_overlay;
//! ```
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod crosscheck;
pub mod motion;
pub mod moves;
pub mod program;
pub mod replay;
pub mod role;
pub mod summary;
pub mod text;
pub mod units;
pub mod verify;
