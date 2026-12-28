fn main() {
    // Embeds the application manifest (visual styles, UTF-8, per-monitor DPI).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for file in ["app.rc", "app.manifest", "assets/rustmark.ico"] {
            println!("cargo:rerun-if-changed={file}");
        }
        // Without it the program runs, but blurred, unthemed and with no icon.
        embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().expect("app.rc could not be compiled");
    }
}
