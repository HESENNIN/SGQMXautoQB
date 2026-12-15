from __future__ import annotations

import ctypes
import logging
import sys
from logging.handlers import RotatingFileHandler

from app.core import paths, winctl

winctl.ensure_dpi_awareness()

from PySide6.QtCore import QTimer
from PySide6.QtGui import QFont
from PySide6.QtWidgets import QApplication, QMessageBox

from app.ui.main_window import MainWindow


def _acquire_single_instance():
    kernel32 = ctypes.windll.kernel32
    kernel32.CreateMutexW.restype = ctypes.c_void_p
    handle = kernel32.CreateMutexW(None, False, "Local\\SanguoAssistantSingleton")
    if kernel32.GetLastError() == 183:
        return None
    return handle


def _setup_logging() -> None:
    log_path = paths.log_dir() / "app.log"
    handler = RotatingFileHandler(log_path, maxBytes=1_000_000, backupCount=2, encoding="utf-8")
    handler.setFormatter(logging.Formatter("%(asctime)s %(levelname)s %(name)s: %(message)s"))
    root = logging.getLogger()
    root.setLevel(logging.INFO)
    root.addHandler(handler)


def main() -> int:
    app = QApplication(sys.argv)
    app.setStyle("Fusion")
    app.setApplicationName("三国全明星开箱助手")
    app.setFont(QFont("Microsoft YaHei UI", 9))

    mutex = _acquire_single_instance()
    if mutex is None:
        QMessageBox.information(None, "三国全明星开箱助手", "程序已经在运行中，请在系统托盘中查看。")
        return 0

    _setup_logging()
    window = MainWindow()
    window.show()
    if "--autostart" in sys.argv:
        QTimer.singleShot(800, window.start_automation)
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
