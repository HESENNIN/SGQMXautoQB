// Copyright © 2026 鹤仙人
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{HWND, HINSTANCE, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint,
    InvalidateRect, ScreenToClient, SelectObject, UpdateWindow, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ, PAINTSTRUCT,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, KillTimer, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TrackPopupMenu, TranslateMessage, CREATESTRUCTW, GWLP_USERDATA, IDC_ARROW, MF_SEPARATOR,
    MF_STRING, MINMAXINFO, MSG, SW_HIDE, SW_SHOWNORMAL, TPM_RIGHTBUTTON, WM_APP, WM_CAPTURECHANGED,
    WM_CLOSE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NULL, WM_PAINT,
    WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

use crate::automation::{RunState, SourceSelection, WorkerEvent, WorkerHandle};
use crate::gfx::{self, HAlign, Painter, VAlign};
use crate::logging;
use crate::scanner::{self, WindowStatus};
use crate::state::{DailyState, DAILY_BOOST_LIMIT, DAILY_TOTAL_LIMIT};
use crate::theme::{self, Palette, ThemeMode};
use crate::vision::Role;
use crate::win;

const CLASS_NAME: &str = "SanguoAssistantMainWnd";
const TIMER_EVENTS: usize = 1;
const TIMER_SCAN: usize = 2;
const TIMER_ANIM: usize = 3;
const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const SRCCOPY: u32 = 0x00CC0020;

const TRAY_SHOW: i32 = 401;
const TRAY_START: i32 = 402;
const TRAY_PAUSE: i32 = 403;
const TRAY_QUIT: i32 = 404;

const SOURCE_LABELS: [&str; 3] = ["开宝箱", "3倍经验", "3倍金钱"];
const OVERRIDE_LABELS: [&str; 3] = ["自动", "强制大号", "强制小号"];
const THEME_LABELS: [&str; 3] = ["跟随系统", "浅色", "深色"];

const COPYRIGHT_UI: &str = "© 2026 鹤仙人";
const LOG_LINE_H: f32 = 21.0;
const LOG_PAD: f32 = 10.0;

#[derive(Copy, Clone, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn right(&self) -> f32 {
        self.x + self.w
    }

    fn bottom(&self) -> f32 {
        self.y + self.h
    }

    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum WidgetId {
    Theme(usize),
    Source(usize),
    Start,
    Pause,
    Stop,
    WindowRow(isize),
    Override(usize),
}

struct Layout {
    sidebar: Rect,
    logo: Rect,
    status_card: Rect,
    start_btn: Rect,
    pause_btn: Rect,
    stop_btn: Rect,
    source_rows: [Rect; 3],
    theme_label_y: f32,
    theme_inner: Rect,
    theme_segs: [Rect; 3],
    windows_card: Rect,
    window_rows: Vec<Rect>,
    override_label: Rect,
    override_segs: [Rect; 3],
    quota_card: Rect,
    log_card: Rect,
    log_area: Rect,
}

struct LogEntry {
    time: String,
    message: String,
}

struct ThemeAnim {
    from: Palette,
    to: Palette,
    started: Instant,
    duration: f32,
}

struct UiState {
    hwnd: HWND,
    icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,

    theme_mode: ThemeMode,
    system_dark: bool,
    effective_dark: bool,
    target_pal: Palette,
    theme_anim: Option<ThemeAnim>,
    theme_pos: f32,
    theme_pos_target: f32,

    scale: f32,
    client_w: f32,
    client_h: f32,

    hovered: Option<WidgetId>,
    pressed: Option<WidgetId>,
    hover_anim: HashMap<WidgetId, f32>,
    source_checked: [bool; 3],
    source_anim: [f32; 3],
    mouse_tracking: bool,
    anim_timer_on: bool,
    last_anim_tick: Instant,

    overrides: HashMap<isize, Role>,
    role_cache: HashMap<isize, Role>,
    statuses: Vec<WindowStatus>,
    selected_hwnd: Option<isize>,

    run_state: RunState,
    status_message: String,
    paused_manual: bool,
    daily: DailyState,
    logs: Vec<LogEntry>,
    log_scroll: f32,
    log_auto_scroll: bool,
    log_max_scroll: f32,

    worker: Option<WorkerHandle>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,

    tray_added: bool,
    tray_hide_notified: bool,
    really_quit: bool,
}

impl UiState {
    fn new(
        _hinst: HINSTANCE,
        icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,
        tx: Sender<WorkerEvent>,
        rx: Receiver<WorkerEvent>,
    ) -> Self {
        let theme_mode = theme::load_mode();
        let system_dark = theme::system_uses_dark();
        let effective_dark = theme::effective_dark(theme_mode, system_dark);
        let target_pal = theme::palette_for(effective_dark);
        let theme_pos = theme_mode.index() as f32;
        Self {
            hwnd: null_mut(),
            icon,
            theme_mode,
            system_dark,
            effective_dark,
            target_pal,
            theme_anim: None,
            theme_pos,
            theme_pos_target: theme_pos,
            scale: 1.0,
            client_w: 940.0,
            client_h: 700.0,
            hovered: None,
            pressed: None,
            hover_anim: HashMap::new(),
            source_checked: [true, true, true],
            source_anim: [1.0, 1.0, 1.0],
            mouse_tracking: false,
            anim_timer_on: false,
            last_anim_tick: Instant::now(),
            overrides: HashMap::new(),
            role_cache: scanner::load_role_cache(),
            statuses: Vec::new(),
            selected_hwnd: None,
            run_state: RunState::Idle,
            status_message: "待机中".into(),
            paused_manual: false,
            daily: DailyState::load_today(),
            logs: Vec::new(),
            log_scroll: 0.0,
            log_auto_scroll: true,
            log_max_scroll: 0.0,
            worker: None,
            tx,
            rx,
            tray_added: false,
            tray_hide_notified: false,
            really_quit: false,
        }
    }

    fn current_palette(&self) -> Palette {
        if let Some(anim) = &self.theme_anim {
            let t = anim.started.elapsed().as_secs_f32() / anim.duration;
            Palette::lerp(&anim.from, &anim.to, t.clamp(0.0, 1.0))
        } else {
            theme::palette_for(self.effective_dark)
        }
    }

    fn hover_value(&self, id: WidgetId) -> f32 {
        self.hover_anim.get(&id).copied().unwrap_or(0.0)
    }

    fn invalidate(&self) {
        if !self.hwnd.is_null() {
            unsafe {
                InvalidateRect(self.hwnd, null_mut(), 0);
            }
        }
    }

    fn request_anim(&mut self) {
        if !self.anim_timer_on && !self.hwnd.is_null() {
            unsafe {
                SetTimer(self.hwnd, TIMER_ANIM, 33, None);
            }
            self.anim_timer_on = true;
            self.last_anim_tick = Instant::now();
        }
    }

    fn apply_window_theme(&self) {
        if self.hwnd.is_null() {
            return;
        }
        let pal = &self.target_pal;
        unsafe {
            let dark: u32 = if pal.dark { 1 } else { 0 };
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &dark as *const u32 as *const c_void,
                4,
            );
            let corner: i32 = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner as *const i32 as *const c_void,
                4,
            );
            let caption = theme::color_to_colorref(pal.caption_bg);
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_CAPTION_COLOR as u32,
                &caption as *const u32 as *const c_void,
                4,
            );
            let ctext = theme::color_to_colorref(pal.caption_text);
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_TEXT_COLOR as u32,
                &ctext as *const u32 as *const c_void,
                4,
            );
        }
    }

    fn layout(&self) -> Layout {
        let w = self.client_w.max(1.0);
        let h = self.client_h.max(1.0);
        let pad = 14.0;
        let gap = 14.0;
        let sidebar_w = if w < 880.0 { 220.0 } else { 236.0 };
        let sidebar = Rect::new(pad, pad, sidebar_w, (h - pad * 2.0).max(300.0));

        let sx = sidebar.x + 14.0;
        let sw = sidebar.w - 28.0;
        let mut y = sidebar.y + 14.0;
        let logo = Rect::new(sx, y, 38.0, 38.0);
        y += 54.0;
        let status_card = Rect::new(sx, y, sw, 110.0);
        y += 120.0;
        let start_btn = Rect::new(sx, y, sw, 42.0);
        y += 50.0;
        let half = (sw - 8.0) * 0.5;
        let pause_btn = Rect::new(sx, y, half, 34.0);
        let stop_btn = Rect::new(sx + half + 8.0, y, half, 34.0);
        y += 44.0;
        y += 20.0;
        let source_rows = [
            Rect::new(sx, y, sw, 34.0),
            Rect::new(sx, y + 36.0, sw, 34.0),
            Rect::new(sx, y + 72.0, sw, 34.0),
        ];

        let theme_inner_w = sw - 6.0;
        let seg_w = theme_inner_w / 3.0;
        let theme_y = sidebar.bottom() - 14.0 - 56.0 - 20.0;
        let theme_inner = Rect::new(sx + 3.0, theme_y + 22.0, theme_inner_w, 34.0);
        let theme_segs = [
            Rect::new(theme_inner.x, theme_inner.y, seg_w, theme_inner.h),
            Rect::new(theme_inner.x + seg_w, theme_inner.y, seg_w, theme_inner.h),
            Rect::new(
                theme_inner.x + seg_w * 2.0,
                theme_inner.y,
                seg_w,
                theme_inner.h,
            ),
        ];

        let main_x = pad + sidebar_w + gap;
        let main_w = (w - main_x - pad).max(320.0);
        let mut my = pad;
        let shown = self.statuses.len().min(4);
        let row_h = 48.0;
        let row_gap = 6.0;
        let rows_h = if shown == 0 {
            40.0
        } else {
            shown as f32 * row_h + (shown as f32 - 1.0) * row_gap
        };
        let windows_h = 42.0 + rows_h + 10.0 + 32.0 + 14.0;
        let windows_card = Rect::new(main_x, my, main_w, windows_h);
        let mut window_rows = Vec::new();
        let mut ry = windows_card.y + 42.0;
        for _ in 0..shown {
            window_rows.push(Rect::new(main_x + 16.0, ry, main_w - 32.0, row_h));
            ry += row_h + row_gap;
        }
        let corr_y = windows_card.y + 42.0 + rows_h + 10.0;
        let override_label = Rect::new(main_x + 18.0, corr_y + 5.0, 150.0, 20.0);
        let seg_total = 252.0;
        let seg_x = main_x + main_w - 16.0 - seg_total;
        let override_segs = [
            Rect::new(seg_x, corr_y, 84.0, 30.0),
            Rect::new(seg_x + 84.0, corr_y, 84.0, 30.0),
            Rect::new(seg_x + 168.0, corr_y, 84.0, 30.0),
        ];
        my += windows_h + 12.0;
        let quota_card = Rect::new(main_x, my, main_w, 128.0);
        my += 128.0 + 12.0;
        let log_card = Rect::new(main_x, my, main_w, (h - pad - my).max(120.0));
        let log_area = Rect::new(
            log_card.x + 14.0,
            log_card.y + 44.0,
            (log_card.w - 28.0).max(60.0),
            (log_card.h - 58.0).max(50.0),
        );

        Layout {
            sidebar,
            logo,
            status_card,
            start_btn,
            pause_btn,
            stop_btn,
            source_rows,
            theme_label_y: theme_y,
            theme_inner,
            theme_segs,
            windows_card,
            window_rows,
            override_label,
            override_segs,
            quota_card,
            log_card,
            log_area,
        }
    }

    fn sources_editable(&self) -> bool {
        matches!(self.run_state, RunState::Idle | RunState::Done)
    }

    fn start_enabled(&self) -> bool {
        self.sources_editable()
    }

    fn pause_enabled(&self) -> bool {
        matches!(self.run_state, RunState::Running | RunState::Attention)
            || (self.run_state == RunState::Paused && self.paused_manual)
    }

    fn stop_enabled(&self) -> bool {
        matches!(
            self.run_state,
            RunState::Running | RunState::Paused | RunState::Attention
        )
    }

    fn pause_label(&self) -> &'static str {
        match self.run_state {
            RunState::Running => "暂停",
            RunState::Paused if self.paused_manual => "继续",
            RunState::Paused => "自动暂停",
            RunState::Attention => "继续",
            _ => "暂停",
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<WidgetId> {
        let l = self.layout();
        for i in 0..3 {
            if l.theme_segs[i].contains(x, y) {
                return Some(WidgetId::Theme(i));
            }
        }
        if self.sources_editable() {
            for i in 0..3 {
                if l.source_rows[i].contains(x, y) {
                    return Some(WidgetId::Source(i));
                }
            }
            if l.start_btn.contains(x, y) {
                return Some(WidgetId::Start);
            }
        }
        if self.pause_enabled() && l.pause_btn.contains(x, y) {
            return Some(WidgetId::Pause);
        }
        if self.stop_enabled() && l.stop_btn.contains(x, y) {
            return Some(WidgetId::Stop);
        }
        for (idx, row) in l.window_rows.iter().enumerate() {
            if row.contains(x, y) {
                if let Some(status) = self.statuses.get(idx) {
                    return Some(WidgetId::WindowRow(status.window.hwnd));
                }
            }
        }
        if self.selected_hwnd.is_some() {
            for i in 0..3 {
                if l.override_segs[i].contains(x, y) {
                    return Some(WidgetId::Override(i));
                }
            }
        }
        None
    }

    fn set_hovered(&mut self, next: Option<WidgetId>) {
        if self.hovered == next {
            return;
        }
        if let Some(old) = self.hovered {
            self.hover_anim.entry(old).or_insert(1.0);
        }
        if let Some(new) = next {
            self.hover_anim.entry(new).or_insert(0.0);
        }
        self.hovered = next;
        self.request_anim();
        self.invalidate();
    }

    fn set_theme_mode(&mut self, mode: ThemeMode) {
        if self.theme_mode == mode {
            return;
        }
        let old_pal = self.current_palette();
        self.theme_mode = mode;
        let _ = theme::save_mode(mode);
        self.system_dark = theme::system_uses_dark();
        let dark = theme::effective_dark(mode, self.system_dark);
        let new_pal = theme::palette_for(dark);
        self.effective_dark = dark;
        self.theme_pos_target = mode.index() as f32;
        self.theme_anim = Some(ThemeAnim {
            from: old_pal,
            to: new_pal.clone(),
            started: Instant::now(),
            duration: 0.22,
        });
        self.target_pal = new_pal;
        self.apply_window_theme();
        self.request_anim();
        self.invalidate();
    }

    fn activate(&mut self, id: WidgetId) {
        match id {
            WidgetId::Theme(i) => {
                let mode = match i {
                    1 => ThemeMode::Light,
                    2 => ThemeMode::Dark,
                    _ => ThemeMode::System,
                };
                self.set_theme_mode(mode);
            }
            WidgetId::Source(i) => {
                if self.sources_editable() {
                    self.source_checked[i] = !self.source_checked[i];
                    self.request_anim();
                    self.invalidate();
                }
            }
            WidgetId::Start => self.start_automation(),
            WidgetId::Pause => self.on_pause_clicked(),
            WidgetId::Stop => self.on_stop_clicked(),
            WidgetId::WindowRow(hwnd) => {
                self.selected_hwnd = Some(hwnd);
                self.invalidate();
            }
            WidgetId::Override(i) => {
                let Some(hwnd) = self.selected_hwnd else {
                    return;
                };
                match i {
                    0 => {
                        self.overrides.remove(&hwnd);
                    }
                    1 => {
                        self.overrides.insert(hwnd, Role::Big);
                    }
                    2 => {
                        self.overrides.insert(hwnd, Role::Small);
                    }
                    _ => return,
                }
                self.refresh_windows();
            }
        }
    }

    fn append_log(&mut self, message: &str) {
        self.logs.push(LogEntry {
            time: logging::hms(),
            message: message.to_string(),
        });
        if self.logs.len() > 1000 {
            let excess = self.logs.len() - 1000;
            self.logs.drain(0..excess);
        }
        if self.log_auto_scroll {
            self.log_scroll = f32::MAX;
        }
        self.invalidate();
    }

    fn handle_events(&mut self) {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            events.push(event);
        }
        for event in events {
            match event {
                WorkerEvent::Log(message) => {
                    let refresh_daily = message.contains("广告完成");
                    self.append_log(&message);
                    if refresh_daily {
                        self.daily = DailyState::load_today();
                    }
                }
                WorkerEvent::State(state, message) => self.on_state_changed(state, &message),
                WorkerEvent::Finished => {
                    if self.worker.is_some() {
                        if let Some(mut worker) = self.worker.take() {
                            worker.join();
                        }
                        if self.run_state == RunState::Running {
                            self.on_state_changed(RunState::Idle, "已停止");
                        }
                    }
                }
            }
        }
    }

    fn on_state_changed(&mut self, state: RunState, message: &str) {
        self.run_state = state;
        if state == RunState::Paused {
            self.paused_manual = message.contains("手动");
        }
        self.status_message = message.to_string();
        if state == RunState::Running {
            self.request_anim();
        }
        self.invalidate();
        match state {
            RunState::Done => unsafe {
                MessageBeep(windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK);
            },
            RunState::Attention => {
                self.balloon("三国全明星开箱助手", message, true, 8000);
                unsafe {
                    MessageBeep(
                        windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION,
                    );
                }
            }
            _ => {}
        }
    }

    fn start_automation(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let sources = SourceSelection {
            chest: self.source_checked[0],
            exp: self.source_checked[1],
            money: self.source_checked[2],
        };
        if !sources.any() {
            self.append_log("请至少勾选一个广告来源");
            self.on_state_changed(RunState::Idle, "请至少勾选一个广告来源");
            return;
        }
        self.append_log("—— 开始运行 ——");
        self.on_state_changed(RunState::Running, "正在启动…");
        self.worker = Some(WorkerHandle::start(
            self.overrides.clone(),
            sources,
            self.role_cache.clone(),
            self.tx.clone(),
        ));
        self.invalidate();
    }

    fn on_pause_clicked(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        match self.run_state {
            RunState::Running => {
                worker.pause();
                self.append_log("已请求暂停");
            }
            RunState::Attention => {
                worker.resume();
                self.append_log("继续运行");
            }
            RunState::Paused if self.paused_manual => {
                worker.resume();
                self.append_log("继续运行");
            }
            _ => {}
        }
    }

    fn stop_worker_blocking(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            worker.request_stop();
            worker.join();
        }
    }

    fn on_stop_clicked(&mut self) {
        if self.worker.is_none() && matches!(self.run_state, RunState::Idle | RunState::Done) {
            return;
        }
        self.stop_worker_blocking();
        while self.rx.try_recv().is_ok() {}
        self.append_log("已停止");
        self.on_state_changed(RunState::Idle, "已停止");
    }

    fn refresh_windows(&mut self) {
        let before = self.role_cache.clone();
        let statuses = scanner::scan_windows(&self.overrides, &mut self.role_cache);
        let active: Vec<isize> = statuses.iter().map(|item| item.window.hwnd).collect();
        self.role_cache.retain(|hwnd, _| active.contains(hwnd));
        if self.role_cache != before {
            let _ = scanner::save_role_cache(&self.role_cache);
        }
        if let Some(sel) = self.selected_hwnd {
            if !statuses.iter().any(|item| item.window.hwnd == sel) {
                self.selected_hwnd = statuses.first().map(|item| item.window.hwnd);
            }
        } else {
            self.selected_hwnd = statuses.first().map(|item| item.window.hwnd);
        }
        self.statuses = statuses;
        self.daily = DailyState::load_today();
        self.invalidate();
    }

    fn balloon(&self, title: &str, info: &str, warning: bool, timeout_ms: u32) {
        if !self.tray_added {
            return;
        }
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ID;
            nid.uFlags = NIF_INFO;
            copy_utf16(&mut nid.szInfoTitle, title);
            copy_utf16(&mut nid.szInfo, info);
            nid.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
            nid.Anonymous.uTimeout = timeout_ms;
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn tray_data(&self, flags: u32) -> NOTIFYICONDATAW {
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ID;
            nid.uFlags = flags;
            nid.uCallbackMessage = WM_TRAYICON;
            nid.hIcon = self.icon;
            copy_utf16(&mut nid.szTip, "三国全明星开箱助手");
            nid
        }
    }

    fn add_tray(&mut self) {
        if self.tray_added {
            return;
        }
        let nid = self.tray_data(NIF_MESSAGE | NIF_ICON | NIF_TIP);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
        if ok != 0 {
            self.tray_added = true;
        }
    }

    fn remove_tray(&mut self) {
        if !self.tray_added {
            return;
        }
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.tray_added = false;
    }

    fn show_window(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNORMAL);
            SetForegroundWindow(self.hwnd);
        }
    }

    fn show_tray_menu(&self) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            for (text, id) in [
                ("显示主窗口", TRAY_SHOW),
                ("开始", TRAY_START),
                ("暂停 / 继续", TRAY_PAUSE),
            ] {
                let w = wide(text);
                AppendMenuW(menu, MF_STRING, id as usize, w.as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            let quit = wide("退出");
            AppendMenuW(menu, MF_STRING, TRAY_QUIT as usize, quit.as_ptr());
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, self.hwnd, null_mut());
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
        }
    }

    fn quit_app(&mut self) {
        self.really_quit = true;
        self.stop_worker_blocking();
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }

    fn advance_animations(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_anim_tick).as_secs_f32().clamp(0.001, 0.12);
        self.last_anim_tick = now;
        let mut active = self.run_state == RunState::Running;

        if let Some(anim) = &self.theme_anim {
            if anim.started.elapsed().as_secs_f32() >= anim.duration {
                self.theme_anim = None;
            } else {
                active = true;
            }
        }

        let keys: Vec<WidgetId> = self.hover_anim.keys().copied().collect();
        for id in keys {
            let target = if self.hovered == Some(id) { 1.0 } else { 0.0 };
            let v = self.hover_anim.get(&id).copied().unwrap_or(0.0);
            let step = dt / 0.12;
            let nv = if v < target {
                (v + step).min(target)
            } else {
                (v - step).max(target)
            };
            if (nv - target).abs() < 0.001 {
                if target <= 0.0 {
                    self.hover_anim.remove(&id);
                } else {
                    self.hover_anim.insert(id, 1.0);
                }
            } else {
                self.hover_anim.insert(id, nv);
                active = true;
            }
        }

        for i in 0..3 {
            let target = if self.source_checked[i] { 1.0 } else { 0.0 };
            let v = self.source_anim[i];
            if (v - target).abs() > 0.001 {
                let step = dt / 0.15;
                let nv = if v < target {
                    (v + step).min(target)
                } else {
                    (v - step).max(target)
                };
                self.source_anim[i] = nv;
                active = true;
            } else {
                self.source_anim[i] = target;
            }
        }

        let target_pos = self.theme_pos_target;
        if (self.theme_pos - target_pos).abs() > 0.002 {
            let factor = (dt * 16.0).min(1.0);
            self.theme_pos += (target_pos - self.theme_pos) * factor;
            active = true;
        } else {
            self.theme_pos = target_pos;
        }

        if active {
            self.invalidate();
        } else if self.anim_timer_on && !self.hwnd.is_null() {
            unsafe {
                KillTimer(self.hwnd, TIMER_ANIM);
            }
            self.anim_timer_on = false;
        }
    }

    fn paint_client(&mut self) {
        unsafe {
            let mut rc: RECT = zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let pw = rc.right - rc.left;
            let ph = rc.bottom - rc.top;
            if pw <= 0 || ph <= 0 {
                return;
            }
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc_win = BeginPaint(self.hwnd, &mut ps);
            if hdc_win.is_null() {
                EndPaint(self.hwnd, &ps);
                return;
            }
            let mem_dc = CreateCompatibleDC(hdc_win);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pw,
                biHeight: -ph,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut c_void = null_mut();
            let hbmp = CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            );
            if hbmp.is_null() || bits.is_null() {
                if !hbmp.is_null() {
                    DeleteObject(hbmp as HGDIOBJ);
                }
                DeleteDC(mem_dc);
                EndPaint(self.hwnd, &ps);
                return;
            }
            let old = SelectObject(mem_dc, hbmp as HGDIOBJ);
            self.scale = {
                let dpi = GetDpiForWindow(self.hwnd);
                if dpi == 0 {
                    1.0
                } else {
                    dpi as f32 / 96.0
                }
            };
            self.client_w = pw as f32 / self.scale;
            self.client_h = ph as f32 / self.scale;
            {
                let mut painter = Painter::new(bits as *mut u8, pw, ph, self.scale);
                self.render(&mut painter);
            }
            BitBlt(hdc_win, 0, 0, pw, ph, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old);
            DeleteObject(hbmp as HGDIOBJ);
            DeleteDC(mem_dc);
            EndPaint(self.hwnd, &ps);
        }
    }

    fn state_color(&self, pal: &Palette) -> u32 {
        match self.run_state {
            RunState::Idle => pal.text_secondary,
            RunState::Running => pal.blue,
            RunState::Paused => pal.amber,
            RunState::Attention => pal.red,
            RunState::Done => pal.green,
        }
    }

    fn draw_card(&self, p: &Painter, pal: &Palette, r: Rect, radius: f32) {
        let shadow_alpha = (pal.shadow >> 24) & 0xFF;
        if shadow_alpha > 0 {
            for (dy, grow, factor) in [
                (3.0f32, 0.0f32, 0.42f32),
                (7.0, 2.0, 0.26),
                (12.0, 5.0, 0.13),
            ] {
                let a = (shadow_alpha as f32 * factor).round() as u8;
                let col = (pal.shadow & 0x00FF_FFFF) | ((a as u32) << 24);
                p.fill_round(
                    r.x - grow,
                    r.y + dy - grow * 0.25,
                    r.w + grow * 2.0,
                    r.h + grow * 2.0,
                    radius + grow,
                    col,
                );
            }
        }
        p.fill_round(r.x, r.y, r.w, r.h, radius, pal.panel);
        p.stroke_round(
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            radius - 0.5,
            pal.border,
            0.8,
        );
    }

    fn draw_secondary_button(
        &self,
        p: &mut Painter,
        pal: &Palette,
        r: Rect,
        id: WidgetId,
        label: &str,
        enabled: bool,
    ) {
        let hover = self.hover_value(id);
        let pressed = self.pressed == Some(id) && enabled;
        let fill = if !enabled {
            theme::alpha(pal.control, ((pal.control >> 24) as f32 * 0.52) as u8)
        } else if pressed {
            pal.control_pressed
        } else {
            theme::lerp_color(pal.control, pal.control_hover, hover)
        };
        p.fill_round(r.x, r.y, r.w, r.h, r.h * 0.5, fill);
        p.stroke_round(
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            r.h * 0.5 - 0.5,
            pal.control_border,
            0.8,
        );
        let text_color = if enabled {
            pal.text
        } else {
            pal.text_muted
        };
        p.text(
            label,
            r.x,
            r.y,
            r.w,
            r.h,
            if r.w < 110.0 { 11.5 } else { 13.0 },
            true,
            text_color,
            HAlign::Center,
            VAlign::Middle,
        );
    }

    fn render(&mut self, p: &mut Painter) {
        let pal = self.current_palette();
        let w = self.client_w.max(1.0);
        let h = self.client_h.max(1.0);
        let l = self.layout();
        p.fill_bg_gradient(w, h, pal.bg_top, pal.bg_bottom);
        p.radial_glow(w * 0.74, h * 0.04, (w * 0.34).max(260.0), pal.glow1);
        p.radial_glow(w * 0.14, h * 0.46, (w * 0.30).max(240.0), pal.glow2);
        p.radial_glow(w * 0.88, h * 0.90, (w * 0.32).max(240.0), pal.glow3);

        self.draw_card(p, &pal, l.sidebar, 22.0);
        self.render_sidebar(p, &pal, &l);
        self.draw_card(p, &pal, l.windows_card, 20.0);
        self.render_windows(p, &pal, &l);
        self.draw_card(p, &pal, l.quota_card, 20.0);
        self.render_quota(p, &pal, &l);
        self.draw_card(p, &pal, l.log_card, 20.0);
        self.render_log(p, &pal, &l);
    }

    fn render_sidebar(&mut self, p: &mut Painter, pal: &Palette, l: &Layout) {
        let lg = l.logo;
        p.fill_round_gradient(
            lg.x,
            lg.y,
            lg.w,
            lg.h,
            12.0,
            pal.accent,
            pal.accent2,
            true,
        );
        p.radial_glow(
            lg.x + lg.w * 0.25,
            lg.y + lg.h * 0.2,
            26.0,
            theme::argb(90, 255, 255, 255),
        );
        p.text(
            "三",
            lg.x,
            lg.y - 0.5,
            lg.w,
            lg.h,
            18.0,
            true,
            pal.accent_text,
            HAlign::Center,
            VAlign::Middle,
        );
        let tx = lg.right() + 12.0;
        p.text(
            "开箱助手",
            tx,
            lg.y + 1.0,
            l.sidebar.right() - tx - 12.0,
            22.0,
            17.0,
            true,
            pal.text,
            HAlign::Left,
            VAlign::Top,
        );
        p.text(
            "三国全明星 · 后台运行",
            tx,
            lg.y + 23.0,
            l.sidebar.right() - tx - 12.0,
            16.0,
            10.5,
            false,
            pal.text_secondary,
            HAlign::Left,
            VAlign::Top,
        );

        let sc = l.status_card;
        let state_col = self.state_color(pal);
        p.fill_round(sc.x, sc.y, sc.w, sc.h, 16.0, pal.panel_alt);
        p.stroke_round(
            sc.x + 0.5,
            sc.y + 0.5,
            sc.w - 1.0,
            sc.h - 1.0,
            15.5,
            pal.border,
            0.8,
        );
        p.text(
            "当前状态",
            sc.x + 14.0,
            sc.y + 10.0,
            sc.w - 28.0,
            16.0,
            10.5,
            true,
            pal.text_muted,
            HAlign::Left,
            VAlign::Top,
        );
        let mut dot_r = 4.6f32;
        let mut glow_a = 80u8;
        if self.run_state == RunState::Running {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f32();
            let pulse = (now * 2.4).sin();
            dot_r += pulse * 0.5;
            glow_a = (82.0 + pulse * 26.0) as u8;
        }
        let dot_x = sc.x + 20.0;
        let dot_y = sc.y + 37.0;
        p.radial_glow(dot_x, dot_y, 16.0, theme::alpha(state_col, glow_a));
        p.fill_circle(dot_x, dot_y, dot_r, state_col);
        let msg_x = sc.x + 34.0;
        let msg_w = sc.w - 46.0;
        let lines = p.wrap_lines(&self.status_message, 13.0, true, msg_w, 4);
        let msg_color = if self.run_state == RunState::Idle {
            pal.text
        } else {
            state_col
        };
        for (i, line) in lines.iter().enumerate() {
            let ly = sc.y + 27.0 + i as f32 * 18.5;
            if ly + 18.0 > sc.bottom() - 6.0 {
                break;
            }
            p.text(
                line,
                msg_x,
                ly,
                msg_w,
                18.0,
                13.0,
                true,
                msg_color,
                HAlign::Left,
                VAlign::Top,
            );
        }

        let start_enabled = self.start_enabled();
        let sb = l.start_btn;
        if start_enabled {
            let hv = self.hover_value(WidgetId::Start);
            let pressed = self.pressed == Some(WidgetId::Start);
            let white = theme::rgb(255, 255, 255);
            let c1 = theme::lerp_color(pal.accent, white, 0.12 * hv);
            let c2 = theme::lerp_color(pal.accent2, white, 0.12 * hv);
            p.fill_round_gradient(sb.x, sb.y, sb.w, sb.h, 16.0, c1, c2, true);
            if pressed {
                p.fill_round(sb.x, sb.y, sb.w, sb.h, 16.0, theme::argb(24, 0, 0, 0));
            }
            p.stroke_round(
                sb.x + 0.5,
                sb.y + 0.5,
                sb.w - 1.0,
                sb.h - 1.0,
                15.5,
                theme::argb(46, 255, 255, 255),
                0.8,
            );
            p.text(
                "开始",
                sb.x,
                sb.y - 0.5,
                sb.w,
                sb.h,
                14.5,
                true,
                pal.accent_text,
                HAlign::Center,
                VAlign::Middle,
            );
        } else {
            p.fill_round(
                sb.x,
                sb.y,
                sb.w,
                sb.h,
                16.0,
                theme::alpha(pal.control, ((pal.control >> 24) as f32 * 0.55) as u8),
            );
            p.stroke_round(
                sb.x + 0.5,
                sb.y + 0.5,
                sb.w - 1.0,
                sb.h - 1.0,
                15.5,
                pal.control_border,
                0.8,
            );
            p.text(
                "开始",
                sb.x,
                sb.y - 0.5,
                sb.w,
                sb.h,
                14.5,
                true,
                pal.text_muted,
                HAlign::Center,
                VAlign::Middle,
            );
        }

        let pause_label = self.pause_label();
        self.draw_secondary_button(
            p,
            pal,
            l.pause_btn,
            WidgetId::Pause,
            pause_label,
            self.pause_enabled(),
        );
        self.draw_secondary_button(
            p,
            pal,
            l.stop_btn,
            WidgetId::Stop,
            "停止",
            self.stop_enabled(),
        );

        let source_title_y = l.source_rows[0].y - 19.0;
        p.text(
            "广告来源",
            l.sidebar.x + 14.0,
            source_title_y,
            l.sidebar.w - 28.0,
            16.0,
            10.5,
            true,
            pal.text_muted,
            HAlign::Left,
            VAlign::Top,
        );
        let editable = self.sources_editable();
        let source_colors = [pal.amber, pal.violet, pal.teal];
        for i in 0..3 {
            let row = l.source_rows[i];
            let id = WidgetId::Source(i);
            let hv = if editable { self.hover_value(id) } else { 0.0 };
            if hv > 0.01 {
                p.fill_round(
                    row.x - 4.0,
                    row.y,
                    row.w + 8.0,
                    row.h,
                    11.0,
                    theme::alpha(
                        pal.panel_hover,
                        ((pal.panel_hover >> 24) as f32 * hv) as u8,
                    ),
                );
            }
            let col = if editable {
                source_colors[i]
            } else {
                theme::alpha(source_colors[i], 110)
            };
            p.fill_circle(row.x + 14.0, row.y + row.h * 0.5, 4.2, col);
            p.text(
                SOURCE_LABELS[i],
                row.x + 26.0,
                row.y - 0.5,
                row.w - 82.0,
                row.h,
                12.5,
                false,
                if editable { pal.text } else { pal.text_muted },
                HAlign::Left,
                VAlign::Middle,
            );
            let track = Rect::new(
                row.right() - 50.0,
                row.y + (row.h - 22.0) * 0.5,
                38.0,
                22.0,
            );
            let t = self.source_anim[i];
            if t > 0.05 && editable {
                p.fill_round_gradient(
                    track.x,
                    track.y,
                    track.w,
                    track.h,
                    track.h * 0.5,
                    theme::lerp_color(pal.switch_off, pal.accent, t),
                    theme::lerp_color(pal.switch_off, pal.accent2, t),
                    false,
                );
            } else {
                let track_col = if editable {
                    pal.switch_off
                } else {
                    theme::alpha(pal.switch_off, 150)
                };
                p.fill_round(track.x, track.y, track.w, track.h, track.h * 0.5, track_col);
            }
            let knob_x = track.x + 11.0 + t * 16.0;
            let knob_col = if editable {
                pal.switch_knob
            } else {
                theme::alpha(pal.switch_knob, 160)
            };
            p.fill_circle(knob_x, track.y + 11.0, 8.5, theme::argb(34, 0, 0, 0));
            p.fill_circle(knob_x, track.y + 10.2, 8.0, knob_col);
        }

        let tips_title_y = l.source_rows[2].bottom() + 18.0;
        p.text(
            "运行提示",
            l.sidebar.x + 14.0,
            tips_title_y,
            l.sidebar.w - 28.0,
            16.0,
            10.5,
            true,
            pal.text_muted,
            HAlign::Left,
            VAlign::Top,
        );
        let tips = [
            "后台运行：不移动鼠标、不抢占焦点。",
            "仅操作小号；小号切到前台或最小化时自动暂停。",
            "宝箱、3倍经验、3倍金钱广告均有机会获得情报。",
        ];
        let mut ty = tips_title_y + 22.0;
        let tip_x = l.sidebar.x + 14.0;
        let tip_w = l.sidebar.w - 28.0;
        for tip in tips {
            let lines = p.wrap_lines(tip, 10.5, false, tip_w - 12.0, 2);
            let need = lines.len() as f32 * 15.5 + 7.0;
            if ty + need > l.theme_label_y - 8.0 {
                break;
            }
            p.fill_circle(tip_x + 3.0, ty + 7.0, 2.2, theme::alpha(pal.accent, 190));
            for (i, line) in lines.iter().enumerate() {
                p.text(
                    line,
                    tip_x + 12.0,
                    ty + i as f32 * 15.5,
                    tip_w - 12.0,
                    16.0,
                    10.5,
                    false,
                    pal.text_secondary,
                    HAlign::Left,
                    VAlign::Top,
                );
            }
            ty += need;
        }

        p.text(
            "外观",
            l.sidebar.x + 14.0,
            l.theme_label_y,
            l.sidebar.w - 28.0,
            16.0,
            10.5,
            true,
            pal.text_muted,
            HAlign::Left,
            VAlign::Top,
        );
        let ti = l.theme_inner;
        p.fill_round(ti.x - 3.0, ti.y, ti.w + 6.0, ti.h, 17.0, pal.input_bg);
        p.stroke_round(
            ti.x - 2.5,
            ti.y + 0.5,
            ti.w + 5.0,
            ti.h - 1.0,
            16.5,
            pal.border,
            0.8,
        );
        let seg_w = ti.w / 3.0;
        let thumb_w = seg_w - 4.0;
        let thumb_x = ti.x + 2.0 + self.theme_pos * seg_w;
        p.fill_round_gradient(
            thumb_x,
            ti.y + 2.0,
            thumb_w,
            ti.h - 4.0,
            (ti.h - 4.0) * 0.5,
            pal.accent,
            pal.accent2,
            true,
        );
        for i in 0..3 {
            let seg = l.theme_segs[i];
            let id = WidgetId::Theme(i);
            let hv = self.hover_value(id);
            let active_amount = (1.0 - (self.theme_pos - i as f32).abs()).clamp(0.0, 1.0);
            if hv > 0.01 && active_amount < 0.5 {
                p.fill_round(
                    seg.x + 2.0,
                    seg.y + 2.0,
                    seg.w - 4.0,
                    seg.h - 4.0,
                    (seg.h - 4.0) * 0.5,
                    theme::alpha(
                        pal.panel_hover,
                        ((pal.panel_hover >> 24) as f32 * hv * 0.7) as u8,
                    ),
                );
            }
            let text_color = theme::lerp_color(
                theme::lerp_color(pal.text_secondary, pal.text, hv),
                pal.accent_text,
                active_amount,
            );
            p.text(
                THEME_LABELS[i],
                seg.x,
                seg.y - 0.5,
                seg.w,
                seg.h,
                10.5,
                active_amount > 0.5,
                text_color,
                HAlign::Center,
                VAlign::Middle,
            );
        }
        p.text(
            COPYRIGHT_UI,
            l.sidebar.x + 14.0,
            l.sidebar.bottom() - 26.0,
            l.sidebar.w - 28.0,
            14.0,
            9.5,
            false,
            pal.text_muted,
            HAlign::Center,
            VAlign::Middle,
        );
    }

    fn render_windows(&mut self, p: &mut Painter, pal: &Palette, l: &Layout) {
        let card = l.windows_card;
        p.text(
            "游戏窗口",
            card.x + 18.0,
            card.y + 14.0,
            card.w * 0.5,
            22.0,
            15.0,
            true,
            pal.text,
            HAlign::Left,
            VAlign::Top,
        );
        let small_count = self
            .statuses
            .iter()
            .filter(|s| s.effective_role == Role::Small)
            .count();
        let big_count = self
            .statuses
            .iter()
            .filter(|s| s.effective_role == Role::Big)
            .count();
        let summary = if self.statuses.is_empty() {
            "未检测到《三国全明星》窗口".to_string()
        } else {
            format!(
                "检测到 {} 个窗口 · 小号 {} · 大号 {}",
                self.statuses.len(),
                small_count,
                big_count
            )
        };
        p.text(
            &summary,
            card.x + card.w * 0.42,
            card.y + 17.0,
            card.w * 0.58 - 18.0,
            18.0,
            11.0,
            false,
            pal.text_secondary,
            HAlign::Right,
            VAlign::Top,
        );

        let shown = self.statuses.len().min(4);
        if shown == 0 {
            let er = Rect::new(card.x + 16.0, card.y + 42.0, card.w - 32.0, 40.0);
            p.fill_round(er.x, er.y, er.w, er.h, 13.0, pal.input_bg);
            p.text(
                "请先打开《三国全明星》小游戏窗口",
                er.x,
                er.y,
                er.w,
                er.h,
                12.0,
                false,
                pal.text_muted,
                HAlign::Center,
                VAlign::Middle,
            );
        }

        for idx in 0..shown {
            let row = l.window_rows[idx];
            let status = &self.statuses[idx];
            let hwnd = status.window.hwnd;
            let selected = self.selected_hwnd == Some(hwnd);
            let id = WidgetId::WindowRow(hwnd);
            let hv = self.hover_value(id);
            let bg = if selected {
                pal.panel_selected
            } else {
                theme::lerp_color(theme::argb(0, 255, 255, 255), pal.panel_hover, hv)
            };
            p.fill_round(row.x, row.y, row.w, row.h, 12.0, bg);
            if selected {
                p.stroke_round(
                    row.x + 0.5,
                    row.y + 0.5,
                    row.w - 1.0,
                    row.h - 1.0,
                    11.5,
                    pal.panel_selected_border,
                    1.0,
                );
            } else if hv > 0.02 {
                p.stroke_round(
                    row.x + 0.5,
                    row.y + 0.5,
                    row.w - 1.0,
                    row.h - 1.0,
                    11.5,
                    pal.border_strong,
                    0.8,
                );
            }

            let override_role = self.overrides.get(&hwnd).copied();
            let (role_text, role_color) = if let Some(role) = override_role {
                (
                    if role == Role::Small {
                        "小号 · 手动"
                    } else {
                        "大号 · 手动"
                    },
                    if role == Role::Small {
                        pal.green
                    } else {
                        pal.blue
                    },
                )
            } else {
                match status.auto_role {
                    Role::Small => ("小号", pal.green),
                    Role::Big => ("大号", pal.blue),
                    Role::Unknown => ("待确认", pal.amber),
                }
            };
            let icon_rect = Rect::new(row.x + 10.0, row.y + 9.0, 30.0, 30.0);
            p.fill_round(
                icon_rect.x,
                icon_rect.y,
                icon_rect.w,
                icon_rect.h,
                10.0,
                theme::alpha(role_color, 42),
            );
            p.text(
                if role_color == pal.green {
                    "小"
                } else if role_color == pal.blue {
                    "大"
                } else {
                    "?"
                },
                icon_rect.x,
                icon_rect.y - 0.5,
                icon_rect.w,
                icon_rect.h,
                12.5,
                true,
                role_color,
                HAlign::Center,
                VAlign::Middle,
            );

            let pill_w = (p.measure_text_width(role_text, 10.5, true) + 22.0).max(54.0);
            let pill = Rect::new(
                row.right() - 12.0 - pill_w,
                row.y + (row.h - 23.0) * 0.5,
                pill_w,
                23.0,
            );
            p.fill_round(
                pill.x,
                pill.y,
                pill.w,
                pill.h,
                pill.h * 0.5,
                theme::alpha(role_color, 36),
            );
            p.stroke_round(
                pill.x + 0.5,
                pill.y + 0.5,
                pill.w - 1.0,
                pill.h - 1.0,
                pill.h * 0.5 - 0.5,
                theme::alpha(role_color, 90),
                0.8,
            );
            p.text(
                role_text,
                pill.x,
                pill.y - 0.5,
                pill.w,
                pill.h,
                10.5,
                true,
                role_color,
                HAlign::Center,
                VAlign::Middle,
            );

            let text_x = icon_rect.right() + 10.0;
            let text_w = (pill.x - 8.0 - text_x).max(40.0);
            p.text(
                &format!("PID {}", status.window.pid),
                text_x,
                row.y + 7.0,
                text_w,
                19.0,
                12.5,
                true,
                pal.text,
                HAlign::Left,
                VAlign::Top,
            );
            let rect = status.window.window_rect;
            let (cw, ch) = status.window.client_size;
            let mut sub = format!("({}, {}) · {}×{}", rect.0, rect.1, cw, ch);
            if status.window.minimized {
                sub.push_str(" · 已最小化");
            } else if !status.on_main_screen {
                sub.push_str(" · 非主界面");
            }
            p.text(
                &sub,
                text_x,
                row.y + 25.0,
                text_w,
                17.0,
                11.0,
                false,
                pal.text_secondary,
                HAlign::Left,
                VAlign::Top,
            );
        }

        p.text(
            "手动纠正所选窗口",
            l.override_label.x,
            l.override_label.y,
            l.override_label.w,
            l.override_label.h,
            10.5,
            false,
            if self.selected_hwnd.is_some() {
                pal.text_secondary
            } else {
                pal.text_muted
            },
            HAlign::Left,
            VAlign::Middle,
        );
        let enabled = self.selected_hwnd.is_some();
        let container = Rect::new(
            l.override_segs[0].x - 3.0,
            l.override_segs[0].y,
            252.0 + 6.0,
            30.0,
        );
        p.fill_round(
            container.x,
            container.y,
            container.w,
            container.h,
            15.0,
            pal.input_bg,
        );
        p.stroke_round(
            container.x + 0.5,
            container.y + 0.5,
            container.w - 1.0,
            container.h - 1.0,
            14.5,
            pal.border,
            0.8,
        );
        let selected_override = self
            .selected_hwnd
            .and_then(|h| self.overrides.get(&h).copied())
            .map(|r| if r == Role::Big { 1 } else { 2 })
            .unwrap_or(0);
        for i in 0..3 {
            let seg = l.override_segs[i];
            let id = WidgetId::Override(i);
            let hv = if enabled { self.hover_value(id) } else { 0.0 };
            let active = enabled && selected_override == i;
            if active {
                let inner = Rect::new(seg.x + 2.0, seg.y + 3.0, seg.w - 4.0, seg.h - 6.0);
                p.fill_round(
                    inner.x,
                    inner.y,
                    inner.w,
                    inner.h,
                    inner.h * 0.5,
                    pal.tab_active,
                );
                p.stroke_round(
                    inner.x + 0.5,
                    inner.y + 0.5,
                    inner.w - 1.0,
                    inner.h - 1.0,
                    inner.h * 0.5 - 0.5,
                    pal.panel_selected_border,
                    0.8,
                );
            } else if hv > 0.01 && enabled {
                p.fill_round(
                    seg.x + 2.0,
                    seg.y + 3.0,
                    seg.w - 4.0,
                    seg.h - 6.0,
                    (seg.h - 6.0) * 0.5,
                    theme::alpha(
                        pal.panel_hover,
                        ((pal.panel_hover >> 24) as f32 * hv * 0.6) as u8,
                    ),
                );
            }
            let color = if !enabled {
                pal.text_muted
            } else if active {
                theme::lerp_color(pal.accent, pal.text, 0.15)
            } else {
                theme::lerp_color(pal.text_secondary, pal.text, hv)
            };
            p.text(
                OVERRIDE_LABELS[i],
                seg.x,
                seg.y - 0.5,
                seg.w,
                seg.h,
                10.5,
                active,
                color,
                HAlign::Center,
                VAlign::Middle,
            );
        }
    }

    fn render_quota(&mut self, p: &mut Painter, pal: &Palette, l: &Layout) {
        let card = l.quota_card;
        p.text(
            "今日广告额度",
            card.x + 18.0,
            card.y + 14.0,
            card.w * 0.5,
            22.0,
            15.0,
            true,
            pal.text,
            HAlign::Left,
            VAlign::Top,
        );
        p.text(
            "全部小号合计 · 0 点重置",
            card.x + card.w * 0.5,
            card.y + 17.0,
            card.w * 0.5 - 18.0,
            18.0,
            10.5,
            false,
            pal.text_muted,
            HAlign::Right,
            VAlign::Top,
        );
        let gap = 14.0;
        let inner_x = card.x + 18.0;
        let inner_w = card.w - 36.0;
        let col_w = (inner_w - gap * 2.0) / 3.0;
        let items = [
            (
                "总广告",
                self.daily.total_ads,
                DAILY_TOTAL_LIMIT,
                pal.accent,
                Some(pal.accent2),
            ),
            (
                "3倍经验",
                self.daily.exp_ads,
                DAILY_BOOST_LIMIT,
                pal.violet,
                None,
            ),
            (
                "3倍金钱",
                self.daily.money_ads,
                DAILY_BOOST_LIMIT,
                pal.teal,
                None,
            ),
        ];
        for (i, (label, value, limit, col1, col2)) in items.into_iter().enumerate() {
            let x = inner_x + i as f32 * (col_w + gap);
            let y = card.y + 44.0;
            p.fill_circle(x + 4.0, y + 10.0, 3.4, col1);
            p.text(
                label,
                x + 13.0,
                y,
                col_w - 13.0,
                18.0,
                11.0,
                false,
                pal.text_secondary,
                HAlign::Left,
                VAlign::Top,
            );
            let count_text = format!("{} / {}", value.min(limit), limit);
            p.text(
                &count_text,
                x,
                y + 20.0,
                col_w,
                24.0,
                16.0,
                true,
                pal.text,
                HAlign::Left,
                VAlign::Top,
            );
            let bar = Rect::new(x, card.bottom() - 28.0, col_w, 6.0);
            p.fill_round(bar.x, bar.y, bar.w, bar.h, 3.0, pal.input_bg);
            let frac = if limit == 0 {
                0.0
            } else {
                (value as f32 / limit as f32).clamp(0.0, 1.0)
            };
            if frac > 0.0 {
                let fw = (bar.w * frac).max(6.0);
                if let Some(c2) = col2 {
                    p.fill_round_gradient(bar.x, bar.y, fw, bar.h, 3.0, col1, c2, false);
                } else {
                    p.fill_round(bar.x, bar.y, fw, bar.h, 3.0, col1);
                }
            }
        }
    }

    fn render_log(&mut self, p: &mut Painter, pal: &Palette, l: &Layout) {
        let card = l.log_card;
        p.text(
            "运行日志",
            card.x + 18.0,
            card.y + 14.0,
            card.w * 0.5,
            22.0,
            15.0,
            true,
            pal.text,
            HAlign::Left,
            VAlign::Top,
        );
        p.text(
            &format!("{} 条", self.logs.len()),
            card.x + card.w * 0.5,
            card.y + 17.0,
            card.w * 0.5 - 18.0,
            18.0,
            10.5,
            false,
            pal.text_muted,
            HAlign::Right,
            VAlign::Top,
        );
        let area = l.log_area;
        p.fill_round(area.x, area.y, area.w, area.h, 14.0, pal.log_bg);
        p.stroke_round(
            area.x + 0.5,
            area.y + 0.5,
            area.w - 1.0,
            area.h - 1.0,
            13.5,
            pal.border,
            0.8,
        );

        if self.logs.is_empty() {
            p.text(
                "暂无运行日志",
                area.x,
                area.y,
                area.w,
                area.h,
                12.0,
                false,
                pal.text_muted,
                HAlign::Center,
                VAlign::Middle,
            );
            return;
        }

        let view_h = area.h;
        let content_h = self.logs.len() as f32 * LOG_LINE_H + LOG_PAD * 2.0;
        let max_scroll = (content_h - view_h).max(0.0);
        self.log_max_scroll = max_scroll;
        if self.log_auto_scroll {
            self.log_scroll = max_scroll;
        } else {
            self.log_scroll = self.log_scroll.clamp(0.0, max_scroll);
        }
        let scroll = self.log_scroll;
        let start_idx = ((scroll - LOG_PAD).max(0.0) / LOG_LINE_H).floor() as usize;
        let max_visible = (view_h / LOG_LINE_H).ceil() as usize + 2;
        let end_idx = (start_idx + max_visible).min(self.logs.len());

        for idx in start_idx..end_idx {
            let y = area.y + LOG_PAD + idx as f32 * LOG_LINE_H - scroll;
            if y + LOG_LINE_H < area.y || y > area.bottom() {
                continue;
            }
            let entry = &self.logs[idx];
            p.text(
                &format!("[{}]", entry.time),
                area.x + 12.0,
                y,
                68.0,
                LOG_LINE_H,
                11.5,
                false,
                pal.text_muted,
                HAlign::Left,
                VAlign::Middle,
            );
            let msg = entry.message.as_str();
            let color = if msg.starts_with("需要处理")
                || msg.contains("失败")
                || msg.contains("异常")
                || msg.contains("未识别")
                || msg.contains("未完成")
            {
                pal.red
            } else if msg.contains("已获得情报")
                || msg.contains("广告完成")
                || msg.starts_with("—— 开始运行")
            {
                theme::lerp_color(pal.green, pal.text, if pal.dark { 0.25 } else { 0.10 })
            } else {
                pal.text
            };
            p.text(
                msg,
                area.x + 82.0,
                y,
                (area.w - 100.0).max(40.0),
                LOG_LINE_H,
                11.5,
                false,
                color,
                HAlign::Left,
                VAlign::Middle,
            );
        }

        if max_scroll > 0.5 {
            let track_x = area.right() - 9.0;
            let track_y = area.y + 9.0;
            let track_h = area.h - 18.0;
            p.fill_round(
                track_x,
                track_y,
                3.5,
                track_h,
                1.75,
                theme::alpha(pal.scrollbar, 40),
            );
            let thumb_h = ((view_h / content_h) * track_h).max(22.0).min(track_h);
            let ratio = if max_scroll > 0.0 {
                (scroll / max_scroll).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let thumb_y = track_y + ratio * (track_h - thumb_h);
            p.fill_round(track_x, thumb_y, 3.5, thumb_h, 1.75, pal.scrollbar);
        }
    }
}

impl Drop for UiState {
    fn drop(&mut self) {
        unsafe {
            if self.anim_timer_on && !self.hwnd.is_null() {
                KillTimer(self.hwnd, TIMER_ANIM);
            }
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_utf16(dst: &mut [u16], s: &str) {
    for v in dst.iter_mut() {
        *v = 0;
    }
    for (i, c) in s.encode_utf16().take(dst.len().saturating_sub(1)).enumerate() {
        dst[i] = c;
    }
}

fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam & 0xFFFF) as u16 as i16 as f32;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32;
    (x, y)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        let ptr = cs.lpCreateParams as *mut UiState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        (*ptr).hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut UiState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;
    match msg {
        WM_CREATE => {
            let dpi = GetDpiForWindow(hwnd);
            state.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            state.system_dark = theme::system_uses_dark();
            state.effective_dark = theme::effective_dark(state.theme_mode, state.system_dark);
            state.target_pal = theme::palette_for(state.effective_dark);
            state.apply_window_theme();
            SetTimer(hwnd, TIMER_EVENTS, 100, None);
            SetTimer(hwnd, TIMER_SCAN, 1500, None);
            state.add_tray();
            state.refresh_windows();
            state.invalidate();
            0
        }
        WM_PAINT => {
            state.paint_client();
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            let w = (lparam & 0xFFFF) as i32;
            let h = ((lparam >> 16) & 0xFFFF) as i32;
            if w > 0 && h > 0 {
                state.client_w = w as f32 / state.scale.max(0.1);
                state.client_h = h as f32 / state.scale.max(0.1);
            }
            state.invalidate();
            0
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam as *mut MINMAXINFO);
            let scale = state.scale.max(0.5);
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: (840.0 * scale) as i32,
                bottom: (620.0 * scale) as i32,
            };
            AdjustWindowRectEx(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0);
            info.ptMinTrackSize.x = rc.right - rc.left;
            info.ptMinTrackSize.y = rc.bottom - rc.top;
            return 0;
        }
        WM_DPICHANGED => {
            let dpi = GetDpiForWindow(hwnd);
            state.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            let suggested = &*(lparam as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                0x0004 | 0x0010,
            );
            state.invalidate();
            0
        }
        WM_SETTINGCHANGE => {
            let old_dark = state.effective_dark;
            state.system_dark = theme::system_uses_dark();
            if state.theme_mode == ThemeMode::System {
                let dark = theme::effective_dark(ThemeMode::System, state.system_dark);
                if dark != old_dark {
                    let old_pal = state.current_palette();
                    let new_pal = theme::palette_for(dark);
                    state.effective_dark = dark;
                    state.target_pal = new_pal.clone();
                    state.theme_anim = Some(ThemeAnim {
                        from: old_pal,
                        to: new_pal,
                        started: Instant::now(),
                        duration: 0.22,
                    });
                    state.apply_window_theme();
                    state.request_anim();
                    state.invalidate();
                }
            }
            0
        }
        WM_TIMER => {
            match wparam {
                TIMER_EVENTS => state.handle_events(),
                TIMER_SCAN => state.refresh_windows(),
                TIMER_ANIM => state.advance_animations(),
                _ => {}
            }
            0
        }
        WM_MOUSEMOVE => {
            if !state.mouse_tracking {
                state.mouse_tracking = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
            let (px, py) = lparam_xy(lparam);
            let lx = px / state.scale.max(0.1);
            let ly = py / state.scale.max(0.1);
            let hit = state.hit_test(lx, ly);
            state.set_hovered(hit);
            if state.pressed.is_some() {
                state.invalidate();
            }
            0
        }
        WM_MOUSELEAVE => {
            state.mouse_tracking = false;
            state.set_hovered(None);
            0
        }
        WM_LBUTTONDOWN => {
            let (px, py) = lparam_xy(lparam);
            let lx = px / state.scale.max(0.1);
            let ly = py / state.scale.max(0.1);
            let hit = state.hit_test(lx, ly);
            state.pressed = hit;
            if hit.is_some() {
                SetCapture(hwnd);
            }
            state.invalidate();
            0
        }
        WM_LBUTTONUP => {
            let pressed = state.pressed.take();
            ReleaseCapture();
            let (px, py) = lparam_xy(lparam);
            let lx = px / state.scale.max(0.1);
            let ly = py / state.scale.max(0.1);
            let hit = state.hit_test(lx, ly);
            if pressed.is_some() && pressed == hit {
                if let Some(id) = pressed {
                    state.activate(id);
                }
            }
            state.invalidate();
            0
        }
        WM_CAPTURECHANGED => {
            state.pressed = None;
            state.invalidate();
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as u16 as i16;
            let steps = delta as f32 / 120.0;
            let mut pt = POINT {
                x: (lparam & 0xFFFF) as u16 as i16 as i32,
                y: ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            let lx = pt.x as f32 / state.scale.max(0.1);
            let ly = pt.y as f32 / state.scale.max(0.1);
            let l = state.layout();
            if l.log_card.contains(lx, ly) {
                if state.log_auto_scroll {
                    state.log_scroll = state.log_max_scroll;
                }
                state.log_scroll =
                    (state.log_scroll - steps * LOG_LINE_H * 3.0).max(0.0);
                if steps > 0.0 {
                    state.log_auto_scroll = false;
                } else if state.log_scroll >= state.log_max_scroll - 1.0 {
                    state.log_auto_scroll = true;
                }
                state.invalidate();
            }
            0
        }
        WM_TRAYICON => {
            let event = (lparam as u32) & 0xFFFF;
            if event == windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP
                || event == windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK
            {
                state.show_window();
            } else if event == windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP {
                state.show_tray_menu();
            }
            0
        }
        WM_COMMAND => {
            match (wparam & 0xFFFF) as i32 {
                TRAY_SHOW => state.show_window(),
                TRAY_START => state.start_automation(),
                TRAY_PAUSE => state.on_pause_clicked(),
                TRAY_QUIT => state.quit_app(),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            if state.really_quit {
                DestroyWindow(hwnd);
            } else {
                ShowWindow(hwnd, SW_HIDE);
                if !state.tray_hide_notified {
                    state.tray_hide_notified = true;
                    state.balloon(
                        "三国全明星开箱助手",
                        "已最小化到系统托盘，程序继续在后台运行。",
                        false,
                        4000,
                    );
                }
            }
            0
        }
        WM_DESTROY => {
            state.stop_worker_blocking();
            state.remove_tray();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_gui() -> i32 {
    win::ensure_dpi_awareness();
    let gp_token = gfx::init_gdiplus();
    unsafe {
        let hinst = GetModuleHandleW(null_mut());
        let mut icon = LoadIconW(hinst, 1usize as *const u16);
        if icon.is_null() {
            icon = LoadIconW(
                null_mut(),
                windows_sys::Win32::UI::WindowsAndMessaging::IDI_APPLICATION,
            );
        }
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        let (tx, rx) = mpsc::channel();
        let state = Box::new(UiState::new(hinst, icon, tx, rx));
        let app_ptr = Box::into_raw(state);
        let class_w = wide(CLASS_NAME);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon,
            hCursor: cursor,
            hbrBackground: null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_w.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc);
        let title_w = wide("三国全明星开箱助手");
        let sys_dpi = GetDpiForSystem();
        let scale = if sys_dpi == 0 {
            1.0
        } else {
            sys_dpi as f32 / 96.0
        };
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: (940.0 * scale) as i32,
            bottom: (700.0 * scale) as i32,
        };
        AdjustWindowRectEx(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0);
        let hwnd = CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0x80000000u32 as i32,
            0x80000000u32 as i32,
            rc.right - rc.left,
            rc.bottom - rc.top,
            null_mut(),
            null_mut(),
            hinst,
            app_ptr as *const c_void,
        );
        if hwnd.is_null() {
            drop(Box::from_raw(app_ptr));
            gfx::shutdown_gdiplus(gp_token);
            return 1;
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        UpdateWindow(hwnd);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let exit_code = msg.wParam as i32;
        drop(Box::from_raw(app_ptr));
        gfx::shutdown_gdiplus(gp_token);
        exit_code
    }
}
