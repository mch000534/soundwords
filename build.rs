use std::env;
use std::path::{Path, PathBuf};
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
        .args(["swift/AppleSpeech.swift", "swift/SystemAudio.swift"])
        .status()
        .unwrap();
    assert!(status.success(), "swiftc failed");

    build_mlx(&out);

    println!("cargo:rerun-if-changed=swift/AppleSpeech.swift");
    println!("cargo:rerun-if-changed=swift/SystemAudio.swift");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=apple_speech");
    println!("cargo:rustc-link-lib=framework=Speech");
    println!("cargo:rustc-link-lib=framework=AVFoundation");
    println!("cargo:rustc-link-lib=framework=CoreMedia");
    println!("cargo:rustc-link-lib=framework=CoreAudio");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");

    tauri_build::build();
}

/// Builds `swift/mlx` with Swift's own package manager, which also fetches MLX.
fn build_mlx(out: &Path) {
    let package = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("swift/mlx");
    // target/mlx is shared by all profiles, as MLX takes minutes to build.
    let scratch = out
        .ancestors()
        .find(|folder| folder.ends_with("build"))
        .and_then(|build| build.ancestors().nth(2))
        .unwrap()
        .join("mlx");
    // Keeps the folders of whoever builds it out of the app.
    let home = env::var("HOME").unwrap();
    let mut command = Command::new("xcrun");
    command
        .args(["swift", "build", "-c", "release", "--product", "QwenMLX"])
        // The default build system would also compile the Metal code, which takes a separate
        // toolchain that few have; `src/huggingface.rs` downloads it instead.
        .args(["--build-system", "native"])
        .arg("--only-use-versions-from-resolved-file")
        .arg("--package-path")
        .arg(&package)
        .arg("--scratch-path")
        .arg(&scratch);
    for (from, to) in [
        (home.as_str(), "/home"),
        (&package.to_string_lossy(), "/src"),
    ] {
        for flag in ["-Xcc", "-Xcxx"] {
            command.args([flag, &format!("-ffile-prefix-map={from}={to}")]);
        }
        command.args(["-Xswiftc", "-file-prefix-map", "-Xswiftc"]);
        command.arg(format!("{from}={to}"));
    }
    let status = command.status().unwrap();
    assert!(status.success(), "swift build failed");

    for file in ["Package.swift", "Package.resolved", "Sources"] {
        println!("cargo:rerun-if-changed=swift/mlx/{file}");
    }
    println!(
        "cargo:rustc-link-search=native={}",
        scratch.join("release").display()
    );
    // Parts of MLX's dependencies ask for compatibility libraries that only the toolchain has.
    let swiftc = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .unwrap();
    let swiftc = PathBuf::from(String::from_utf8(swiftc.stdout).unwrap().trim());
    println!(
        "cargo:rustc-link-search=native={}",
        swiftc
            .ancestors()
            .nth(2)
            .unwrap()
            .join("lib/swift/macosx")
            .display()
    );
    println!("cargo:rustc-link-lib=static=QwenMLX");
    println!("cargo:rustc-link-lib=c++");
    for framework in ["Metal", "Foundation", "Accelerate", "QuartzCore"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
