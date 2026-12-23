use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let sdk = sdk.trim();

    let target = env::var("TARGET").unwrap_or_default();
    let arch = if target.starts_with("aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let swift_target = format!("{arch}-apple-macosx26.0");

    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-emit-library",
            "-static",
            "-parse-as-library",
            "-O",
        ])
        .args([
            "-module-name",
            "AppleSpeech",
            "-target",
            &swift_target,
            "-sdk",
            sdk,
            "-o",
        ])
        .arg(out.join("libapple_speech.a"))
        .arg("swift/AppleSpeech.swift")
        .status()
        .unwrap();
    assert!(status.success(), "swiftc failed");

    println!("cargo:rerun-if-changed=swift/AppleSpeech.swift");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=apple_speech");
    println!("cargo:rustc-link-lib=framework=Speech");
    println!("cargo:rustc-link-lib=framework=AVFoundation");
    println!("cargo:rustc-link-lib=framework=CoreMedia");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");

    tauri_build::build();
}
