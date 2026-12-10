use gpui::{AnyElement, Context, Entity};

use super::{stub_page, Shell};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    stub_page(Route::AddHost, "Tenkai by address, for networks that drop discovery multicast.", state, cx)
}
