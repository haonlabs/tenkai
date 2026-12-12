// Modified for Tenkai (2026).

//! The one API the UI host calls: each domain is `Core` methods plus the events they emit.

pub mod checks;
pub mod device;
pub mod pairing;
pub mod portals;
pub mod remote;
pub mod session;
pub mod transfers;

#[cfg(test)]
mod tests;
