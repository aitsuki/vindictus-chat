fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/overlay.ico");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let number = concat!(
        env!("CARGO_PKG_VERSION_MAJOR"),
        ",",
        env!("CARGO_PKG_VERSION_MINOR"),
        ",",
        env!("CARGO_PKG_VERSION_PATCH"),
        ",0",
    );
    let text = env!("CARGO_PKG_VERSION");
    std::fs::write(
        out.join("vindictus-version.h"),
        format!("#define APP_VERSION_NUMBER {number}\n#define APP_VERSION_TEXT \"{text}\"\n"),
    )
    .expect("failed to generate the version resource header");
    embed_resource::compile("app.rc", embed_resource::ParamsIncludeDirs([out]))
        .manifest_required()
        .expect("failed to embed the application icon and version");
}
