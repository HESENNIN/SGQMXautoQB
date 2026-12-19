from __future__ import annotations

import logging
import threading
import time
from enum import Enum
from typing import Callable

from PySide6.QtCore import QThread, Signal

from . import scanner, vision, winctl
from .vision import Role

logger = logging.getLogger("sanguo.auto")


class RunState(str, Enum):
    IDLE = "idle"
    RUNNING = "running"
    PAUSED = "paused"
    ATTENTION = "attention"
    DONE = "done"


class _Stopped(Exception):
    pass


class _Attention(Exception):
    def __init__(self, message: str):
        super().__init__(message)
        self.message = message


class AutomationWorker(QThread):
    log = Signal(str)
    state_changed = Signal(str, str)

    def __init__(
        self,
        overrides_getter: Callable[[], dict[int, Role]],
        parent=None,
    ):
        super().__init__(parent)
        self._overrides_getter = overrides_getter
        self._stop_event = threading.Event()
        self._continue_event = threading.Event()
        self._continue_event.set()
        self._overrides: dict[int, Role] = {}
        self._last_running_message = "运行中"
        self._state = RunState.IDLE

    def pause_work(self) -> None:
        self._continue_event.clear()

    def resume_work(self) -> None:
        self._continue_event.set()

    def request_stop(self) -> None:
        self._stop_event.set()
        self._continue_event.set()

    def _log(self, message: str) -> None:
        logger.info(message)
        self.log.emit(message)

    def _emit_state(self, state: RunState, message: str) -> None:
        if state == RunState.RUNNING:
            self._last_running_message = message
        self._state = state
        self.state_changed.emit(state.value, message)

    def _wait_ready(self, win: winctl.GameWindow) -> float:
        started = time.monotonic()
        announced = None
        while not self._stop_event.is_set():
            if not self._continue_event.is_set():
                if announced != "manual":
                    self._emit_state(RunState.PAUSED, "已暂停（手动）")
                    announced = "manual"
                time.sleep(0.12)
                continue
            if not winctl.is_window(win.hwnd):
                raise _Attention("游戏窗口已关闭，请重新打开游戏后点击继续")
            if winctl.is_minimized(win.hwnd):
                if announced != "minimized":
                    self._emit_state(RunState.PAUSED, "游戏窗口已最小化，还原后自动继续")
                    announced = "minimized"
                time.sleep(0.12)
                continue
            if winctl.is_foreground(win.hwnd):
                if announced != "foreground":
                    self._emit_state(RunState.PAUSED, "正在操作小号窗口，已自动暂停；切到其他窗口后自动继续")
                    announced = "foreground"
                time.sleep(0.12)
                continue
            if announced is not None:
                self._emit_state(RunState.RUNNING, self._last_running_message)
            return time.monotonic() - started
        raise _Stopped()

    def _capture(self, win: winctl.GameWindow):
        try:
            return vision.capture_canonical(win.hwnd)
        except Exception as exc:
            raise _Attention(f"截图失败：{exc}") from exc

    def _click(self, win: winctl.GameWindow, point: tuple[float, float]) -> None:
        self._wait_ready(win)
        x, y = vision.canonical_to_client(win.hwnd, point)
        winctl.post_click(win.hwnd, x, y)

    def _wait_until(self, win: winctl.GameWindow, condition, timeout: float, interval: float = 0.25):
        started = time.monotonic()
        blocked_total = 0.0
        while True:
            blocked_total += self._wait_ready(win)
            if time.monotonic() - started - blocked_total >= timeout:
                return None
            image = self._capture(win)
            if condition(image):
                return image
            time.sleep(interval)

    def _wait_until_stable(
        self,
        win: winctl.GameWindow,
        condition,
        timeout: float,
        interval: float = 0.25,
        needed: int = 2,
    ):
        started = time.monotonic()
        blocked_total = 0.0
        streak = 0
        last_image = None
        while True:
            blocked_total += self._wait_ready(win)
            if time.monotonic() - started - blocked_total >= timeout:
                return None
            image = self._capture(win)
            if condition(image):
                streak += 1
                last_image = image
                if streak >= needed:
                    return last_image
            else:
                streak = 0
            time.sleep(interval)

    def _enter_attention(self, message: str) -> None:
        self._log(f"需要处理：{message}")
        self._continue_event.clear()
        self._emit_state(RunState.ATTENTION, message)
        while not self._stop_event.is_set():
            if self._continue_event.wait(0.15):
                if self._stop_event.is_set():
                    raise _Stopped()
                self._emit_state(RunState.RUNNING, "继续运行…")
                return
        raise _Stopped()

    def run(self) -> None:
        while not self._stop_event.is_set():
            try:
                self._run_session()
                return
            except _Stopped:
                return
            except _Attention as exc:
                try:
                    self._enter_attention(exc.message)
                except _Stopped:
                    return
            except Exception as exc:
                logger.exception("未处理异常")
                try:
                    self._enter_attention(f"程序异常：{exc}")
                except _Stopped:
                    return

    def _run_session(self) -> None:
        self._overrides = {
            hwnd: role
            for hwnd, role in self._overrides_getter().items()
            if role in (Role.BIG, Role.SMALL)
        }
        self._emit_state(RunState.RUNNING, "正在扫描游戏窗口…")
        statuses = scanner.scan_windows(self._overrides)
        targets = [item.window for item in statuses if item.effective_role == Role.SMALL]
        if not targets:
            raise _Attention("未检测到可操作的小号窗口：请确认游戏窗口已打开并处于主界面，或手动纠正窗口身份")
        for win in targets:
            if self._stop_event.is_set():
                raise _Stopped()
            self._emit_state(RunState.RUNNING, f"处理小号窗口（PID {win.pid}）")
            result = self._run_target(win)
            if result == "intel":
                self._emit_state(RunState.DONE, "已获得情报，任务暂停")
                logger.info("已获得情报，任务暂停")
                return
        raise _Attention("所有小号均无可用宝箱，已停止")

    def _detect_state(self, image) -> str:
        if vision.is_ad_done(image):
            return "ad_done"
        if vision.has_3x_button(image):
            return "chest"
        if vision.has_intel_badge(image):
            return "intel"
        if vision.is_intel_reward_popup(image):
            return "intel_popup"
        if vision.is_main_screen(image):
            return "main"
        return "unknown"

    def _settle_state(self, win: winctl.GameWindow, timeout: float = 6.0, interval: float = 0.25):
        started = time.monotonic()
        blocked_total = 0.0
        last_state = None
        streak = 0
        image = self._capture(win)
        while True:
            state = self._detect_state(image)
            if state == "unknown":
                last_state = None
                streak = 0
            elif state == last_state:
                streak += 1
                if streak >= 2:
                    return state, image
            else:
                last_state = state
                streak = 1
            blocked_total += self._wait_ready(win)
            if time.monotonic() - started - blocked_total >= timeout:
                if last_state is None:
                    raise _Attention("检测到未识别的画面，请人工处理到游戏主界面后点击继续")
                return last_state, image
            time.sleep(interval)
            image = self._capture(win)

    def _run_target(self, win: winctl.GameWindow) -> str:
        self._log(f"开始处理小号窗口 PID {win.pid}（窗口句柄 {win.hwnd}）")
        cycles = 0
        while not self._stop_event.is_set():
            self._wait_ready(win)
            state, image = self._settle_state(win)
            if state == "ad_done":
                self._log("检测到广告已完成，点击关闭")
                self._close_ad_and_return_main(win)
                continue
            if state == "chest":
                variant = vision.button_3x_variant(image)
                if variant == "share":
                    raise _Attention(
                        "当前三倍领取为分享方式，非视频广告：请退出并重新进入小游戏刷新出视频次数，回到主界面后点击继续"
                    )
                if variant is None:
                    raise _Attention("无法识别三倍领取按钮类型，请人工查看")
                cycles += 1
                self._claim_threefold(win, cycles)
                continue
            if state == "intel":
                self._log("检测到情报页签红点：已获得情报")
                return "intel"
            if state == "intel_popup":
                self._log("出现特殊奖励：南蛮情报，点击领取")
                claimed = self._claim_intel_popup(win)
                if claimed is not None and vision.has_intel_badge(claimed):
                    self._log("南蛮情报已领取，情报页签出现红点：已获得情报")
                    return "intel"
                continue
            if state == "main":
                role = self._overrides.get(win.hwnd) or vision.classify_role(image)
                if role == Role.BIG:
                    raise _Attention("目标窗口判定为大号，已暂停")
                if not vision.has_chest(image):
                    self._log("宝箱数量为 0")
                    return "no_chest"
                self._log(f"第 {cycles + 1} 轮：点击宝箱")
                self._open_chest(win)
                continue
            raise _Attention("检测到未识别的画面，请人工处理到游戏主界面后点击继续")
        raise _Stopped()

    def _open_chest(self, win: winctl.GameWindow) -> None:
        for attempt in (1, 2):
            self._emit_state(RunState.RUNNING, "点击宝箱，等待开箱页…")
            self._click(win, vision.CHEST_POINT)
            image = self._wait_until_stable(win, vision.has_3x_button, 10.0)
            if image is not None:
                return
            current = self._capture(win)
            if vision.is_main_screen(current) and attempt == 1:
                self._log("开箱页未出现，重试点击宝箱")
                continue
            raise _Attention("点击宝箱后未进入开箱页，请人工查看")
        raise _Attention("点击宝箱后未进入开箱页（已重试 1 次）")

    def _claim_threefold(self, win: winctl.GameWindow, cycle: int) -> None:
        for attempt in (1, 2):
            self._emit_state(RunState.RUNNING, f"第 {cycle} 轮：点击三倍领取")
            self._click(win, vision.CLAIM_3X_POINT)
            self._log("已点击三倍领取，等待广告开始…")
            image = self._wait_until_stable(
                win,
                lambda img: (
                    vision.is_ad_done(img)
                    or vision.is_ad_playing(img)
                    or vision.is_main_screen(img)
                ),
                8.0,
            )
            if image is not None:
                if vision.is_ad_done(image):
                    self._log("广告显示已获得奖励")
                    self._close_ad_and_return_main(win)
                    return
                if vision.is_main_screen(image):
                    self._log("点击三倍领取后直接返回主界面，继续下一轮")
                    return
                self._log("广告播放中，等待出现“已获得奖励”…")
                break
            current = self._capture(win)
            if vision.has_3x_button(current):
                if attempt == 1:
                    self._log("广告未开始，重试点击三倍领取")
                    continue
                raise _Attention("广告未能开始（已重试 1 次），请人工查看")
            raise _Attention("点击三倍领取后未识别到广告画面，请人工查看")

        while True:
            image = self._wait_until_stable(
                win,
                lambda img: (
                    vision.is_ad_done(img)
                    or vision.is_main_screen(img)
                    or vision.has_3x_button(img)
                    or vision.is_ad_abort_dialog(img)
                ),
                90.0,
            )
            if image is None:
                current = self._capture(win)
                if vision.is_ad_done(current):
                    self._close_ad_and_return_main(win)
                    return
                if vision.is_main_screen(current):
                    return
                raise _Attention("广告在 90 秒内未完成，请人工查看")
            if vision.is_ad_done(image):
                self._log("广告显示已获得奖励")
                self._close_ad_and_return_main(win)
                return
            if vision.is_main_screen(image):
                self._log("广告已自动关闭")
                return
            if vision.is_ad_abort_dialog(image):
                if not self._auto_continue_ad(win):
                    raise _Attention("自动点击广告确认弹窗的「继续」失败，请人工处理")
                self._log("已点击「继续」，继续等待广告完成…")
                continue
            raise _Attention("广告未完成即结束并返回开箱页，请人工查看")

    def _claim_intel_popup(self, win: winctl.GameWindow):
        self._emit_state(RunState.RUNNING, "领取南蛮情报")
        self._click(win, vision.INTEL_CLAIM_POINT)
        image = self._wait_until_stable(
            win,
            lambda img: vision.is_main_screen(img) or vision.has_intel_badge(img),
            10.0,
        )
        if image is None:
            current = self._capture(win)
            raise _Attention("点击领取南蛮情报后未返回主界面，请人工查看")
        return image

    def _auto_continue_ad(self, win: winctl.GameWindow) -> bool:
        self._log("检测到广告未看完确认弹窗，自动点击「继续」")
        self._emit_state(RunState.RUNNING, "点击「继续」恢复观看广告")
        for _ in range(2):
            self._click(win, vision.AD_ABORT_CONTINUE_POINT)
            if self._dialog_gone(win):
                return True
        x, y = vision.canonical_to_client(win.hwnd, vision.AD_ABORT_CONTINUE_POINT)
        winctl.temporary_foreground_click(win.hwnd, x, y)
        return self._dialog_gone(win)

    def _dialog_gone(self, win: winctl.GameWindow, timeout: float = 1.5) -> bool:
        started = time.monotonic()
        while time.monotonic() - started < timeout:
            if self._stop_event.is_set():
                raise _Stopped()
            image = self._capture(win)
            if not vision.is_ad_abort_dialog(image):
                return True
            time.sleep(0.15)
        return False

    def _close_ad_and_return_main(self, win: winctl.GameWindow) -> None:
        self._emit_state(RunState.RUNNING, "点击关闭广告，返回主界面")
        for attempt in range(1, 5):
            current_image = self._capture(win)
            close_point = vision.find_close_button(current_image) or vision.AD_CLOSE_POINT
            self._click(win, close_point)
            image = self._wait_until_stable(
                win,
                lambda img: (
                    vision.is_main_screen(img)
                    or vision.has_intel_badge(img)
                    or vision.is_intel_reward_popup(img)
                    or vision.is_ad_abort_dialog(img)
                ),
                10.0,
            )
            if image is None:
                current = self._capture(win)
                if vision.is_ad_done(current) and attempt == 1:
                    self._log("关闭按钮未生效，重试点击关闭")
                    continue
                raise _Attention("关闭广告后未回到主界面，请人工查看")
            if vision.is_ad_abort_dialog(image):
                self._log("点击关闭时广告尚未结束，自动点击「继续」")
                if not self._auto_continue_ad(win):
                    raise _Attention("自动点击「继续」失败，请手动处理广告确认弹窗并回到游戏主界面后点击继续")
                self._log("已点击「继续」，等待广告完成…")
                done_image = self._wait_until_stable(
                    win,
                    lambda img: (
                        vision.is_ad_done(img)
                        or vision.is_main_screen(img)
                        or vision.is_ad_abort_dialog(img)
                    ),
                    90.0,
                )
                if done_image is None:
                    raise _Attention("恢复广告后在 90 秒内未完成，请人工查看")
                if vision.is_ad_done(done_image):
                    self._log("广告显示已获得奖励")
                    continue
                if vision.is_ad_abort_dialog(done_image):
                    if not self._auto_continue_ad(win):
                        raise _Attention("自动点击「继续」失败，请人工处理广告确认弹窗后点击继续")
                    continue
                return
            return
        raise _Attention("多次尝试关闭广告仍未回到主界面，请人工查看")
