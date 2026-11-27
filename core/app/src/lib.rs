//! The Airkeys phone app, shared by the iOS and Android shells.
//!
//! - [`app`] — the Crux state machine: every screen, every rule between screens, and what each
//!   says about the wallet and a request
//! - [`runtime`] — runs the core and its Lumen Code work, behind the uniffi interface
//! - [`view`], [`ops`] — what crosses to the shells: the view model, requests, actions
//! - `sight` — where the code is in the camera picture: the outline the scan screen draws
//!
//! The wallet itself is `airkeys-wallet`; the wire protocol is `docs/PROTOCOL.md`.

pub mod app;
pub mod ops;
pub mod runtime;
mod sight;
pub mod view;

pub use runtime::AirkeysCore;

uniffi::setup_scaffolding!();
