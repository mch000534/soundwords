use std::env;
use std::fs;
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
        .args([
            "swift/AppleSpeech.swift",
            "swift/SystemAudio.swift",
            "swift/TextInput.swift",
            "swift/ControlKey.swift",
            "swift/CursorBadge.swift",
            "swift/VoiceIsolation.swift",
            "swift/MediaFile.swift",
            "swift/FileSpeech.swift",
            "swift/Quit.swift",
            "swift/Activate.swift",
            "swift/LoginItem.swift",
            "swift/Camera.swift",
        ])
        .status()
        .unwrap();
    assert!(status.success(), "swiftc failed");

    build_mlx();

    println!("cargo:rerun-if-changed=swift/AppleSpeech.swift");
    println!("cargo:rerun-if-changed=swift/SystemAudio.swift");
    println!("cargo:rerun-if-changed=swift/TextInput.swift");
    println!("cargo:rerun-if-changed=swift/ControlKey.swift");
    println!("cargo:rerun-if-changed=swift/CursorBadge.swift");
    println!("cargo:rerun-if-changed=swift/VoiceIsolation.swift");
    println!("cargo:rerun-if-changed=swift/MediaFile.swift");
    println!("cargo:rerun-if-changed=swift/FileSpeech.swift");
    println!("cargo:rerun-if-changed=swift/Quit.swift");
    println!("cargo:rerun-if-changed=swift/Activate.swift");
    println!("cargo:rerun-if-changed=swift/LoginItem.swift");
    println!("cargo:rerun-if-changed=swift/Camera.swift");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=apple_speech");
    println!("cargo:rustc-link-lib=framework=Speech");
    println!("cargo:rustc-link-lib=framework=AVFoundation");
    println!("cargo:rustc-link-lib=framework=CoreMedia");
    println!("cargo:rustc-link-lib=framework=CoreVideo");
    println!("cargo:rustc-link-lib=framework=CoreAudio");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=Carbon");
    println!("cargo:rustc-link-lib=framework=ServiceManagement");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");

    tauri_build::build();
}

/// Builds `swift/mlx` with Swift's own package manager, which also fetches MLX.
fn build_mlx() {
    let project = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let package = project.join("swift/mlx");
    // Shared by all profiles and by package.sh, as MLX takes minutes to build.
    let scratch = project.join("target/mlx");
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
    for file in ["Package.swift", "Package.resolved", "Sources"] {
        println!("cargo:rerun-if-changed=swift/mlx/{file}");
    }

    // The release workflow keeps this folder between runs. Swift itself would build everything
    // again there, as it goes by the files' dates.
    let kept = scratch.join("kept");
    let library = kept.join("libQwenMLX.a");
    let origin = kept.join("origin.txt");
    let version = Command::new("xcrun")
        .args(["swift", "--version"])
        .output()
        .unwrap();
    let mut made_from = format!("{}{command:?}\n", String::from_utf8_lossy(&version.stdout));
    describe(&package.join("Package.swift"), &mut made_from);
    describe(&package.join("Package.resolved"), &mut made_from);
    describe(&package.join("Sources"), &mut made_from);
    if !library.exists() || fs::read_to_string(&origin).ok().as_ref() != Some(&made_from) {
        let status = command.status().unwrap();
        assert!(status.success(), "swift build failed");
        fs::create_dir_all(&kept).unwrap();
        // Written last, so that an interrupted copy is not taken for a finished one.
        let _ = fs::remove_file(&origin);
        fs::copy(scratch.join("release/libQwenMLX.a"), &library).unwrap();
        fs::write(&origin, made_from).unwrap();
    }
    println!("cargo:rustc-link-search=native={}", kept.display());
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

/// Appends the names and contents of a file, or of all files in a folder.
fn describe(path: &Path, text: &mut String) {
    if path.is_dir() {
        let mut files: Vec<_> = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        for file in files {
            describe(&file, text);
        }
    } else {
        text.push_str(&format!("{}\n", path.display()));
        text.push_str(&String::from_utf8_lossy(&fs::read(path).unwrap()));
    }
}
