//! Tenkai's GPUI building blocks: the theme tokens, the bundled display font,
//! the click sound and the widget kit. The binary (`main.rs`) adds the windows;
//! scratch views and examples use this library so they need not recompile the
//! kit's source files.

pub mod fonts;
pub mod sound;
pub mod terminal;
pub mod theme;
pub mod ui;
