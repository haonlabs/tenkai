//! Embeds the Windows application icon in Tenkai.exe. Tauri's build script did this for 0.9.x;
//! cargo-packager only uses the .ico for the installer, so without this the exe has no icon.
//!
//! The block is `cfg(windows)` on the *host*, which is what a build script is compiled for;
//! `embed-resource` is a Windows-target build dependency, so macOS builds never see it. A
//! macOS-host cross check (`cargo xwin check`) skips the resource and stays green.

fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=winres.rc");
        println!("cargo:rerun-if-changed=assets/icons/icon.ico");
        embed_resource::compile("winres.rc", embed_resource::NONE)
            .manifest_required()
            .expect("could not embed assets/icons/icon.ico (is the Windows SDK's rc.exe on PATH?)");
    }
}
