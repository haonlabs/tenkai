// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
// Prevents additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tenkai_lib::run()
}
