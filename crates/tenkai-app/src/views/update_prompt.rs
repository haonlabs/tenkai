use gpui::{AnyElement, Context, Entity};

use super::{stub_page, Shell};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    stub_page(Route::UpdatePrompt, "A newer Tenkai: notes, install with progress, or the download page.", state, cx)
}
