//! Puts the icon into the Windows program, where Explorer and the taskbar take it from.

fn main() {
    println!("cargo:rerun-if-changed=../frame/icon/windows.ico");
    println!("cargo:rerun-if-changed=windows.rc");
    // Asked first: with RC set in the environment embed-resource looks for a resource compiler on every system.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for("windows.rc", ["simple-ide"], embed_resource::NONE).manifest_required().unwrap();
    }
}
