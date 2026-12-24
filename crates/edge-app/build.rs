//! Puts the icons, version details and manifest into the Windows exe.

fn main() {
    for file in ["app.rc", "app.manifest", "assets"] {
        println!("cargo:rerun-if-changed={file}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
