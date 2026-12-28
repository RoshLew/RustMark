fn main() {
    // Embeds the application manifest (visual styles, UTF-8, per-monitor DPI).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let _ = embed_resource::compile("app.rc", embed_resource::NONE);
    }
}
