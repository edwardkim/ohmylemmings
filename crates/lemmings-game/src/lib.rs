//! Shared game assets, original CPU rendering, HD draw lists and scene transitions.
//!
//! Hosts supply named bytes, tick the shared session, translate their input to
//! logical coordinates/commands, and present RGB frames. This crate performs no
//! filesystem, window, system-clock or browser access. Resource parsing remains
//! in `lemmings-resources`; simulation remains in `lemmings-session`/`lemmings-core`.
pub mod assets;
pub mod audio;
pub mod diagnostics;
pub mod hd;
pub mod input;
pub mod lifecycle;
pub mod panel;
pub mod pointer;
pub mod render;
pub mod replay;
pub mod sound;
pub use assets::{AssetSource, Assets, MissingAsset};
pub use lemmings_session as session;
pub use lemmings_session::pacing;
pub use lifecycle::{LevelRun, ResultAction};
pub use render::View;
