use gpui::{AnyElement, Context, Entity};

use super::{stub_page, Shell};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    stub_page(Route::Mark, "The Lingkar rings, the Cakrawala device mark and the Bintik mascot slot.", state, cx)
}
