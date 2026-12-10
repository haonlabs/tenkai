use gpui::{AnyElement, Context, Entity};

use super::{stub_page, Shell};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    stub_page(Route::Terminal, "A full-window remote shell: alacritty_terminal's grid, drawn by GPUI.", state, cx)
}
