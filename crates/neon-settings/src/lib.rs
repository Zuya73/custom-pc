//! Settings schema, persistence, migrations, placement and scene policy.
#![forbid(unsafe_code)]
mod cards_layout;
mod changes;
mod geometry;
mod model;
mod persistence;
mod scenes;
mod validation;
pub use model::{GameOptions, Settings, FRAME_RATES};
pub use neon_core::desktop::{PanelMode, Rect, CARD_IDS, SCALES};
pub use persistence::{folder, SettingsFile};
pub use scenes::{SceneScheduler, SCENES};
#[cfg(test)]
mod tests;
