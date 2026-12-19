from __future__ import annotations

import ctypes
import time
from dataclasses import dataclass

import psutil
import win32api
import win32con
import win32gui
import win32process
import win32ui
from PIL import Image

GAME_TITLE = "三国全明星"
GAME_PROCESS = "WeChatAppEx.exe"
WINDOW_CLASS = "Chrome_WidgetWin_0"
PW_RENDERFULLCONTENT = 2

_REF_TITLEBAR_HEIGHT = 44
_REF_DPI = 96
_dpi_aware = False


def ensure_dpi_awareness() -> None:
    global _dpi_aware
    if _dpi_aware:
        return
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
    except Exception:
        try:
            ctypes.windll.user32.SetProcessDPIAware()
        except Exception:
            pass
    _dpi_aware = True


@dataclass(frozen=True)
class GameWindow:
    hwnd: int
    pid: int
    title: str
    process: str
    window_rect: tuple[int, int, int, int]
    client_origin: tuple[int, int]
    client_size: tuple[int, int]
    minimized: bool


def _process_name(pid: int) -> str:
    try:
        return psutil.Process(pid).name()
    except Exception:
        return ""


def find_game_windows() -> list[GameWindow]:
    ensure_dpi_awareness()
    found: list[GameWindow] = []

    def _callback(hwnd: int, _lparam) -> bool:
        if not win32gui.IsWindowVisible(hwnd):
            return True
        if win32gui.GetClassName(hwnd) != WINDOW_CLASS:
            return True
        title = win32gui.GetWindowText(hwnd)
        if GAME_TITLE not in title:
            return True
        _, pid = win32process.GetWindowThreadProcessId(hwnd)
        process = _process_name(pid)
        if process.lower() != GAME_PROCESS.lower():
            return True
        window_rect = win32gui.GetWindowRect(hwnd)
        client_origin = win32gui.ClientToScreen(hwnd, (0, 0))
        left, top, right, bottom = win32gui.GetClientRect(hwnd)
        found.append(
            GameWindow(
                hwnd=hwnd,
                pid=pid,
                title=title,
                process=process,
                window_rect=tuple(window_rect),
                client_origin=tuple(client_origin),
                client_size=(right - left, bottom - top),
                minimized=bool(win32gui.IsIconic(hwnd)),
            )
        )
        return True

    win32gui.EnumWindows(_callback, None)
    return found


def is_window(hwnd: int) -> bool:
    try:
        return bool(win32gui.IsWindow(hwnd))
    except Exception:
        return False


def is_minimized(hwnd: int) -> bool:
    try:
        return bool(win32gui.IsIconic(hwnd))
    except Exception:
        return True


def is_foreground(hwnd: int) -> bool:
    try:
        return bool(hwnd) and win32gui.GetForegroundWindow() == hwnd
    except Exception:
        return False


def get_client_size(hwnd: int) -> tuple[int, int]:
    left, top, right, bottom = win32gui.GetClientRect(hwnd)
    return right - left, bottom - top


def get_client_offset(hwnd: int) -> tuple[int, int]:
    client_x, client_y = win32gui.ClientToScreen(hwnd, (0, 0))
    left, top, _, _ = win32gui.GetWindowRect(hwnd)
    return client_x - left, client_y - top


def titlebar_height(hwnd: int) -> int:
    ensure_dpi_awareness()
    try:
        dpi = int(ctypes.windll.user32.GetDpiForWindow(hwnd)) or _REF_DPI
    except Exception:
        dpi = _REF_DPI
    return max(1, round(_REF_TITLEBAR_HEIGHT * dpi / _REF_DPI))


def capture_window(hwnd: int) -> tuple[Image.Image, bool]:
    left, top, right, bottom = win32gui.GetWindowRect(hwnd)
    width, height = right - left, bottom - top
    if width <= 0 or height <= 0:
        raise RuntimeError("窗口尺寸无效")
    hwnd_dc = win32gui.GetWindowDC(hwnd)
    mfc_dc = win32ui.CreateDCFromHandle(hwnd_dc)
    save_dc = mfc_dc.CreateCompatibleDC()
    bitmap = win32ui.CreateBitmap()
    try:
        bitmap.CreateCompatibleBitmap(mfc_dc, width, height)
        save_dc.SelectObject(bitmap)
        ok = bool(ctypes.windll.user32.PrintWindow(hwnd, save_dc.GetSafeHdc(), PW_RENDERFULLCONTENT))
        bits = bitmap.GetBitmapBits(True)
        image = Image.frombuffer("RGB", (width, height), bits, "raw", "BGRX", 0, 1).copy()
        return image, ok
    finally:
        win32gui.DeleteObject(bitmap.GetHandle())
        save_dc.DeleteDC()
        mfc_dc.DeleteDC()
        win32gui.ReleaseDC(hwnd, hwnd_dc)


def capture_client(hwnd: int) -> tuple[Image.Image, bool]:
    image, ok = capture_window(hwnd)
    offset_x, offset_y = get_client_offset(hwnd)
    width, height = get_client_size(hwnd)
    return image.crop((offset_x, offset_y, offset_x + width, offset_y + height)), ok


def _make_lparam(x: int, y: int) -> int:
    return ((y & 0xFFFF) << 16) | (x & 0xFFFF)


def post_click(hwnd: int, client_x: int, client_y: int, hold: float = 0.05) -> None:
    lparam = _make_lparam(int(client_x), int(client_y))
    win32gui.PostMessage(hwnd, win32con.WM_MOUSEMOVE, 0, lparam)
    time.sleep(hold)
    win32gui.PostMessage(hwnd, win32con.WM_LBUTTONDOWN, win32con.MK_LBUTTON, lparam)
    time.sleep(hold)
    win32gui.PostMessage(hwnd, win32con.WM_LBUTTONUP, 0, lparam)


def temporary_foreground_click(hwnd: int, client_x: int, client_y: int) -> None:
    previous = win32gui.GetForegroundWindow()
    try:
        win32gui.SetForegroundWindow(hwnd)
        time.sleep(0.2)
        post_click(hwnd, client_x, client_y)
        time.sleep(0.15)
    finally:
        if previous and previous != hwnd and is_window(previous):
            try:
                win32gui.SetForegroundWindow(previous)
            except Exception:
                pass
