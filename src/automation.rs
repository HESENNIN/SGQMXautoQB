use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::image::Rgb;
use crate::logging;
use crate::scanner;
use crate::vision::{self, Role};
use crate::win::{self, GameWindow};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RunState {
    Idle,
    Running,
    Paused,
    Attention,
    Done,
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            RunState::Idle => "idle",
            RunState::Running => "running",
            RunState::Paused => "paused",
            RunState::Attention => "attention",
            RunState::Done => "done",
        }
    }
}

#[derive(Debug)]
pub enum WorkerEvent {
    Log(String),
    State(RunState, String),
    Finished,
}

enum FlowError {
    Stopped,
    Attention(String),
}

type FlowResult<T> = Result<T, FlowError>;

enum TargetResult {
    Intel,
    NoChest,
}

pub struct WorkerHandle {
    stop: Arc<AtomicBool>,
    cont: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn start(overrides: HashMap<isize, Role>, tx: Sender<WorkerEvent>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let cont = Arc::new(AtomicBool::new(true));
        let stop2 = stop.clone();
        let cont2 = cont.clone();
        let join = thread::spawn(move || {
            let tx_panic = tx.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_worker(overrides, stop2, cont2, tx);
            }));
            if result.is_err() {
                let _ = tx_panic.send(WorkerEvent::Log("程序发生异常，已暂停".into()));
                let _ = tx_panic.send(WorkerEvent::State(
                    RunState::Attention,
                    "程序异常，请停止后重试".into(),
                ));
                let _ = tx_panic.send(WorkerEvent::Finished);
            }
        });
        Self {
            stop,
            cont,
            join: Some(join),
        }
    }

    pub fn pause(&self) {
        self.cont.store(false, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.cont.store(true, Ordering::SeqCst);
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.cont.store(true, Ordering::SeqCst);
    }

    pub fn join(&mut self) {
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.request_stop();
    }
}

struct Worker {
    stop: Arc<AtomicBool>,
    cont: Arc<AtomicBool>,
    tx: Sender<WorkerEvent>,
    overrides: HashMap<isize, Role>,
    last_running_message: String,
}

impl Worker {
    fn log(&self, message: &str) {
        logging::log_line(message);
        let _ = self.tx.send(WorkerEvent::Log(message.to_string()));
    }

    fn emit_state(&mut self, state: RunState, message: impl Into<String>) {
        let message = message.into();
        if state == RunState::Running {
            self.last_running_message = message.clone();
        }
        let _ = self.tx.send(WorkerEvent::State(state, message));
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn sleeping(&self, ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }

    fn wait_ready(&mut self, win: &GameWindow) -> FlowResult<f64> {
        let started = Instant::now();
        let mut announced: Option<&'static str> = None;
        loop {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            if !self.cont.load(Ordering::SeqCst) {
                if announced != Some("manual") {
                    self.emit_state(RunState::Paused, "已暂停（手动）");
                    announced = Some("manual");
                }
                self.sleeping(120);
                continue;
            }
            if !win::is_window(win.hwnd) {
                return Err(FlowError::Attention(
                    "游戏窗口已关闭，请重新打开游戏后点击继续".into(),
                ));
            }
            if win::is_minimized(win.hwnd) {
                if announced != Some("minimized") {
                    self.emit_state(RunState::Paused, "游戏窗口已最小化，还原后自动继续");
                    announced = Some("minimized");
                }
                self.sleeping(120);
                continue;
            }
            if win::is_foreground(win.hwnd) {
                if announced != Some("foreground") {
                    self.emit_state(
                        RunState::Paused,
                        "正在操作小号窗口，已自动暂停；切到其他窗口后自动继续",
                    );
                    announced = Some("foreground");
                }
                self.sleeping(120);
                continue;
            }
            if announced.is_some() {
                let msg = self.last_running_message.clone();
                self.emit_state(RunState::Running, msg);
            }
            return Ok(started.elapsed().as_secs_f64());
        }
    }

    fn capture(&mut self, win: &GameWindow) -> FlowResult<Rgb> {
        vision::capture_canonical(win.hwnd).map_err(|e| FlowError::Attention(format!("截图失败：{e}")))
    }

    fn click(&mut self, win: &GameWindow, point: (f64, f64)) -> FlowResult<()> {
        self.wait_ready(win)?;
        let (x, y) = vision::canonical_to_client(win.hwnd, point);
        win::post_click(win.hwnd, x, y, Duration::from_millis(50));
        Ok(())
    }

    fn wait_until_stable<F: Fn(&Rgb) -> bool>(
        &mut self,
        win: &GameWindow,
        condition: F,
        timeout: f64,
        interval: f64,
        needed: usize,
    ) -> FlowResult<Option<Rgb>> {
        let started = Instant::now();
        let mut blocked_total = 0.0f64;
        let mut streak = 0usize;
        loop {
            blocked_total += self.wait_ready(win)?;
            if started.elapsed().as_secs_f64() - blocked_total >= timeout {
                return Ok(None);
            }
            let image = self.capture(win)?;
            if condition(&image) {
                streak += 1;
                if streak >= needed {
                    return Ok(Some(image));
                }
            } else {
                streak = 0;
            }
            thread::sleep(Duration::from_secs_f64(interval));
        }
    }

    fn enter_attention(&mut self, message: &str) -> FlowResult<()> {
        self.log(&format!("需要处理：{message}"));
        self.cont.store(false, Ordering::SeqCst);
        self.emit_state(RunState::Attention, message.to_string());
        while !self.stopped() {
            let mut resumed = false;
            for _ in 0..15 {
                if self.stopped() {
                    return Err(FlowError::Stopped);
                }
                if self.cont.load(Ordering::SeqCst) {
                    resumed = true;
                    break;
                }
                self.sleeping(10);
            }
            if resumed {
                if self.stopped() {
                    return Err(FlowError::Stopped);
                }
                self.emit_state(RunState::Running, "继续运行…");
                return Ok(());
            }
        }
        Err(FlowError::Stopped)
    }

    fn run_session(&mut self) -> FlowResult<()> {
        self.overrides = self
            .overrides
            .iter()
            .filter(|(_, role)| matches!(role, Role::Big | Role::Small))
            .map(|(k, v)| (*k, *v))
            .collect();
        self.emit_state(RunState::Running, "正在扫描游戏窗口…");
        let mut role_cache = HashMap::new();
        let statuses = scanner::scan_windows(&self.overrides, &mut role_cache);
        let targets: Vec<GameWindow> = statuses
            .into_iter()
            .filter(|item| item.effective_role == Role::Small)
            .map(|item| item.window)
            .collect();
        if targets.is_empty() {
            return Err(FlowError::Attention(
                "未检测到可操作的小号窗口：请确认游戏窗口已打开并处于主界面，或手动纠正窗口身份"
                    .into(),
            ));
        }
        for win in targets {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            self.emit_state(RunState::Running, format!("处理小号窗口（PID {}）", win.pid));
            match self.run_target(&win)? {
                TargetResult::Intel => {
                    self.emit_state(RunState::Done, "已获得情报，任务暂停");
                    logging::log_line("已获得情报，任务暂停");
                    return Ok(());
                }
                TargetResult::NoChest => {}
            }
        }
        Err(FlowError::Attention("所有小号均无可用宝箱，已停止".into()))
    }

    fn detect_state(&self, image: &Rgb) -> &'static str {
        if vision::has_3x_button(image) {
            return "chest";
        }
        if vision::has_intel_badge(image) {
            return "intel";
        }
        if vision::is_intel_reward_popup(image) {
            return "intel_popup";
        }
        if vision::is_main_screen(image) {
            return "main";
        }
        if vision::is_ad_done(image) {
            return "ad_done";
        }
        "unknown"
    }

    fn settle_state(
        &mut self,
        win: &GameWindow,
        timeout: f64,
        interval: f64,
    ) -> FlowResult<(&'static str, Rgb)> {
        let started = Instant::now();
        let mut blocked_total = 0.0f64;
        let mut last_state: Option<&'static str> = None;
        let mut streak = 0usize;
        let mut image = self.capture(win)?;
        loop {
            let state = self.detect_state(&image);
            if state == "unknown" {
                last_state = None;
                streak = 0;
            } else if Some(state) == last_state {
                streak += 1;
                if streak >= 2 {
                    return Ok((state, image));
                }
            } else {
                last_state = Some(state);
                streak = 1;
            }
            blocked_total += self.wait_ready(win)?;
            if started.elapsed().as_secs_f64() - blocked_total >= timeout {
                return match last_state {
                    None => Err(FlowError::Attention(
                        "检测到未识别的画面，请人工处理到游戏主界面后点击继续".into(),
                    )),
                    Some(state) => Ok((state, image)),
                };
            }
            thread::sleep(Duration::from_secs_f64(interval));
            image = self.capture(win)?;
        }
    }

    fn run_target(&mut self, win: &GameWindow) -> FlowResult<TargetResult> {
        self.log(&format!(
            "开始处理小号窗口 PID {}（窗口句柄 {}）",
            win.pid, win.hwnd
        ));
        let mut cycles = 0usize;
        while !self.stopped() {
            self.wait_ready(win)?;
            let (state, image) = self.settle_state(win, 6.0, 0.25)?;
            match state {
                "ad_done" => {
                    self.log("检测到广告已完成，点击关闭");
                    self.close_ad_and_return_main(win)?;
                }
                "chest" => {
                    let variant = vision::button_3x_variant(&image);
                    match variant {
                        Some("share") => {
                            return Err(FlowError::Attention(
                                "当前三倍领取为分享方式，非视频广告：请退出并重新进入小游戏刷新出视频次数，回到主界面后点击继续"
                                    .into(),
                            ));
                        }
                        None => {
                            return Err(FlowError::Attention(
                                "无法识别三倍领取按钮类型，请人工查看".into(),
                            ));
                        }
                        Some(_) => {
                            cycles += 1;
                            self.claim_threefold(win, cycles)?;
                        }
                    }
                }
                "intel" => {
                    self.log("检测到情报页签红点：已获得情报");
                    return Ok(TargetResult::Intel);
                }
                "intel_popup" => {
                    self.log("出现特殊奖励：南蛮情报，点击领取");
                    let claimed = self.claim_intel_popup(win)?;
                    if vision::has_intel_badge(&claimed) {
                        self.log("南蛮情报已领取，情报页签出现红点：已获得情报");
                        return Ok(TargetResult::Intel);
                    }
                }
                "main" => {
                    let role = self
                        .overrides
                        .get(&win.hwnd)
                        .copied()
                        .unwrap_or_else(|| vision::classify_role(&image));
                    if role == Role::Big {
                        return Err(FlowError::Attention("目标窗口判定为大号，已暂停".into()));
                    }
                    if !vision::has_chest(&image) {
                        self.log("宝箱数量为 0");
                        return Ok(TargetResult::NoChest);
                    }
                    self.log(&format!("第 {} 轮：点击宝箱", cycles + 1));
                    self.open_chest(win)?;
                }
                _ => {
                    return Err(FlowError::Attention(
                        "检测到未识别的画面，请人工处理到游戏主界面后点击继续".into(),
                    ));
                }
            }
        }
        Err(FlowError::Stopped)
    }

    fn open_chest(&mut self, win: &GameWindow) -> FlowResult<()> {
        for attempt in 1..=2 {
            self.emit_state(RunState::Running, "点击宝箱，等待开箱页…");
            self.click(win, vision::CHEST_POINT)?;
            let image = self.wait_until_stable(win, vision::has_3x_button, 10.0, 0.25, 2)?;
            if image.is_some() {
                return Ok(());
            }
            let current = self.capture(win)?;
            if vision::is_main_screen(&current) && attempt == 1 {
                self.log("开箱页未出现，重试点击宝箱");
                continue;
            }
            return Err(FlowError::Attention(
                "点击宝箱后未进入开箱页，请人工查看".into(),
            ));
        }
        Err(FlowError::Attention(
            "点击宝箱后未进入开箱页（已重试 1 次）".into(),
        ))
    }

    fn claim_threefold(&mut self, win: &GameWindow, cycle: usize) -> FlowResult<()> {
        for attempt in 1..=2 {
            self.emit_state(RunState::Running, format!("第 {cycle} 轮：点击三倍领取"));
            self.click(win, vision::CLAIM_3X_POINT)?;
            self.log("已点击三倍领取，等待广告开始…");
            let image = self.wait_until_stable(
                win,
                |img| {
                    vision::is_ad_done(img)
                        || vision::is_ad_playing(img)
                        || vision::is_main_screen(img)
                },
                8.0,
                0.25,
                2,
            )?;
            if let Some(image) = image {
                if vision::is_ad_done(&image) {
                    self.log("广告显示已获得奖励");
                    self.close_ad_and_return_main(win)?;
                    return Ok(());
                }
                if vision::is_main_screen(&image) {
                    self.log("点击三倍领取后直接返回主界面，继续下一轮");
                    return Ok(());
                }
                self.log("广告播放中，等待出现“已获得奖励”…");
                break;
            }
            let current = self.capture(win)?;
            if vision::has_3x_button(&current) {
                if attempt == 1 {
                    self.log("广告未开始，重试点击三倍领取");
                    continue;
                }
                return Err(FlowError::Attention(
                    "广告未能开始（已重试 1 次），请人工查看".into(),
                ));
            }
            return Err(FlowError::Attention(
                "点击三倍领取后未识别到广告画面，请人工查看".into(),
            ));
        }

        loop {
            let image = self.wait_until_stable(
                win,
                |img| {
                    vision::is_ad_done(img)
                        || vision::is_main_screen(img)
                        || vision::has_3x_button(img)
                        || vision::is_ad_abort_dialog(img)
                },
                90.0,
                0.25,
                2,
            )?;
            let image = match image {
                Some(img) => img,
                None => {
                    let current = self.capture(win)?;
                    if vision::is_ad_done(&current) {
                        self.close_ad_and_return_main(win)?;
                        return Ok(());
                    }
                    if vision::is_main_screen(&current) {
                        return Ok(());
                    }
                    return Err(FlowError::Attention(
                        "广告在 90 秒内未完成，请人工查看".into(),
                    ));
                }
            };
            if vision::is_ad_done(&image) {
                self.log("广告显示已获得奖励");
                self.close_ad_and_return_main(win)?;
                return Ok(());
            }
            if vision::is_main_screen(&image) {
                self.log("广告已自动关闭");
                return Ok(());
            }
            if vision::is_ad_abort_dialog(&image) {
                if !self.auto_continue_ad(win)? {
                    return Err(FlowError::Attention(
                        "自动点击广告确认弹窗的「继续」失败，请人工处理".into(),
                    ));
                }
                self.log("已点击「继续」，继续等待广告完成…");
                continue;
            }
            return Err(FlowError::Attention(
                "广告未完成即结束并返回开箱页，请人工查看".into(),
            ));
        }
    }

    fn claim_intel_popup(&mut self, win: &GameWindow) -> FlowResult<Rgb> {
        self.emit_state(RunState::Running, "领取南蛮情报");
        self.click(win, vision::INTEL_CLAIM_POINT)?;
        let image = self.wait_until_stable(
            win,
            |img| vision::is_main_screen(img) || vision::has_intel_badge(img),
            10.0,
            0.25,
            2,
        )?;
        match image {
            Some(img) => Ok(img),
            None => Err(FlowError::Attention(
                "点击领取南蛮情报后未返回主界面，请人工查看".into(),
            )),
        }
    }

    fn auto_continue_ad(&mut self, win: &GameWindow) -> FlowResult<bool> {
        self.log("检测到广告未看完确认弹窗，自动点击「继续」");
        self.emit_state(RunState::Running, "点击「继续」恢复观看广告");
        for _ in 0..2 {
            self.click(win, vision::AD_ABORT_CONTINUE_POINT)?;
            if self.dialog_gone(win, 1.5)? {
                return Ok(true);
            }
        }
        let (x, y) = vision::canonical_to_client(win.hwnd, vision::AD_ABORT_CONTINUE_POINT);
        win::temporary_foreground_click(win.hwnd, x, y);
        self.dialog_gone(win, 1.5)
    }

    fn dialog_gone(&mut self, win: &GameWindow, timeout: f64) -> FlowResult<bool> {
        let started = Instant::now();
        while started.elapsed().as_secs_f64() < timeout {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            let image = self.capture(win)?;
            if !vision::is_ad_abort_dialog(&image) {
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(150));
        }
        Ok(false)
    }

    fn close_ad_and_return_main(&mut self, win: &GameWindow) -> FlowResult<()> {
        self.emit_state(RunState::Running, "点击关闭广告，返回主界面");
        for attempt in 1..=4 {
            self.click(win, vision::AD_CLOSE_POINT)?;
            let image = self.wait_until_stable(
                win,
                |img| {
                    vision::is_main_screen(img)
                        || vision::has_intel_badge(img)
                        || vision::is_intel_reward_popup(img)
                        || vision::is_ad_abort_dialog(img)
                },
                10.0,
                0.25,
                2,
            )?;
            let image = match image {
                Some(img) => img,
                None => {
                    let current = self.capture(win)?;
                    if vision::is_ad_done(&current) && attempt == 1 {
                        self.log("关闭按钮未生效，重试点击关闭");
                        continue;
                    }
                    return Err(FlowError::Attention(
                        "关闭广告后未回到主界面，请人工查看".into(),
                    ));
                }
            };
            if vision::is_ad_abort_dialog(&image) {
                self.log("点击关闭时广告尚未结束，自动点击「继续」");
                if !self.auto_continue_ad(win)? {
                    return Err(FlowError::Attention(
                        "自动点击「继续」失败，请手动处理广告确认弹窗并回到游戏主界面后点击继续"
                            .into(),
                    ));
                }
                self.log("已点击「继续」，等待广告完成…");
                let done_image = self.wait_until_stable(
                    win,
                    |img| {
                        vision::is_ad_done(img)
                            || vision::is_main_screen(img)
                            || vision::is_ad_abort_dialog(img)
                    },
                    90.0,
                    0.25,
                    2,
                )?;
                let done_image = match done_image {
                    Some(img) => img,
                    None => {
                        return Err(FlowError::Attention(
                            "恢复广告后在 90 秒内未完成，请人工查看".into(),
                        ));
                    }
                };
                if vision::is_ad_done(&done_image) {
                    self.log("广告显示已获得奖励");
                    continue;
                }
                if vision::is_ad_abort_dialog(&done_image) {
                    if !self.auto_continue_ad(win)? {
                        return Err(FlowError::Attention(
                            "自动点击「继续」失败，请人工处理广告确认弹窗后点击继续".into(),
                        ));
                    }
                    continue;
                }
                return Ok(());
            }
            return Ok(());
        }
        Err(FlowError::Attention(
            "多次尝试关闭广告仍未回到主界面，请人工查看".into(),
        ))
    }
}

fn run_worker(
    overrides: HashMap<isize, Role>,
    stop: Arc<AtomicBool>,
    cont: Arc<AtomicBool>,
    tx: Sender<WorkerEvent>,
) {
    let mut worker = Worker {
        stop,
        cont,
        tx,
        overrides,
        last_running_message: "运行中".into(),
    };
    while !worker.stopped() {
        match worker.run_session() {
            Ok(()) => break,
            Err(FlowError::Stopped) => break,
            Err(FlowError::Attention(message)) => {
                if worker.enter_attention(&message).is_err() {
                    break;
                }
            }
        }
    }
    let _ = worker.tx.send(WorkerEvent::Finished);
}
