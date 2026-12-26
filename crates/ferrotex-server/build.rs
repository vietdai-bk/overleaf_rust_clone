use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/ferrotex.ico");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("../../assets/ferrotex.ico");
    if !ico_path.is_file() {
        println!(
            "cargo:warning=ferrotex.ico not found at {}; building without embedded icon",
            ico_path.display()
        );
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("ferrotex.rc");
    let res_path = out_dir.join("ferrotex_icon.o");
    let ico_rc = ico_path
        .canonicalize()
        .unwrap_or(ico_path)
        .to_string_lossy()
        .replace('\\', "/");

    let rc_content = format!("1 ICON \"{ico_rc}\"\n");
    std::fs::write(&rc_path, rc_content).expect("failed to write ferrotex.rc");

    for windres in ["x86_64-w64-mingw32-windres", "windres"] {
        let status = Command::new(windres)
            .arg(&rc_path)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&res_path)
            .status();
        if let Ok(s) = status {
            if s.success() {
                println!("cargo:rustc-link-arg={}", res_path.display());
                return;
            }
        }
    }

    println!("cargo:warning=windres not available; Windows executable built without embedded icon");
}
