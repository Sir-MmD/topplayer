fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/main.slint", config).expect("interface");

    // The static release has mpv, ffmpeg and their libraries inside, see packaging/static.
    println!("cargo:rustc-check-cfg=cfg(whole)");
    println!("cargo:rerun-if-env-changed=TOPPLAYER_LINK");
    if let Ok(link) = std::env::var("TOPPLAYER_LINK") {
        println!("cargo:rustc-cfg=whole");
        link.split_whitespace().for_each(|a| println!("cargo:rustc-link-arg={a}"));
    }
}
