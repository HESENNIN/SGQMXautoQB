// Copyright © 2026 鹤仙人
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let icon = manifest.join("assets").join("icon.ico");
    let rc_path = out.join("app.rc");
    let res_path = out.join("app.res");
    let major = std::env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
    let minor = std::env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".into());
    let patch = std::env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let icon_escaped = icon.to_string_lossy().replace('\\', "\\\\");
    let mut rc = String::new();
    rc.push_str("#pragma code_page(65001)\n");
    if icon.exists() {
        rc.push_str(&format!("1 ICON \"{}\"\n", icon_escaped));
    }
    rc.push_str(&format!(
        "1 VERSIONINFO\nFILEVERSION {major},{minor},{patch},0\nPRODUCTVERSION {major},{minor},{patch},0\nFILEFLAGSMASK 0x3fL\nFILEFLAGS 0x0L\nFILEOS 0x40004L\nFILETYPE 0x1L\nFILESUBTYPE 0x0L\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n      VALUE \"CompanyName\", \"鹤仙人\"\n      VALUE \"FileDescription\", \"三国全明星开箱助手\"\n      VALUE \"FileVersion\", \"{version}\"\n      VALUE \"InternalName\", \"sanguo-assistant\"\n      VALUE \"LegalCopyright\", \"Copyright © 2026 鹤仙人\"\n      VALUE \"OriginalFilename\", \"SanguoQMX-Assistant.exe\"\n      VALUE \"ProductName\", \"三国全明星开箱助手\"\n      VALUE \"ProductVersion\", \"{version}\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x0409, 1200\n  END\nEND\n"
    ));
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
