// Copyright © 2026 鹤仙人
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits,
    GetWindowDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HDC, HGDIOBJ,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
    SetForegroundWindow, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};

use crate::image::Rgb;

pub const GAME_TITLE: &str = "三国全明星";
pub const GAME_PROCESS: &str = "WeChatAppEx.exe";
pub const WINDOW_CLASS: &str = "Chrome_WidgetWin_0";
const PW_RENDERFULLCONTENT: u32 = 2;
const REF_TITLEBAR_HEIGHT: f64 = 44.0;
const REF_DPI: f64 = 96.0;
const MK_LBUTTON: usize = 0x0001;

#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: HWND, hdcblt: HDC, nflags: u32) -> i32;
}

#[derive(Clone, Debug)]
pub struct GameWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub process: String,
    pub window_rect: (i32, i32, i32, i32),
    pub client_origin: (i32, i32),
    pub client_size: (i32, i32),
    pub minimized: bool,
}

pub fn ensure_dpi_awareness() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            windows_sys::Win32::UI::WindowsAndMessaging::SetProcessDPIAware();
        }
    });
}

fn hwnd_of(hwnd: isize) -> HWND {
    hwnd as HWND
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn window_text(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn process_name(pid: u32) -> String {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_string()
    }
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    if class_name(hwnd) != WINDOW_CLASS {
        return 1;
    }
    let title = window_text(hwnd);
    if !title.contains(GAME_TITLE) {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let process = process_name(pid);
    if !process.eq_ignore_ascii_case(GAME_PROCESS) {
        return 1;
    }
    let mut rect: RECT = zeroed();
    GetWindowRect(hwnd, &mut rect);
    let mut origin = POINT { x: 0, y: 0 };
    ClientToScreen(hwnd, &mut origin);
    let mut crect: RECT = zeroed();
    GetClientRect(hwnd, &mut crect);
    let found = &mut *(lparam as *mut Vec<GameWindow>);
    found.push(GameWindow {
        hwnd: hwnd as isize,
        pid,
        title,
        process,
        window_rect: (rect.left, rect.top, rect.right, rect.bottom),
        client_origin: (origin.x, origin.y),
        client_size: (crect.right - crect.left, crect.bottom - crect.top),
        minimized: IsIconic(hwnd) != 0,
    });
    1
}

pub fn find_game_windows() -> Vec<GameWindow> {
    ensure_dpi_awareness();
    let mut found: Vec<GameWindow> = Vec::new();
    unsafe {
        EnumWindows(
            Some(enum_windows_cb),
            &mut found as *mut Vec<GameWindow> as LPARAM,
        );
    }
    found
}

pub fn is_window(hwnd: isize) -> bool {
    unsafe { IsWindow(hwnd_of(hwnd)) != 0 }
}

pub fn is_minimized(hwnd: isize) -> bool {
    unsafe { IsIconic(hwnd_of(hwnd)) != 0 }
}

pub fn is_foreground(hwnd: isize) -> bool {
    unsafe { hwnd != 0 && GetForegroundWindow() == hwnd_of(hwnd) }
}

pub fn get_client_size(hwnd: isize) -> (i32, i32) {
    unsafe {
        let mut rect: RECT = zeroed();
        if GetClientRect(hwnd_of(hwnd), &mut rect) == 0 {
            return (0, 0);
        }
        (rect.right - rect.left, rect.bottom - rect.top)
    }
}

pub fn get_client_offset(hwnd: isize) -> (i32, i32) {
    unsafe {
        let h = hwnd_of(hwnd);
        let mut origin = POINT { x: 0, y: 0 };
        ClientToScreen(h, &mut origin);
        let mut rect: RECT = zeroed();
        GetWindowRect(h, &mut rect);
        (origin.x - rect.left, origin.y - rect.top)
    }
}

pub fn titlebar_height(hwnd: isize) -> i32 {
    ensure_dpi_awareness();
    unsafe {
        let dpi = GetDpiForWindow(hwnd_of(hwnd));
        let dpi = if dpi == 0 { REF_DPI as u32 } else { dpi };
        (REF_TITLEBAR_HEIGHT * dpi as f64 / REF_DPI).round().max(1.0) as i32
    }
}

pub fn capture_window(hwnd: isize) -> Result<(Rgb, bool), String> {
    unsafe {
        let h = hwnd_of(hwnd);
        let mut rect: RECT = zeroed();
        if GetWindowRect(h, &mut rect) == 0 {
            return Err("无法获取窗口尺寸".into());
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 {
            return Err("窗口尺寸无效".into());
        }
        let hwnd_dc = GetWindowDC(h);
        if hwnd_dc.is_null() {
            return Err("GetWindowDC 失败".into());
        }
        let mem_dc = CreateCompatibleDC(hwnd_dc);
        if mem_dc.is_null() {
            ReleaseDC(h, hwnd_dc);
            return Err("CreateCompatibleDC 失败".into());
        }
        let bitmap = CreateCompatibleBitmap(hwnd_dc, width, height);
        if bitmap.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(h, hwnd_dc);
            return Err("CreateCompatibleBitmap 失败".into());
        }
        let old = SelectObject(mem_dc, bitmap as HGDIOBJ);
        let ok = PrintWindow(h, mem_dc, PW_RENDERFULLCONTENT) != 0;
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB as u32;
        let mut buf = vec![0u8; width as usize * height as usize * 4];
        let lines = GetDIBits(
            mem_dc,
            bitmap,
            0,
            height as u32,
            buf.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS as u32,
        );
        SelectObject(mem_dc, old);
        DeleteObject(bitmap as HGDIOBJ);
        DeleteDC(mem_dc);
        ReleaseDC(h, hwnd_dc);
        if lines == 0 {
            return Err("GetDIBits 失败".into());
        }
        let mut rgb = Rgb::new(width as usize, height as usize);
        for (i, px) in buf.chunks_exact(4).enumerate() {
            let b = px[0];
            let g = px[1];
            let r = px[2];
            rgb.data[i * 3] = r;
            rgb.data[i * 3 + 1] = g;
            rgb.data[i * 3 + 2] = b;
        }
        Ok((rgb, ok))
    }
}

pub fn capture_client(hwnd: isize) -> Result<(Rgb, bool), String> {
    let (image, ok) = capture_window(hwnd)?;
    let (ox, oy) = get_client_offset(hwnd);
    let (cw, ch) = get_client_size(hwnd);
    if cw <= 0 || ch <= 0 {
        return Err("窗口客户区尺寸无效".into());
    }
    let x0 = ox.max(0) as usize;
    let y0 = oy.max(0) as usize;
    let x1 = (ox + cw).max(0) as usize;
    let y1 = (oy + ch).max(0) as usize;
    Ok((image.crop(x0, y0, x1, y1), ok))
}

fn make_lparam(x: i32, y: i32) -> isize {
    (((y & 0xFFFF) << 16) | (x & 0xFFFF)) as isize
}

pub fn post_click(hwnd: isize, client_x: i32, client_y: i32, hold: Duration) {
    let h = hwnd_of(hwnd);
    let lparam = make_lparam(client_x, client_y);
    unsafe {
        PostMessageW(h, WM_MOUSEMOVE, 0, lparam);
        sleep(hold);
        PostMessageW(h, WM_LBUTTONDOWN, MK_LBUTTON as WPARAM, lparam);
        sleep(hold);
        PostMessageW(h, WM_LBUTTONUP, 0, lparam);
    }
}

pub fn temporary_foreground_click(hwnd: isize, client_x: i32, client_y: i32) {
    unsafe {
        let previous = GetForegroundWindow();
        let h = hwnd_of(hwnd);
        SetForegroundWindow(h);
        sleep(Duration::from_millis(200));
        post_click(hwnd, client_x, client_y, Duration::from_millis(50));
        sleep(Duration::from_millis(150));
        if !previous.is_null() && previous != h && IsWindow(previous) != 0 {
            SetForegroundWindow(previous);
        }
    }
}

pub fn wide_ptr(s: &str) -> Vec<u16> {
    wide(s)
}

pub fn null_hwnd() -> HWND {
    null_mut()
}

const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_CLOSE: u32 = 0x0010;
const VK_ESCAPE: usize = 0x1B;

unsafe extern "system" fn enum_share_dialog_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let title = window_text(hwnd);
    if !title.contains("发送给") {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let process = process_name(pid);
    let is_wechat =
        process.eq_ignore_ascii_case("Weixin.exe") || process.eq_ignore_ascii_case("WeChat.exe");
    if is_wechat {
        let found = &mut *(lparam as *mut Option<isize>);
        *found = Some(hwnd as isize);
        return 0;
    }
    1
}

pub fn find_share_dialog() -> Option<isize> {
    let mut found: Option<isize> = None;
    unsafe {
        EnumWindows(
            Some(enum_share_dialog_cb),
            &mut found as *mut Option<isize> as LPARAM,
        );
    }
    found
}

pub fn close_share_dialog(hwnd: isize) -> bool {
    if hwnd == 0 {
        return true;
    }
    let h = hwnd as HWND;
    unsafe {
        if IsWindow(h) == 0 {
            return true;
        }
        PostMessageW(h, WM_KEYDOWN, VK_ESCAPE, 0);
        PostMessageW(h, WM_KEYUP, VK_ESCAPE, 0);
    }
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1000) {
        if unsafe { IsWindow(h) == 0 } {
            return true;
        }
        sleep(Duration::from_millis(30));
    }
    unsafe {
        PostMessageW(h, WM_CLOSE, 0, 0);
    }
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(800) {
        if unsafe { IsWindow(h) == 0 } {
            return true;
        }
        sleep(Duration::from_millis(30));
    }
    false
}
