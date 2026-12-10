// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! The one API the UI host calls: each domain is `Core` methods plus the events they emit.

pub mod device;
pub mod pairing;
pub mod portals;
pub mod session;

#[cfg(test)]
mod tests;
