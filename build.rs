use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/app.rc");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "gnu" {
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let rc_path = manifest_dir.join("assets").join("app.rc");
        let inc_dir = manifest_dir.join("assets");
        let out_obj = out_dir.join("app_rc.o");
        let status = match Command::new("x86_64-w64-mingw32-windres")
            .arg("-i")
            .arg(&rc_path)
            .arg("-I")
            .arg(&inc_dir)
            .arg("-o")
            .arg(&out_obj)
            .status()
        {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Command::new("windres")
                .arg("-i")
                .arg(&rc_path)
                .arg("-I")
                .arg(&inc_dir)
                .arg("-o")
                .arg(&out_obj)
                .status()
                .expect("failed to execute x86_64-w64-mingw32-windres or windres"),
            Err(e) => panic!("failed to execute x86_64-w64-mingw32-windres: {e}"),
        };
        assert!(status.success(), "windres failed with status {status}");
        println!("cargo:rustc-link-arg-bins={}", out_obj.display());
    } else if target_env == "msvc" {
        let manifest_path = manifest_dir.join("assets").join("app.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
    }
}
