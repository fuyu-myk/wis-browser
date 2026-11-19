use std::env;
use std::path::PathBuf;
use std::process::Command;

/// Lowest macOS Wis supports (`bundle.macOS.minimumSystemVersion`), used when
/// the Tauri CLI has not set `MACOSX_DEPLOYMENT_TARGET`.
const DEFAULT_MACOS_TARGET: &str = "14.0";

const TRANSLATION_BRIDGE: &str = "swift/Translation.swift";
const SLIDES_RENDERER: [&str; 3] = [
    "swift/Slides.swift",
    "swift/SlideScripts.swift",
    "swift/DocumentScripts.swift",
];

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // Touch ID / biometric unlock for the password vault.
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        // Language detection for page translation.
        println!("cargo:rustc-link-lib=framework=NaturalLanguage");
        build_translation_bridge();
        build_slides_renderer();
        link_swift_runtime();
    }
    tauri_build::build()
}

fn xcrun(args: &[&str]) -> String {
    let out = Command::new("xcrun")
        .args(args)
        .output()
        .unwrap_or_else(|err| panic!("xcrun {args:?}: {err}"));
    assert!(
        out.status.success(),
        "xcrun {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    String::from_utf8(out.stdout)
        .expect("xcrun prints UTF-8")
        .trim()
        .to_string()
}

/// Apple's Swift-only Translation framework, compiled into a static
/// library. The framework is weak-linked so Wis still launches on
/// macOS releases that lack it.
fn build_translation_bridge() {
    build_swift("WisTranslation", &[TRANSLATION_BRIDGE]);
    println!("cargo:rustc-link-arg=-Wl,-weak_framework,Translation");
    // The download sheet's SwiftUI half, only from macOS 15.
    println!("cargo:rustc-link-arg=-Wl,-weak_framework,_Translation_SwiftUI");
}

/// The PowerPoint renderer the deck child runs on (`src/canvas/deck/slides.rs`).
fn build_slides_renderer() {
    build_swift("WisSlides", &SLIDES_RENDERER);
}

/// The Swift runtime ships with macOS. A build whose deployment target
/// predates it records some of it by `@rpath` name, which this rpath resolves
/// to the system copy.
fn link_swift_runtime() {
    let sdk = xcrun(&["--sdk", "macosx", "--show-sdk-path"]);
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}

/// Compiles Swift files into a static library `module` and links it.
fn build_swift(module: &str, sources: &[&str]) {
    for source in sources {
        println!("cargo:rerun-if-changed={source}");
    }
    for var in [
        "MACOSX_DEPLOYMENT_TARGET",
        "DEVELOPER_DIR",
        "SDKROOT",
        "TOOLCHAINS",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        other => panic!("no Swift target for {other:?}"),
    };
    let deployment =
        env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| DEFAULT_MACOS_TARGET.into());
    let sdk = xcrun(&["--sdk", "macosx", "--show-sdk-path"]);
    let status = Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc", "-emit-library", "-static"])
        .args([
            "-parse-as-library",
            "-swift-version",
            "6",
            "-O",
            "-whole-module-optimization",
        ])
        .args(["-module-name", module, "-sdk", &sdk])
        .args(["-target", &format!("{arch}-apple-macos{deployment}")])
        .args(sources)
        .arg("-o")
        .arg(out.join(format!("lib{module}.a")))
        .status()
        .expect("swiftc runs");
    assert!(status.success(), "swiftc failed on {sources:?}");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static={module}");
}
