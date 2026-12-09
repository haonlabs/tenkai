// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
fn main() {
    // the Android side of "let computers control this phone" (TenkaiPlugin.kt); no Rust commands of its own
    let tenkai = tauri_build::InlinedPlugin::new()
        .commands(&["status", "openSettings", "askCode", "pairCode", "start", "cursor", "exemptBattery"])
        .default_permission(tauri_build::DefaultPermissionRule::AllowAllCommands);
    tauri_build::try_build(tauri_build::Attributes::new().plugin("tenkai", tenkai)).expect("tauri build");
}
