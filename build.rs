use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let icon = manifest.join("assets").join("icon.ico");
    if !icon.exists() {
        return;
    }
    let rc_path = out.join("app.rc");
    let res_path = out.join("app.res");
    let icon_escaped = icon.to_string_lossy().replace('\\', "\\\\");
    let rc = format!("1 ICON \"{}\"\n", icon_escaped);
    if std::fs::write(&rc_path, rc).is_err() {
        return;
    }
    let candidates = [
        r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.19041.0\x64\rc.exe",
        r"C:\Program Files (x86)\Windows Kits\10\bin\x64\rc.exe",
        r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.22621.0\x64\rc.exe",
    ];
    let rc_exe = candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .or_else(|| {
            std::env::var_os("PATH").and_then(|paths| {
                std::env::split_paths(&paths).find_map(|dir| {
                    let p = dir.join("rc.exe");
                    if p.exists() {
                        Some(p)
                    } else {
                        None
                    }
                })
            })
        });
    let Some(rc_exe) = rc_exe else {
        return;
    };
    let status = Command::new(rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status();
    if let Ok(status) = status {
        if status.success() {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
    }
}
