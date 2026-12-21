use std::{env, path::PathBuf, process::Command};

fn main() {
    let root = if std::path::Path::new("src/mac.m").exists() {
        "."
    } else {
        ".."
    };
    println!("cargo:rustc-check-cfg=cfg(nodalab_cpu)");
    if root == ".." {
        println!("cargo:rustc-cfg=nodalab_cpu");
        println!("cargo:rerun-if-changed=../build.rs");
    }
    let mac = format!("{root}/src/mac.m");
    println!("cargo:rerun-if-changed={mac}");
    println!("cargo:rerun-if-changed={root}/src/print.m");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("mac.o");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("Unsupported macOS CPU"),
    };
    assert!(
        Command::new("xcrun")
            .args([
                "clang",
                "-arch",
                arch,
                "-fobjc-arc",
                "-fblocks",
                "-c",
                &mac,
                "-o"
            ])
            .arg(&object)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("ar")
            .arg("rcs")
            .arg(out.join("libdesktop_mac.a"))
            .arg(object)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=desktop_mac");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=PDFKit");
    println!("cargo:rustc-link-lib=framework=CoreText");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
}
