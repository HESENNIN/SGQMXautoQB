from __future__ import annotations

from dataclasses import dataclass

from . import vision, winctl
from .vision import Role


@dataclass(frozen=True)
class WindowStatus:
    window: winctl.GameWindow
    auto_role: Role
    effective_role: Role
    role_source: str
    on_main_screen: bool
    error: str


def scan_windows(
    overrides: dict[int, Role] | None = None,
    role_cache: dict[int, Role] | None = None,
) -> list[WindowStatus]:
    overrides = overrides or {}
    results: list[WindowStatus] = []
    for window in winctl.find_game_windows():
        auto_role = Role.UNKNOWN
        on_main = False
        error = ""
        if not window.minimized:
            try:
                image = vision.capture_canonical(window.hwnd)
                on_main = vision.is_main_screen(image)
                if on_main:
                    auto_role = vision.classify_role(image)
                    if role_cache is not None:
                        role_cache[window.hwnd] = auto_role
            except Exception as exc:
                error = str(exc)
        if auto_role == Role.UNKNOWN and role_cache is not None:
            auto_role = role_cache.get(window.hwnd, Role.UNKNOWN)
        override = overrides.get(window.hwnd)
        if override in (Role.BIG, Role.SMALL):
            effective = override
            source = "手动"
        else:
            effective = auto_role
            source = "自动"
        results.append(
            WindowStatus(
                window=window,
                auto_role=auto_role,
                effective_role=effective,
                role_source=source,
                on_main_screen=on_main,
                error=error,
            )
        )
    return results
