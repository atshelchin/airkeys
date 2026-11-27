//! The Airkeys phone app, shared by the iOS and Android shells.
//!
//! - [`app`] — the Crux state machine: every screen, every rule between screens, and what each
//!   says about the wallet and a request
//! - [`runtime`] — runs the core and its Lumen Code work, behind the uniffi interface
//! - [`view`], [`ops`] — what crosses to the shells: the view model, requests, actions
//! - [`plan`] — how a code is shown at each speed: its grid, parity and frame rate
//! - `sight` — where the code is in the camera picture: the outline the scan screen draws
//! - `picture`, `reading`, [`camera`] — camera frames read in place, which part of them is
//!   scanned at which scale, and what the camera should do (exposure, focus, frame rate)
//!
//! The wallet itself is `airkeys-wallet`; the wire protocol is `docs/PROTOCOL.md`.

pub mod app;
pub mod camera;
pub mod ops;
mod picture;
pub mod plan;
pub mod reading;
pub mod runtime;
mod sight;
pub mod view;

pub use runtime::AirkeysCore;

uniffi::setup_scaffolding!();
