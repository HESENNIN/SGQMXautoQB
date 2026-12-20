// Copyright © 2026 鹤仙人
use std::fs::{create_dir_all, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub fn now() -> SYSTEMTIME {
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        st
    }
}

pub fn hms() -> String {
    let t = now();
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

fn log_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    let dir = base.join("SanguoAssistant").join("logs");
    create_dir_all(&dir).ok()?;
    Some(dir.join("app.log"))
}

pub fn log_line(message: &str) {
    let Some(path) = log_path() else {
        return;
    };
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let t = now();
    let _ = writeln!(
        file,
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, message
    );
}
