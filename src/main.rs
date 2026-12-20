// Copyright © 2026 鹤仙人
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONINFORMATION, MB_OK,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() {
    sanguo_assistant::win::ensure_dpi_awareness();
    unsafe {
        let name = wide("Local\\SanguoAssistantSingleton");
        let mutex = CreateMutexW(null_mut(), 0, name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let text = wide("程序已经在运行中，请在系统托盘中查看。");
            let caption = wide("三国全明星开箱助手");
            MessageBoxW(
                null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            std::process::exit(0);
        }
        let code = sanguo_assistant::ui::run_gui();
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
        std::process::exit(code);
    }
}
