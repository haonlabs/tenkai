//! Tenkai's widget kit: the handful of controls every GPUI screen uses.
//!
//! Widgets are plain builders. They render immediately when placed in a view,
//! take the resolved `Theme` by reference, and never own state beyond what the
//! caller hands in. `TextInput` is the one `Entity`, because text editing needs
//! a focus handle and native input handling.

pub mod badge;
pub mod button;
pub mod disclosure;
pub mod modal;
pub mod progress;
pub mod section;
pub mod slider;
pub mod text_input;
pub mod toggle;

pub use badge::{Badge, Tone};
pub use button::{Button, ButtonVariant};
pub use disclosure::Disclosure;
pub use modal::Modal;
pub use progress::Progress;
pub use section::Section;
pub use slider::Slider;
pub use text_input::TextInput;
pub use toggle::Toggle;

/// Register the key bindings the text field's actions need. Call once, next to
/// the app's own bindings.
pub fn bind_keys(cx: &mut gpui::App) {
    text_input::bind_keys(cx);
}
