//! On Windows, embeds the icon into holtty-app.exe as icon resource 1, which GPUI also uses for the window
//! and the taskbar. Elsewhere it does nothing.

fn main() {
    println!("cargo:rerun-if-changed=resources/holtty.rc");
    println!("cargo:rerun-if-changed=../../assets/icon/holtty.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Copy the icon next to the generated .rc in OUT_DIR so both MSVC rc.exe and cross-compiling llvm-rc
    // resolve it without relative-path or backslash differences.
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::copy("../../assets/icon/holtty.ico", out.join("holtty.ico"))
        .expect("copy holtty.ico to OUT_DIR");
    let rc = out.join("holtty.rc");
    std::fs::write(&rc, "1 ICON \"holtty.ico\"\n").expect("write holtty.rc to OUT_DIR");
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .expect("embed the Windows icon");
}
