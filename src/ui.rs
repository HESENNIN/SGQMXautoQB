use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};

use windows_sys::Win32::Foundation::{HWND, HINSTANCE, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, InvalidateRect, SetBkColor, SetBkMode, SetTextColor,
    UpdateWindow, HBRUSH, HDC, HFONT, HGDIOBJ,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Controls::{EM_REPLACESEL, EM_SCROLLCARET, EM_SETSEL};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetClientRect, GetCursorPos, GetDlgCtrlID, GetDlgItem,
    GetMessageW, GetWindowLongPtrW, LoadCursorW, LoadIconW,
    MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowTextW, ShowWindow, TrackPopupMenu, TranslateMessage,
    BS_PUSHBUTTON, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE,
    CREATESTRUCTW, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GWLP_USERDATA, IDC_ARROW,
    LBN_SELCHANGE, LBS_NOTIFY, LBS_NOINTEGRALHEIGHT, LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT,
    LB_SETCURSEL, MB_ICONASTERISK, MB_ICONEXCLAMATION, MF_SEPARATOR,
    MF_STRING, MSG, SW_HIDE, SW_SHOWNORMAL, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NCCREATE, WM_NULL,
    WM_RBUTTONUP, WM_SETFONT, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_BORDER, WS_CHILD,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

use crate::automation::{RunState, SourceSelection, WorkerEvent, WorkerHandle};
use crate::logging;
use crate::scanner;
use crate::vision::Role;
use crate::win;

const CLASS_NAME: &str = "SanguoAssistantMainWnd";
const TIMER_EVENTS: usize = 1;
const TIMER_SCAN: usize = 2;
const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;

const ID_STATUS: i32 = 101;
const ID_HINT: i32 = 102;
const ID_SUMMARY: i32 = 103;
const ID_LIST: i32 = 104;
const ID_OVERRIDE_LABEL: i32 = 105;
const ID_OVERRIDE: i32 = 106;
const ID_HINT2: i32 = 107;
const ID_SRC_LABEL: i32 = 110;
const ID_SRC_CHEST: i32 = 111;
const ID_SRC_EXP: i32 = 112;
const ID_SRC_MONEY: i32 = 113;
const ID_START: i32 = 201;
const ID_PAUSE: i32 = 202;
const ID_STOP: i32 = 203;
const ID_LOG: i32 = 301;
const ID_LOG_LABEL: i32 = 302;
const ID_TRAY_SHOW: i32 = 401;
const ID_TRAY_START: i32 = 402;
const ID_TRAY_PAUSE: i32 = 403;
const ID_TRAY_QUIT: i32 = 404;

const TEXT_COLOR_DARK: u32 = 0x00222222;
const TEXT_COLOR_GRAY: u32 = 0x00666666;
const COLOR_IDLE: u32 = 0x00555555;
const COLOR_RUNNING: u32 = 0x00c06515;
const COLOR_PAUSED: u32 = 0x00006ab2;
const COLOR_ATTENTION: u32 = 0x002828c6;
const COLOR_DONE: u32 = 0x00327d2e;
const COLOR_BG: u32 = 0x00f8f6f5;
const COLOR_WHITE: u32 = 0x00ffffff;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn set_text(hwnd: HWND, text: &str) {
    let w = wide(text);
    unsafe {
        SetWindowTextW(hwnd, w.as_ptr());
    }
}

unsafe fn create_child(
    parent: HWND,
    hinst: HINSTANCE,
    class: &str,
    text: &str,
    style: u32,
    exstyle: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
) -> HWND {
    let class_w = wide(class);
    let text_w = wide(text);
    CreateWindowExW(
        exstyle,
        class_w.as_ptr(),
        text_w.as_ptr(),
        style,
        x,
        y,
        w,
        h,
        parent,
        id as usize as *mut c_void,
        hinst,
        null(),
    )
}

fn make_font(height: i32, weight: i32, face: &str) -> HFONT {
    let face_w = wide(face);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            face_w.as_ptr(),
        )
    }
}

fn copy_utf16(dst: &mut [u16], s: &str) {
    for v in dst.iter_mut() {
        *v = 0;
    }
    for (i, c) in s.encode_utf16().take(dst.len().saturating_sub(1)).enumerate() {
        dst[i] = c;
    }
}

fn state_color(state: RunState) -> u32 {
    match state {
        RunState::Idle => COLOR_IDLE,
        RunState::Running => COLOR_RUNNING,
        RunState::Paused => COLOR_PAUSED,
        RunState::Attention => COLOR_ATTENTION,
        RunState::Done => COLOR_DONE,
    }
}

struct UiState {
    hwnd: HWND,
    hinst: HINSTANCE,
    icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,
    bg_brush: HBRUSH,
    white_brush: HBRUSH,
    font_ui: HFONT,
    font_status: HFONT,
    font_log: HFONT,
    overrides: HashMap<isize, Role>,
    role_cache: HashMap<isize, Role>,
    worker: Option<WorkerHandle>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
    run_state: RunState,
    paused_manual: bool,
    list_hwnds: Vec<isize>,
    list_texts: Vec<String>,
    selected: Option<isize>,
    tray_added: bool,
    tray_hide_notified: bool,
    really_quit: bool,
    status_color: u32,
}

impl UiState {
    fn new(
        hinst: HINSTANCE,
        icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,
        tx: Sender<WorkerEvent>,
        rx: Receiver<WorkerEvent>,
    ) -> Self {
        let bg_brush = unsafe { CreateSolidBrush(COLOR_BG) };
        let white_brush = unsafe { CreateSolidBrush(COLOR_WHITE) };
        let font_ui = make_font(-14, 400, "Microsoft YaHei UI");
        let font_status = make_font(-20, 700, "Microsoft YaHei UI");
        let font_log = make_font(-14, 400, "Microsoft YaHei UI");
        Self {
            hwnd: null_mut(),
            hinst,
            icon,
            bg_brush,
            white_brush,
            font_ui,
            font_status,
            font_log,
            overrides: HashMap::new(),
            role_cache: scanner::load_role_cache(),
            worker: None,
            tx,
            rx,
            run_state: RunState::Idle,
            paused_manual: false,
            list_hwnds: Vec::new(),
            list_texts: Vec::new(),
            selected: None,
            tray_added: false,
            tray_hide_notified: false,
            really_quit: false,
            status_color: COLOR_IDLE,
        }
    }

    fn child(&self, id: i32) -> HWND {
        unsafe { GetDlgItem(self.hwnd, id) }
    }

    fn create_controls(&mut self) {
        let hwnd = self.hwnd;
        let hinst = self.hinst;
        let base_static = WS_CHILD | WS_VISIBLE;
        unsafe {
            create_child(
                hwnd,
                hinst,
                "STATIC",
                "待机中",
                base_static,
                0,
                14,
                14,
                600,
                28,
                ID_STATUS,
            );
            create_child(
                hwnd,
                hinst,
                "STATIC",
                "后台运行：不移动鼠标、不抢占焦点；仅当小号窗口被切到前台或最小化时自动暂停。",
                base_static,
                0,
                14,
                46,
                600,
                20,
                ID_HINT,
            );
            create_child(
                hwnd,
                hinst,
                "STATIC",
                "正在扫描窗口…",
                base_static,
                0,
                14,
                70,
                600,
                20,
                ID_SUMMARY,
            );
            create_child(
                hwnd,
                hinst,
                "LISTBOX",
                "",
                WS_CHILD
                    | WS_VISIBLE
                    | WS_BORDER
                    | WS_VSCROLL
                    | LBS_NOTIFY as u32
                    | LBS_NOINTEGRALHEIGHT as u32,
                0,
                14,
                94,
                600,
                86,
                ID_LIST,
            );
            create_child(
                hwnd,
                hinst,
                "STATIC",
                "手动纠正所选窗口：",
                base_static,
                0,
                14,
                186,
                150,
                22,
                ID_OVERRIDE_LABEL,
            );
            let combo = create_child(
                hwnd,
                hinst,
                "COMBOBOX",
                "",
                WS_CHILD | WS_VISIBLE | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                0,
                164,
                182,
                180,
                220,
                ID_OVERRIDE,
            );
            for item in ["自动", "强制大号", "强制小号"] {
                let w = wide(item);
                SendMessageW(combo, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            }
            SendMessageW(combo, CB_SETCURSEL, 0, 0);
            create_child(
                hwnd,
                hinst,
                "STATIC",
                "只操作判定为“小号”的窗口；若自动判定有误，可在上方手动指定。",
                base_static,
                0,
                14,
                212,
                600,
                20,
                ID_HINT2,
            );
            create_child(
                hwnd,
                hinst,
                "STATIC",
                "广告来源：",
                base_static,
                0,
                14,
                240,
                80,
                22,
                ID_SRC_LABEL,
            );
            for (text, id, x) in [
                ("开宝箱", ID_SRC_CHEST, 98),
                ("3倍经验", ID_SRC_EXP, 186),
                ("3倍金钱", ID_SRC_MONEY, 280),
            ] {
                let check = create_child(
                    hwnd,
                    hinst,
                    "BUTTON",
                    text,
                    WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX,
                    0,
                    x,
                    240,
                    90,
                    22,
                    id,
                );
                SendMessageW(check, BM_SETCHECK, 1, 0);
            }
            create_child(
                hwnd,
                hinst,
                "BUTTON",
                "开始",
                WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                0,
                14,
                270,
                90,
                30,
                ID_START,
            );
            create_child(
                hwnd,
                hinst,
                "BUTTON",
                "暂停",
                WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                0,
                114,
                270,
                100,
                30,
                ID_PAUSE,
            );
            create_child(
                hwnd,
                hinst,
                "BUTTON",
                "停止",
                WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                0,
                224,
                270,
                90,
                30,
                ID_STOP,
            );
            create_child(
                hwnd,
                hinst,
                "STATIC",
                "运行日志",
                base_static,
                0,
                14,
                310,
                300,
                20,
                ID_LOG_LABEL,
            );
            create_child(
                hwnd,
                hinst,
                "EDIT",
                "",
                WS_CHILD
                    | WS_VISIBLE
                    | WS_BORDER
                    | WS_VSCROLL
                    | (ES_MULTILINE as u32)
                    | (ES_READONLY as u32)
                    | (ES_AUTOVSCROLL as u32),
                0,
                14,
                332,
                600,
                240,
                ID_LOG,
            );
            for id in [
                ID_STATUS,
                ID_HINT,
                ID_SUMMARY,
                ID_LIST,
                ID_OVERRIDE_LABEL,
                ID_OVERRIDE,
                ID_HINT2,
                ID_SRC_LABEL,
                ID_SRC_CHEST,
                ID_SRC_EXP,
                ID_SRC_MONEY,
                ID_START,
                ID_PAUSE,
                ID_STOP,
                ID_LOG_LABEL,
                ID_LOG,
            ] {
                let ctrl = GetDlgItem(hwnd, id);
                let font = if id == ID_STATUS {
                    self.font_status
                } else if id == ID_LOG {
                    self.font_log
                } else {
                    self.font_ui
                };
                SendMessageW(ctrl, WM_SETFONT, font as usize, 1);
            }
        }
        let mut rect: RECT = unsafe { zeroed() };
        unsafe {
            GetClientRect(hwnd, &mut rect);
        }
        self.layout(rect.right - rect.left, rect.bottom - rect.top);
    }

    fn layout(&self, width: i32, height: i32) {
        let m = 14;
        let content_w = (width - 2 * m).max(120);
        let mut y = 12;
        unsafe {
            let place = |id: i32, x: i32, y: i32, w: i32, h: i32| {
                let ctrl = GetDlgItem(self.hwnd, id);
                if !ctrl.is_null() {
                    MoveWindow(ctrl, x, y, w, h, 1);
                }
            };
            place(ID_STATUS, m, y, content_w, 30);
            y += 32;
            place(ID_HINT, m, y, content_w, 20);
            y += 22;
            place(ID_SUMMARY, m, y, content_w, 20);
            y += 24;
            place(ID_LIST, m, y, content_w, 86);
            y += 92;
            place(ID_OVERRIDE_LABEL, m, y + 4, 150, 22);
            place(ID_OVERRIDE, m + 156, y, 190, 220);
            y += 30;
            place(ID_HINT2, m, y, content_w, 20);
            y += 24;
            place(ID_SRC_LABEL, m, y + 2, 80, 22);
            place(ID_SRC_CHEST, m + 84, y, 86, 22);
            place(ID_SRC_EXP, m + 174, y, 96, 22);
            place(ID_SRC_MONEY, m + 274, y, 96, 22);
            y += 28;
            place(ID_START, m, y, 90, 30);
            place(ID_PAUSE, m + 100, y, 100, 30);
            place(ID_STOP, m + 210, y, 90, 30);
            y += 40;
            place(ID_LOG_LABEL, m, y, 300, 20);
            y += 22;
            let log_h = (height - y - m).max(80);
            place(ID_LOG, m, y, content_w, log_h);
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

    fn append_log(&self, message: &str) {
        let log = self.child(ID_LOG);
        if log.is_null() {
            return;
        }
        let line = format!("[{}] {}\r\n", logging::hms(), message);
        unsafe {
            let len = SendMessageW(log, 0x000E, 0, 0) as usize;
            if len > 80000 {
                let empty = wide("");
                SetWindowTextW(log, empty.as_ptr());
            }
            let cur_len = SendMessageW(log, 0x000E, 0, 0) as usize;
            SendMessageW(log, EM_SETSEL, cur_len, cur_len as isize);
            let w = wide(&line);
            SendMessageW(log, EM_REPLACESEL, 0, w.as_ptr() as LPARAM);
            SendMessageW(log, EM_SCROLLCARET, 0, 0);
        }
    }

    fn handle_events(&mut self) {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            events.push(event);
        }
        for event in events {
            match event {
                WorkerEvent::Log(message) => self.append_log(&message),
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
        self.status_color = state_color(state);
        let label = self.child(ID_STATUS);
        set_text(label, message);
        unsafe {
            InvalidateRect(label, null(), 1);
        }
        self.update_controls();
        match state {
            RunState::Done => unsafe {
                MessageBeep(MB_ICONASTERISK);
            },
            RunState::Attention => {
                self.balloon("三国全明星开箱助手", message, true, 8000);
                unsafe {
                    MessageBeep(MB_ICONEXCLAMATION);
                }
            }
            _ => {}
        }
    }

    fn update_controls(&self) {
        let start = self.child(ID_START);
        let pause = self.child(ID_PAUSE);
        let stop = self.child(ID_STOP);
        if start.is_null() || pause.is_null() || stop.is_null() {
            return;
        }
        unsafe {
            if matches!(self.run_state, RunState::Idle | RunState::Done) {
                EnableWindow(start, 1);
                set_text(start, "开始");
            } else {
                EnableWindow(start, 0);
            }
            match self.run_state {
                RunState::Running => {
                    EnableWindow(pause, 1);
                    set_text(pause, "暂停");
                }
                RunState::Paused => {
                    if self.paused_manual {
                        EnableWindow(pause, 1);
                        set_text(pause, "继续");
                    } else {
                        EnableWindow(pause, 0);
                        set_text(pause, "自动暂停");
                    }
                }
                RunState::Attention => {
                    EnableWindow(pause, 1);
                    set_text(pause, "继续");
                }
                _ => {
                    EnableWindow(pause, 0);
                    set_text(pause, "暂停");
                }
            }
            let stoppable = matches!(
                self.run_state,
                RunState::Running | RunState::Paused | RunState::Attention
            );
            EnableWindow(stop, if stoppable { 1 } else { 0 });
            let editable = matches!(self.run_state, RunState::Idle | RunState::Done);
            for id in [ID_SRC_CHEST, ID_SRC_EXP, ID_SRC_MONEY] {
                let ctrl = self.child(id);
                if !ctrl.is_null() {
                    EnableWindow(ctrl, if editable { 1 } else { 0 });
                }
            }
        }
    }

    fn selected_sources(&self) -> SourceSelection {
        let checked = |id: i32| unsafe { SendMessageW(self.child(id), BM_GETCHECK, 0, 0) == 1 };
        SourceSelection {
            chest: checked(ID_SRC_CHEST),
            exp: checked(ID_SRC_EXP),
            money: checked(ID_SRC_MONEY),
        }
    }

    fn start_automation(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let sources = self.selected_sources();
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
        self.update_controls();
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

    fn current_selected_hwnd(&self) -> Option<isize> {
        let list = self.child(ID_LIST);
        if list.is_null() {
            return None;
        }
        let sel = unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) };
        if sel < 0 {
            None
        } else {
            self.list_hwnds.get(sel as usize).copied()
        }
    }

    fn update_combo_from_selection(&self) {
        let combo = self.child(ID_OVERRIDE);
        if combo.is_null() {
            return;
        }
        let hwnd = self.current_selected_hwnd().or(self.selected);
        match hwnd {
            None => unsafe {
                SendMessageW(combo, CB_SETCURSEL, (-1i32) as isize as usize, 0);
            },
            Some(h) => {
                let idx = match self.overrides.get(&h) {
                    Some(Role::Big) => 1,
                    Some(Role::Small) => 2,
                    _ => 0,
                };
                unsafe {
                    SendMessageW(combo, CB_SETCURSEL, idx, 0);
                }
            }
        }
    }

    fn refresh_windows(&mut self) {
        let before = self.role_cache.clone();
        let statuses = scanner::scan_windows(&self.overrides, &mut self.role_cache);
        let active: Vec<isize> = statuses.iter().map(|item| item.window.hwnd).collect();
        self.role_cache.retain(|hwnd, _| active.contains(hwnd));
        if self.role_cache != before {
            let _ = scanner::save_role_cache(&self.role_cache);
        }
        let small_count = statuses
            .iter()
            .filter(|item| item.effective_role == Role::Small)
            .count();
        let big_count = statuses
            .iter()
            .filter(|item| item.effective_role == Role::Big)
            .count();
        let summary = if statuses.is_empty() {
            "未检测到《三国全明星》窗口（请先打开游戏）".to_string()
        } else {
            format!(
                "检测到 {} 个游戏窗口：小号 {} 个，大号 {} 个",
                statuses.len(),
                small_count,
                big_count
            )
        };
        set_text(self.child(ID_SUMMARY), &summary);

        let prev_selected = self.current_selected_hwnd();
        let mut new_hwnds = Vec::with_capacity(statuses.len());
        let mut new_texts = Vec::with_capacity(statuses.len());
        for status in &statuses {
            let window = &status.window;
            let hwnd = window.hwnd;
            new_hwnds.push(hwnd);
            let role_text = match self.overrides.get(&hwnd) {
                Some(role) => format!("{}（手动）", role.label()),
                None if window.minimized => "最小化中".to_string(),
                None if status.auto_role == Role::Unknown => "待确认（非主界面）".to_string(),
                None => format!("{}（自动）", status.auto_role.label()),
            };
            let minimized = if window.minimized { "（已最小化）" } else { "" };
            new_texts.push(format!(
                "PID {} · ({}, {}) · {}×{}{} · 判定：{}",
                window.pid,
                window.window_rect.0,
                window.window_rect.1,
                window.client_size.0,
                window.client_size.1,
                minimized,
                role_text
            ));
        }
        if new_hwnds != self.list_hwnds || new_texts != self.list_texts {
            self.list_hwnds = new_hwnds;
            self.list_texts = new_texts;
            let list = self.child(ID_LIST);
            if !list.is_null() {
                unsafe {
                    SendMessageW(list, LB_RESETCONTENT, 0, 0);
                    for text in &self.list_texts {
                        let w = wide(text);
                        SendMessageW(list, LB_ADDSTRING, 0, w.as_ptr() as LPARAM);
                    }
                    let index = prev_selected
                        .and_then(|h| self.list_hwnds.iter().position(|&x| x == h))
                        .or_else(|| {
                            if self.list_hwnds.is_empty() {
                                None
                            } else {
                                Some(0)
                            }
                        });
                    match index {
                        Some(idx) => {
                            SendMessageW(list, LB_SETCURSEL, idx, 0);
                            self.selected = self.list_hwnds.get(idx).copied();
                        }
                        None => {
                            self.selected = None;
                        }
                    }
                }
            }
        }
        self.update_combo_from_selection();
    }

    fn on_list_selection_changed(&mut self) {
        self.selected = self.current_selected_hwnd();
        self.update_combo_from_selection();
    }

    fn on_combo_changed(&mut self) {
        let hwnd = match self.current_selected_hwnd().or(self.selected) {
            Some(h) => h,
            None => return,
        };
        if !self.list_hwnds.contains(&hwnd) {
            return;
        }
        let combo = self.child(ID_OVERRIDE);
        if combo.is_null() {
            return;
        }
        let idx = unsafe { SendMessageW(combo, CB_GETCURSEL, 0, 0) };
        match idx {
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
            let items = [
                ("显示主窗口", ID_TRAY_SHOW),
                ("开始", ID_TRAY_START),
                ("暂停 / 继续", ID_TRAY_PAUSE),
            ];
            for (text, id) in items {
                let w = wide(text);
                AppendMenuW(menu, MF_STRING, id as usize, w.as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let quit = wide("退出");
            AppendMenuW(menu, MF_STRING, ID_TRAY_QUIT as usize, quit.as_ptr());
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, self.hwnd, null());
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

    fn handle_command(&mut self, wparam: WPARAM) {
        let id = (wparam & 0xFFFF) as i32;
        let code = ((wparam >> 16) & 0xFFFF) as u32;
        match id {
            ID_START | ID_TRAY_START => self.start_automation(),
            ID_PAUSE | ID_TRAY_PAUSE => self.on_pause_clicked(),
            ID_STOP => self.on_stop_clicked(),
            ID_LIST if code == LBN_SELCHANGE => self.on_list_selection_changed(),
            ID_OVERRIDE if code == CBN_SELCHANGE => self.on_combo_changed(),
            ID_TRAY_SHOW => self.show_window(),
            ID_TRAY_QUIT => self.quit_app(),
            _ => {}
        }
    }

    fn handle_ctl_color(&self, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let hdc = wparam as HDC;
        let ctrl = lparam as HWND;
        let id = unsafe { GetDlgCtrlID(ctrl) };
        unsafe {
            if id == ID_LOG {
                SetBkMode(hdc, 2);
                SetBkColor(hdc, COLOR_WHITE);
                SetTextColor(hdc, TEXT_COLOR_DARK);
                self.white_brush as isize
            } else {
                SetBkMode(hdc, 1);
                let color = if id == ID_STATUS {
                    self.status_color
                } else if matches!(id, ID_HINT | ID_SUMMARY | ID_HINT2) {
                    TEXT_COLOR_GRAY
                } else {
                    TEXT_COLOR_DARK
                };
                SetTextColor(hdc, color);
                self.bg_brush as isize
            }
        }
    }
}

impl Drop for UiState {
    fn drop(&mut self) {
        unsafe {
            for handle in [
                self.font_ui,
                self.font_status,
                self.font_log,
                self.bg_brush,
                self.white_brush,
            ] {
                if !handle.is_null() {
                    DeleteObject(handle as HGDIOBJ);
                }
            }
        }
    }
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
            state.create_controls();
            SetTimer(hwnd, TIMER_EVENTS, 100, None);
            SetTimer(hwnd, TIMER_SCAN, 1500, None);
            state.add_tray();
            state.refresh_windows();
            state.update_controls();
            0
        }
        WM_TIMER => {
            match wparam {
                TIMER_EVENTS => state.handle_events(),
                TIMER_SCAN => state.refresh_windows(),
                _ => {}
            }
            0
        }
        WM_SIZE => {
            let w = (lparam & 0xFFFF) as i32;
            let h = ((lparam >> 16) & 0xFFFF) as i32;
            if w > 0 && h > 0 {
                state.layout(w, h);
            }
            0
        }
        WM_COMMAND => {
            state.handle_command(wparam);
            0
        }
        WM_CTLCOLORSTATIC => state.handle_ctl_color(wparam, lparam),
        WM_TRAYICON => {
            let event = (lparam as u32) & 0xFFFF;
            if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
                state.show_window();
            } else if event == WM_RBUTTONUP {
                state.show_tray_menu();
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
    unsafe {
        let hinst = GetModuleHandleW(null());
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
            hbrBackground: (*app_ptr).bg_brush,
            lpszMenuName: null(),
            lpszClassName: class_w.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc);
        let title_w = wide("三国全明星开箱助手");
        let hwnd = CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0x80000000u32 as i32,
            0x80000000u32 as i32,
            760,
            700,
            null_mut(),
            null_mut(),
            hinst,
            app_ptr as *const c_void,
        );
        if hwnd.is_null() {
            drop(Box::from_raw(app_ptr));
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
        exit_code
    }
}
