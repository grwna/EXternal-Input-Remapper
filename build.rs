use std::env;
use std::path::PathBuf;
use std::process::Command;

fn find_msvc_rc() -> PathBuf {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return PathBuf::from("rc.exe");
    }
    let kits_bin = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(&kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from("rc.exe")
}

fn verify_manifest_version(manifest_dir: &std::path::Path) {
    let pkg_version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION not set");
    let core_version = pkg_version.split('-').next().unwrap_or(&pkg_version);
    let expected = format!("version=\"{core_version}.0\"");
    let manifest_path = manifest_dir.join("assets").join("app.manifest");
    let manifest = std::fs::read_to_string(&manifest_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", manifest_path.display()));
    assert!(
        manifest.contains(&expected),
        "assets/app.manifest assemblyIdentity must match Cargo.toml version (expected {expected})"
    );
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/exir.ico");
    println!("cargo:rerun-if-changed=assets/exir-hollow.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    verify_manifest_version(&manifest_dir);

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = manifest_dir.join("assets").join("app.rc");
    let inc_dir = manifest_dir.join("assets");

    if target_env == "gnu" {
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
        let out_res = out_dir.join("app.res");
        let rc_exe = find_msvc_rc();
        let status = Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/I")
            .arg(&inc_dir)
            .arg("/fo")
            .arg(&out_res)
            .arg(&rc_path)
            .status()
            .unwrap_or_else(|e| panic!("failed to execute {}: {e}", rc_exe.display()));
        assert!(status.success(), "rc.exe failed with status {status}");
        println!("cargo:rustc-link-arg-bins={}", out_res.display());
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
    }
}
