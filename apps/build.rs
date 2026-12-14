fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=windows/launcher.rc");
        println!("cargo:rerun-if-changed=windows/launcher.ico");
        embed_resource::compile_for("windows/launcher.rc", ["3yiddish"], embed_resource::NONE)
            .manifest_required()
            .expect("embed Windows launcher icon");
    }
    // cargo run starts an unbundled executable. Give it the same microphone
    // usage description as the Finder bundle, even before packaging.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=macos/Info.plist");
        let plist =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("Info.plist");
        let contents = std::fs::read_to_string("macos/Info.plist")
            .expect("read macOS privacy metadata")
            .replace("@VERSION@", env!("CARGO_PKG_VERSION"));
        std::fs::write(&plist, contents).expect("write macOS privacy metadata");
        for argument in [
            "-sectcreate",
            "__TEXT",
            "__info_plist",
            plist.to_str().unwrap(),
        ] {
            println!("cargo:rustc-link-arg-bin=3yiddish=-Xlinker");
            println!("cargo:rustc-link-arg-bin=3yiddish={argument}");
        }
    }
    // Older terminal revisions have toolbar artwork but no response icons yet.
    println!("cargo:rerun-if-changed=../src/art.rs");
    println!("cargo:rustc-check-cfg=cfg(terminal_response_icons)");
    if std::fs::read_to_string("../src/art.rs")
        .unwrap()
        .contains("pub(crate) enum Icon {")
    {
        println!("cargo:rustc-cfg=terminal_response_icons");
    }
    // Use the companion's advertised names as picker hints. Manual entry still works
    // with a different CLI version or when the diagnostic format changes.
    let path = "../cpp/frontier_ggml.cpp";
    println!("cargo:rerun-if-changed={path}");
    let source = std::fs::read_to_string(path).unwrap_or_default();
    let hints = source
        .split_once("Unknown preset '")
        .and_then(|(_, text)| text.split_once("Supported: "))
        .and_then(|(_, text)| text.split_once('"'))
        .map(|(list, _)| list)
        .unwrap_or_default()
        .split(", ")
        .filter(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .collect::<Vec<_>>();
    println!("cargo:rustc-env=FRONTIER_PRESETS={}", hints.join(" "));
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/main.slint", config).unwrap();
}
