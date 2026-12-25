//! # basil-web
//!
//! Basil in the browser, written in Rust. [`WebViewer`] binds a [`Session`] (engine,
//! selection, gizmo, undo, playback, view state) and the wgpu renderer (WebGL2) to an
//! `HtmlCanvasElement`, and handles everything a host page would otherwise write in JavaScript:
//!
//! - DOM input → normalized [`InputEvent`](basil_core::InputEvent)s ([`input`])
//! - canvas resizing and device-pixel-ratio changes
//! - an on-demand `requestAnimationFrame` loop: nothing is drawn unless something changed
//! - subscriptions to engine events, finished edits, and session changes
//!
//! All interaction logic lives in the platform-neutral `basil-session`; this crate is only
//! the browser plumbing around it.
//!
//! Rust apps (like `apps/viewer`) use this crate directly. JavaScript hosts use it through
//! `basil-wasm`, which is a thin generated binding over the same type.
//!
//! The crate is empty on non-wasm targets.

#![cfg(target_arch = "wasm32")]

mod dom;
pub mod input;
mod viewer;

pub use basil_render::{ColorBy, GroundStyle, Theme, ViewMode};
pub use basil_session::{self as session, Action, Changes, Cursor, Session};
pub use dom::Listener;
pub use viewer::{ListenerId, ViewerError, ViewerOptions, WebViewer};
