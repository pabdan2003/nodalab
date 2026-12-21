use std::{env, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=src/objc_boundary.m");
    let out = env::var("OUT_DIR").unwrap();
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("unsupported CPU"),
    };
    let object = format!("{out}/objc_boundary.o");
    assert!(
        Command::new("xcrun")
            .args([
                "clang",
                "-arch",
                arch,
                "-fobjc-arc",
                "-fobjc-exceptions",
                "-c",
                "src/objc_boundary.m",
                "-o",
                &object
            ])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("ar")
            .args(["rcs", &format!("{out}/libnodalabcatch.a"), &object])
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=static=nodalabcatch");
}
