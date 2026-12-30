#[allow(unused_extern_crates)]
extern crate self as mewsynthvx;

/// Cargo package version and human-facing GitHub release identifier.
pub const VERSION_NUMBER: &str = env!("CARGO_PKG_VERSION");
pub const VERSION_NAME: &str = env!("MEWSYNTHVX_VERSION_NAME");

pub mod agent_bridge;
pub mod app;
pub mod audio_analysis;
pub use eframe;
pub mod clipboard;
pub mod crash_log;
pub mod editor;
pub mod i18n;
pub mod midi;
pub mod model;
pub mod platform;
pub mod plugin;
pub mod project_import;
pub mod scripting;
pub mod settings_store;
pub mod storage;
pub mod style_presets;
pub mod synthesis;
pub mod ui;

mod update;
