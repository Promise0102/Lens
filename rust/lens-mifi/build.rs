use std::{env, path::PathBuf, process::Command};

fn build_inbox(out: &std::path::Path) {
    const TARGET: &str = "wasm32-unknown-unknown";
    println!("cargo:rerun-if-changed=src/inbox.rs");
    println!("cargo:rerun-if-env-changed=MIFI_WASM_SYSROOT");
    let mut rustc = Command::new(env::var_os("RUSTC").expect("Cargo rustc"));
    if let Some(path) = env::var_os("MIFI_WASM_SYSROOT") {
        rustc.arg("--sysroot").arg(path);
    }
    let status = rustc
        .args([
            "src/inbox.rs",
            "--edition",
            "2024",
            "--target",
            TARGET,
            "--crate-type",
            "cdylib",
            "-Copt-level=s",
            "-Cpanic=abort",
            "-Cstrip=symbols",
            "-Clink-arg=-zstack-size=65536",
            "-o",
        ])
        .arg(out.join("inbox.wasm"))
        .status()
        .expect("compile inbox.wasm");
    assert!(
        status.success(),
        "Cannot build inbox.wasm. Install the matching target with rustup target add {TARGET} or set MIFI_WASM_SYSROOT to its extracted sysroot."
    );
}

fn main() {
    build_inbox(&PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("wifi.res");
    let dir = PathBuf::from("../../MiFi-client/src");
    for name in ["wifi.rc", "app.manifest", "mifi.ico"] {
        println!("cargo:rerun-if-changed={}", dir.join(name).display());
    }
    let status = Command::new("rc.exe")
        .current_dir(dir)
        .args(["/nologo", "/fo"])
        .arg(&output)
        .arg("wifi.rc")
        .status()
        .expect("Windows SDK rc.exe");
    assert!(status.success(), "cannot build WiFi resources");
    println!("cargo:rustc-link-arg-bin=lens-mifi=/MANIFEST:NO");
    println!("cargo:rustc-link-arg-bin=lens-mifi={}", output.display());
}
