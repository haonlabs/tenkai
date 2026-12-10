use gpui::{AnyElement, Context, Entity};

use super::{stub_page, Shell};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    stub_page(Route::Outbox, "Files handed to Tenkai from Send To or Open With, waiting for a device.", state, cx)
}
