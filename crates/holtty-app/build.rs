//! On Windows, embeds the icon into holtty-app.exe as icon resource 1, which GPUI also uses for the window
//! and the taskbar. Elsewhere it does nothing.

fn main() {
    println!("cargo:rerun-if-changed=resources/holtty.rc");
    println!("cargo:rerun-if-changed=../../assets/icon/holtty.ico");
    embed_resource::compile("resources/holtty.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("embed the Windows icon");
}
