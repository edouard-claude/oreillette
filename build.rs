use std::{env, io, path::PathBuf, process::Command};

fn run(program: &str, args: &[&str]) -> io::Result<String> {
    let result = Command::new(program).args(args).output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for source in [
        "native/Package.swift",
        "native/Sources",
        "native/Capture.m",
        "native/Fallback.h",
        "native/Coach.h",
    ] {
        println!("cargo:rerun-if-changed={source}");
    }
    let output = env::var("OUT_DIR")?;
    let object = format!("{output}/Capture.o");
    run(
        "clang",
        &["-fobjc-arc", "-O2", "-c", "native/Capture.m", "-o", &object],
    )?;
    run(
        "swift",
        &[
            "build",
            "--build-system",
            "native",
            "--package-path",
            "native",
            "-c",
            "release",
        ],
    )?;
    let bin = run(
        "swift",
        &[
            "build",
            "--build-system",
            "native",
            "--package-path",
            "native",
            "-c",
            "release",
            "--show-bin-path",
        ],
    )?;
    let swift = PathBuf::from(run("xcrun", &["--find", "swiftc"])?);
    let libs = swift
        .ancestors()
        .nth(2)
        .ok_or("swift toolchain missing")?
        .join("lib/swift/macosx");
    println!("cargo:rustc-link-search={}", libs.display());
    println!("cargo:rustc-link-search=/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-search={bin}");
    println!("cargo:rustc-link-arg={object}");
    println!("cargo:rustc-link-lib=static=Bridge");
    if std::path::Path::new(&bin)
        .join("libtext_processing_rs.a")
        .exists()
    {
        println!("cargo:rustc-link-lib=static=text_processing_rs");
    }
    for framework in [
        "CoreAudio",
        "ScreenCaptureKit",
        "CoreMedia",
        "AVFoundation",
        "Foundation",
        "CoreML",
        "Accelerate",
        "AppKit",
        "Carbon",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    println!("cargo:rustc-link-lib=c++");
    Ok(())
}
