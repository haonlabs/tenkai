//! The terminal model behind the Terminal screen. The emulation is
//! `alacritty_terminal` (Apache-2.0); this module is the small seam the GPUI
//! view talks to, so the view never parses bytes or owns grid state itself.
//!
//! The PTY is not here: a paired device runs the shell and Tenkai's Core ships
//! its bytes over the pinned TLS link (`tenkai_core::shell`). The model only
//! consumes those bytes and answers questions about the grid.

pub mod model;
