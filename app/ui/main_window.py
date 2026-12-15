from __future__ import annotations

from datetime import datetime

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QColor, QIcon
from PySide6.QtWidgets import (
    QAbstractItemView,
    QApplication,
    QComboBox,
    QFrame,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QMainWindow,
    QMenu,
    QPlainTextEdit,
    QPushButton,
    QSystemTrayIcon,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

from app.core import paths, scanner, vision
from app.core.automation import AutomationWorker, RunState
from app.core.vision import Role

try:
    import winsound
except ImportError:
    winsound = None


_STATE_COLORS = {
    RunState.IDLE: "#555555",
    RunState.RUNNING: "#1565c0",
    RunState.PAUSED: "#b26a00",
    RunState.ATTENTION: "#c62828",
    RunState.DONE: "#2e7d32",
}

_QSS = """
QWidget { color: #222222; font-size: 13px; }
QMainWindow, QWidget#centralWidget { background: #f5f6f8; }
QFrame#statusCard {
    background: #ffffff;
    border: 1px solid #dfe3e8;
    border-radius: 8px;
}
QLabel#statusLabel { font-size: 16px; font-weight: 600; color: #333333; }
QLabel#hintLabel, QLabel#tableHint, QLabel#windowSummary { color: #666666; }
QGroupBox {
    background: #ffffff;
    color: #333333;
    border: 1px solid #dfe3e8;
    border-radius: 8px;
    margin-top: 10px;
    padding-top: 8px;
    font-weight: 600;
}
QGroupBox::title {
    subcontrol-origin: margin;
    left: 10px;
    padding: 0 4px;
    color: #333333;
    background: #ffffff;
}
QPushButton {
    background: #ffffff;
    color: #222222;
    border: 1px solid #c9ced6;
    border-radius: 6px;
    padding: 6px 18px;
    min-width: 72px;
}
QPushButton:hover { background: #eef3fb; border-color: #9db8dd; }
QPushButton:disabled { color: #aaaaaa; background: #f1f2f4; border-color: #dddddd; }
QPushButton#startButton:enabled { background: #1976d2; border-color: #1976d2; color: #ffffff; }
QPushButton#startButton:enabled:hover { background: #1565c0; }
QComboBox {
    color: #222222;
    background: #ffffff;
    border: 1px solid #c9ced6;
    border-radius: 4px;
    padding: 2px 6px;
}
QComboBox QAbstractItemView {
    color: #222222;
    background: #ffffff;
    selection-background-color: #e3edf9;
    selection-color: #222222;
}
QPlainTextEdit {
    color: #222222;
    background: #ffffff;
    border: 1px solid #dfe3e8;
    border-radius: 6px;
    font-family: Consolas, "Microsoft YaHei UI", monospace;
    font-size: 12px;
}
QTableWidget {
    color: #222222;
    background: #ffffff;
    border: 1px solid #dfe3e8;
    border-radius: 4px;
    gridline-color: #eef0f3;
}
QHeaderView::section {
    color: #444444;
    background: #f1f3f6;
    border: none;
    border-bottom: 1px solid #dfe3e8;
    padding: 4px 6px;
    font-weight: 600;
}
"""


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("三国全明星开箱助手")
        self.resize(720, 640)
        self._overrides: dict[int, Role] = {}
        self._role_cache: dict[int, Role] = {}
        self._worker: AutomationWorker | None = None
        self._state = RunState.IDLE
        self._state_message = "待机中"
        self._paused_manual = False
        self._row_hwnds: list[int] = []
        self._combos: dict[int, QComboBox] = {}
        self._row_signature: tuple[int, ...] = ()
        self._row_count = 0
        self._tray_hide_notified = False
        self._really_quit = False

        self.setStyleSheet(_QSS)
        self._build_ui()
        self._build_tray()
        self._refresh_timer = QTimer(self)
        self._refresh_timer.timeout.connect(self._refresh_windows)
        self._refresh_timer.start(1500)
        self._refresh_windows()
        self._update_controls(RunState.IDLE, "待机中")

    def _build_ui(self) -> None:
        central = QWidget(self)
        central.setObjectName("centralWidget")
        self.setCentralWidget(central)
        root = QVBoxLayout(central)
        root.setContentsMargins(14, 14, 14, 14)
        root.setSpacing(8)

        status_card = QFrame()
        status_card.setObjectName("statusCard")
        status_layout = QVBoxLayout(status_card)
        status_layout.setContentsMargins(14, 10, 14, 10)
        status_layout.setSpacing(4)
        self.status_label = QLabel("待机中")
        self.status_label.setObjectName("statusLabel")
        self.status_label.setWordWrap(True)
        status_layout.addWidget(self.status_label)
        hint = QLabel("后台运行：不移动鼠标、不抢占焦点；仅当小号窗口被切到前台或最小化时自动暂停。")
        hint.setObjectName("hintLabel")
        hint.setWordWrap(True)
        status_layout.addWidget(hint)
        root.addWidget(status_card)

        windows_group = QGroupBox("游戏窗口")
        windows_layout = QVBoxLayout(windows_group)
        windows_layout.setContentsMargins(10, 12, 10, 10)
        windows_layout.setSpacing(6)
        self.window_summary = QLabel("正在扫描窗口…")
        self.window_summary.setObjectName("windowSummary")
        windows_layout.addWidget(self.window_summary)

        self.table = QTableWidget(0, 4)
        self.table.setHorizontalHeaderLabels(["窗口", "位置与大小（客户区）", "判定", "手动纠正"])
        self.table.verticalHeader().setVisible(False)
        self.table.setSelectionMode(QAbstractItemView.NoSelection)
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.setFocusPolicy(Qt.NoFocus)
        header = self.table.horizontalHeader()
        header.setSectionResizeMode(0, QHeaderView.Stretch)
        header.setSectionResizeMode(1, QHeaderView.ResizeToContents)
        header.setSectionResizeMode(2, QHeaderView.Fixed)
        header.setSectionResizeMode(3, QHeaderView.Fixed)
        self.table.setColumnWidth(2, 130)
        self.table.setColumnWidth(3, 190)
        self.table.setMinimumHeight(76)
        self.table.setMaximumHeight(160)
        windows_layout.addWidget(self.table)
        table_hint = QLabel("只操作判定为“小号”的窗口；若自动判定有误，可在最后一列手动指定。")
        table_hint.setObjectName("tableHint")
        windows_layout.addWidget(table_hint)
        root.addWidget(windows_group)

        controls = QHBoxLayout()
        controls.setSpacing(8)
        self.start_button = QPushButton("开始")
        self.start_button.setObjectName("startButton")
        self.start_button.clicked.connect(self.start_automation)
        self.pause_button = QPushButton("暂停")
        self.pause_button.clicked.connect(self._on_pause_clicked)
        self.stop_button = QPushButton("停止")
        self.stop_button.clicked.connect(self._on_stop_clicked)
        controls.addWidget(self.start_button)
        controls.addWidget(self.pause_button)
        controls.addWidget(self.stop_button)
        controls.addStretch(1)
        root.addLayout(controls)

        log_group = QGroupBox("运行日志")
        log_layout = QVBoxLayout(log_group)
        log_layout.setContentsMargins(10, 12, 10, 10)
        self.log_view = QPlainTextEdit()
        self.log_view.setReadOnly(True)
        self.log_view.setMaximumBlockCount(1000)
        log_layout.addWidget(self.log_view)
        root.addWidget(log_group, 1)

    def _build_tray(self) -> None:
        icon = QIcon(str(paths.resource_path("assets", "icon.ico")))
        self.setWindowIcon(icon)
        self.tray = QSystemTrayIcon(icon, self)
        self.tray.setToolTip("三国全明星开箱助手")
        menu = QMenu()
        show_action = menu.addAction("显示主窗口")
        show_action.triggered.connect(self._show_window)
        start_action = menu.addAction("开始")
        start_action.triggered.connect(self.start_automation)
        pause_action = menu.addAction("暂停 / 继续")
        pause_action.triggered.connect(self._on_pause_clicked)
        menu.addSeparator()
        quit_action = menu.addAction("退出")
        quit_action.triggered.connect(self.quit_app)
        self.tray.setContextMenu(menu)
        self.tray.activated.connect(self._on_tray_activated)
        self.tray.show()

    def _on_tray_activated(self, reason) -> None:
        if reason in (QSystemTrayIcon.Trigger, QSystemTrayIcon.DoubleClick):
            self._show_window()

    def _show_window(self) -> None:
        self.showNormal()
        self.raise_()
        self.activateWindow()

    def closeEvent(self, event) -> None:
        if self._really_quit:
            event.accept()
            return
        event.ignore()
        self.hide()
        if not self._tray_hide_notified:
            self._tray_hide_notified = True
            self.tray.showMessage(
                "三国全明星开箱助手",
                "已最小化到系统托盘，程序继续在后台运行。",
                QSystemTrayIcon.Information,
                4000,
            )

    def quit_app(self) -> None:
        self._really_quit = True
        self._stop_worker()
        self.tray.hide()
        QApplication.quit()

    def _stop_worker(self) -> None:
        worker = self._worker
        if worker is not None and worker.isRunning():
            worker.request_stop()
            worker.wait(4000)
        self._worker = None

    def _current_overrides(self) -> dict[int, Role]:
        return dict(self._overrides)

    def start_automation(self) -> None:
        if self._worker is not None and self._worker.isRunning():
            return
        self._append_log("—— 开始运行 ——")
        worker = AutomationWorker(
            overrides_getter=self._current_overrides,
            parent=self,
        )
        worker.log.connect(self._append_log)
        worker.state_changed.connect(self._on_state_changed)
        worker.finished.connect(self._on_worker_finished)
        self._worker = worker
        self._on_state_changed(RunState.RUNNING.value, "正在启动…")
        worker.start()

    def _on_pause_clicked(self) -> None:
        worker = self._worker
        if worker is None or not worker.isRunning():
            return
        if self._state == RunState.RUNNING:
            worker.pause_work()
            self._append_log("已请求暂停")
        elif self._state == RunState.ATTENTION:
            worker.resume_work()
            self._append_log("继续运行")
        elif self._state == RunState.PAUSED and self._paused_manual:
            worker.resume_work()
            self._append_log("继续运行")

    def _on_stop_clicked(self) -> None:
        if self._worker is None:
            return
        self._stop_worker()
        self._append_log("已停止")
        self._on_state_changed(RunState.IDLE.value, "已停止")

    def _on_state_changed(self, state_value: str, message: str) -> None:
        state = RunState(state_value)
        self._state = state
        self._state_message = message
        if state == RunState.PAUSED:
            self._paused_manual = "手动" in message
        self.status_label.setText(message)
        color = _STATE_COLORS.get(state, "#333333")
        self.status_label.setStyleSheet(f"color: {color};")
        self._update_controls(state, message)
        if state == RunState.DONE:
            self._play_sound(alert=False)
        elif state == RunState.ATTENTION:
            self._notify(message)

    def _on_worker_finished(self) -> None:
        worker = self.sender()
        if worker is not self._worker:
            if isinstance(worker, AutomationWorker):
                worker.deleteLater()
            return
        self._worker = None
        if self._state == RunState.RUNNING:
            self._on_state_changed(RunState.IDLE.value, "已停止")
        if isinstance(worker, AutomationWorker):
            worker.deleteLater()

    def _update_controls(self, state: RunState, message: str) -> None:
        if state in (RunState.IDLE, RunState.DONE):
            self.start_button.setEnabled(True)
            self.start_button.setText("开始")
        else:
            self.start_button.setEnabled(False)
        if state == RunState.RUNNING:
            self.pause_button.setEnabled(True)
            self.pause_button.setText("暂停")
        elif state == RunState.PAUSED:
            if self._paused_manual:
                self.pause_button.setEnabled(True)
                self.pause_button.setText("继续")
            else:
                self.pause_button.setEnabled(False)
                self.pause_button.setText("自动暂停")
        elif state == RunState.ATTENTION:
            self.pause_button.setEnabled(True)
            self.pause_button.setText("继续")
        else:
            self.pause_button.setEnabled(False)
            self.pause_button.setText("暂停")
        self.stop_button.setEnabled(state in (RunState.RUNNING, RunState.PAUSED, RunState.ATTENTION))

    def _play_sound(self, alert: bool) -> None:
        if winsound is None:
            return
        try:
            winsound.MessageBeep(winsound.MB_ICONEXCLAMATION if alert else winsound.MB_ICONASTERISK)
        except Exception:
            pass

    def _notify(self, message: str) -> None:
        self.tray.showMessage("三国全明星开箱助手", message, QSystemTrayIcon.Warning, 8000)
        self._play_sound(alert=True)

    def _append_log(self, message: str) -> None:
        timestamp = datetime.now().strftime("%H:%M:%S")
        self.log_view.appendPlainText(f"[{timestamp}] {message}")
        scrollbar = self.log_view.verticalScrollBar()
        scrollbar.setValue(scrollbar.maximum())

    def _refresh_windows(self) -> None:
        try:
            statuses = scanner.scan_windows(self._overrides, role_cache=self._role_cache)
        except Exception as exc:
            self.window_summary.setText(f"扫描窗口失败：{exc}")
            return
        small_count = sum(1 for item in statuses if item.effective_role == Role.SMALL)
        big_count = sum(1 for item in statuses if item.effective_role == Role.BIG)
        if not statuses:
            self.window_summary.setText("未检测到《三国全明星》窗口（请先打开游戏）")
        else:
            self.window_summary.setText(
                f"检测到 {len(statuses)} 个游戏窗口：小号 {small_count} 个，大号 {big_count} 个"
            )
        signature = tuple(item.window.hwnd for item in statuses)
        if signature != self._row_signature:
            self._rebuild_table(statuses)
            self._row_signature = signature
        else:
            self._update_table(statuses)

    def _rebuild_table(self, statuses) -> None:
        self.table.setRowCount(0)
        self._combos.clear()
        self._row_hwnds = []
        for row, status in enumerate(statuses):
            hwnd = status.window.hwnd
            self._row_hwnds.append(hwnd)
            self.table.insertRow(row)
            self.table.setRowHeight(row, 34)
            for column in range(3):
                item = QTableWidgetItem()
                item.setTextAlignment(Qt.AlignVCenter | Qt.AlignLeft)
                self.table.setItem(row, column, item)
            combo = QComboBox()
            combo.addItems(["自动", "强制大号", "强制小号"])
            combo.currentIndexChanged.connect(lambda index, h=hwnd: self._on_override_changed(h, index))
            self._combos[hwnd] = combo
            self.table.setCellWidget(row, 3, combo)
        self._row_count = len(statuses)
        self._resize_table()
        self._update_table(statuses)

    def _resize_table(self) -> None:
        height = 34 + 34 * self._row_count + 4
        self.table.setFixedHeight(max(72, min(200, height)))

    def _update_table(self, statuses) -> None:
        for row, status in enumerate(statuses):
            hwnd = status.window.hwnd
            window = status.window
            name_item = self.table.item(row, 0)
            position_item = self.table.item(row, 1)
            role_item = self.table.item(row, 2)
            if name_item is None:
                continue
            name_item.setText(f"三国全明星 · PID {window.pid}")
            client_w, client_h = window.client_size
            rect = window.window_rect
            position_text = f"({rect[0]}, {rect[1]}) · {client_w}×{client_h}"
            if window.minimized:
                position_text += "（已最小化）"
            position_item.setText(position_text)

            override = self._overrides.get(hwnd)
            if window.minimized and override is None:
                role_text = "最小化中"
                role_color = "#777777"
            elif override is not None:
                role_text = f"{override.value}（手动）"
                role_color = "#2e7d32" if override == Role.SMALL else "#555555"
            elif status.auto_role == Role.UNKNOWN:
                role_text = "待确认（非主界面）"
                role_color = "#b26a00"
            else:
                role_text = f"{status.auto_role.value}（自动）"
                role_color = "#2e7d32" if status.auto_role == Role.SMALL else "#1f4e79"
            role_item.setText(role_text)
            role_item.setForeground(QColor(role_color))

            combo = self._combos.get(hwnd)
            if combo is not None:
                combo.blockSignals(True)
                if override is None:
                    auto_text = status.auto_role.value if status.auto_role != Role.UNKNOWN else "待确认"
                    combo.setItemText(0, f"自动（{auto_text}）")
                    combo.setCurrentIndex(0)
                elif override == Role.BIG:
                    combo.setItemText(0, "自动")
                    combo.setCurrentIndex(1)
                else:
                    combo.setItemText(0, "自动")
                    combo.setCurrentIndex(2)
                combo.blockSignals(False)

    def _on_override_changed(self, hwnd: int, index: int) -> None:
        if index == 0:
            self._overrides.pop(hwnd, None)
        elif index == 1:
            self._overrides[hwnd] = Role.BIG
        elif index == 2:
            self._overrides[hwnd] = Role.SMALL
        self._refresh_windows()


def run_gui() -> int:
    import sys

    app = QApplication(sys.argv)
    window = MainWindow()
    window.show()
    return app.exec()
