use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/spotify.ico");
    println!("cargo:rerun-if-changed=assets/windows.rc");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let mut out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let status = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
        out.push("app.o");
        Command::new("windres")
            .args(["assets/windows.rc", "-O", "coff", "-o"])
            .arg(&out)
            .status()
    } else {
        out.push("app.res");
        Command::new("rc.exe")
            .arg("/fo")
            .arg(&out)
            .arg("assets/windows.rc")
            .status()
    };
    assert!(status.expect("Windows resource compiler").success());
    println!("cargo:rustc-link-arg={}", out.display());
}
