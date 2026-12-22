// Copyright © 2026 鹤仙人
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::image::Rgb;
use crate::logging;
use crate::scanner;
use crate::state::{AdSource, DailyState};
use crate::vision::{self, BoostKind, Role};
use crate::win::{self, GameWindow};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SourceSelection {
    pub chest: bool,
    pub exp: bool,
    pub money: bool,
}

impl SourceSelection {
    pub fn any(&self) -> bool {
        self.chest || self.exp || self.money
    }

    pub fn contains(&self, source: AdSource) -> bool {
        match source {
            AdSource::Chest => self.chest,
            AdSource::Exp => self.exp,
            AdSource::Money => self.money,
        }
    }

    pub fn order(&self) -> Vec<AdSource> {
        [AdSource::Chest, AdSource::Exp, AdSource::Money]
            .into_iter()
            .filter(|source| self.contains(*source))
            .collect()
    }
}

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
    Finished(String),
}

enum ShareOutcome {
    Success(Option<u32>),
    Retry,
}

enum BoostOutcome {
    AdCompleted,
    ShareCompleted(Option<u32>),
    DailyLimit,
    NotStarted,
}

enum BoostStart {
    Ad(Rgb),
    ShareDialog(isize),
    LimitToast,
    None,
}

pub struct WorkerHandle {
    stop: Arc<AtomicBool>,
    cont: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn start(
        overrides: HashMap<isize, Role>,
        sources: SourceSelection,
        initial_role_cache: HashMap<isize, Role>,
        tx: Sender<WorkerEvent>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let cont = Arc::new(AtomicBool::new(true));
        let stop2 = stop.clone();
        let cont2 = cont.clone();
        let join = thread::spawn(move || {
            let tx_panic = tx.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_worker(overrides, sources, initial_role_cache, stop2, cont2, tx);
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
    role_cache: HashMap<isize, Role>,
    sources: SourceSelection,
    source_order: Vec<AdSource>,
    next_source: usize,
    daily: DailyState,
    last_running_message: String,
    chest_no_chest_logged: bool,
    exp_failed: bool,
    money_failed: bool,
    exp_exhausted: bool,
    money_exhausted: bool,
    exp_consume_failures: u32,
    money_consume_failures: u32,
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
        vision::capture_canonical(win.hwnd)
            .map_err(|e| FlowError::Attention(format!("截图失败：{e}")))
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

    fn record_ad(&mut self, source: AdSource) {
        self.daily.record_ad(source);
        if let Err(err) = self.daily.save() {
            logging::log_line(&format!("保存每日广告状态失败：{err}"));
        }
        match source {
            AdSource::Chest => self.log(&format!(
                "广告完成，今日本程序已记广告 {} 次（全部小号合计）",
                self.daily.total_ads
            )),
            AdSource::Exp => self.log(&format!(
                "3倍经验广告完成，本程序今日已记 3倍经验 {} 次、累计广告 {} 次（全部小号合计）",
                self.daily.exp_ads, self.daily.total_ads
            )),
            AdSource::Money => self.log(&format!(
                "3倍金钱广告完成，本程序今日已记 3倍金钱 {} 次、累计广告 {} 次（全部小号合计）",
                self.daily.money_ads, self.daily.total_ads
            )),
        }
    }

    fn mark_exhausted(&mut self, source: AdSource, reason: &str) {
        let exhausted = match source {
            AdSource::Exp => &mut self.exp_exhausted,
            AdSource::Money => &mut self.money_exhausted,
            AdSource::Chest => return,
        };
        if !*exhausted {
            *exhausted = true;
            self.log(&format!(
                "{}今日广告已达上限（{}），跳过该来源",
                source.label(),
                reason
            ));
        }
    }

    fn run_session(&mut self) -> FlowResult<()> {
        self.overrides = self
            .overrides
            .iter()
            .filter(|(_, role)| matches!(role, Role::Big | Role::Small))
            .map(|(k, v)| (*k, *v))
            .collect();
        self.daily.ensure_today();
        self.source_order = self.sources.order();
        self.next_source = 0;
        let selected: Vec<&str> = self.source_order.iter().map(|s| s.label()).collect();
        self.log(&format!(
            "已选广告来源：{}；今日本程序已记（全部小号合计）：总广告 {}，3倍经验 {}，3倍金钱 {}",
            selected.join("、"),
            self.daily.total_ads,
            self.daily.exp_ads,
            self.daily.money_ads
        ));
        self.emit_state(RunState::Running, "正在扫描游戏窗口…");
        let statuses = scanner::scan_windows(&self.overrides, &mut self.role_cache);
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
        let target_count = targets.len();
        let multi = target_count > 1;
        let mut intel_count = 0usize;
        let mut finished_messages: Vec<String> = Vec::new();
        let mut nochest_count = 0usize;
        for win in targets {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            self.emit_state(RunState::Running, format!("处理小号窗口（PID {}）", win.pid));
            match self.run_target(&win)? {
                TargetResult::Intel => {
                    intel_count += 1;
                    if multi {
                        self.log(&format!(
                            "小号窗口 PID {} 已获得情报，继续处理其他小号…",
                            win.pid
                        ));
                    }
                }
                TargetResult::Finished(message) => {
                    if multi {
                        self.log(&format!(
                            "小号窗口 PID {}：{}，继续处理其他小号…",
                            win.pid, message
                        ));
                    }
                    finished_messages.push(message);
                }
                TargetResult::NoChest => {
                    nochest_count += 1;
                }
            }
        }
        if nochest_count > 0 && nochest_count == target_count {
            return Err(FlowError::Attention("所有小号均无可用宝箱，已停止".into()));
        }
        let message = if target_count == 1 {
            if intel_count == 1 {
                "已获得情报，任务暂停".to_string()
            } else {
                finished_messages.remove(0)
            }
        } else {
            let mut parts: Vec<String> = Vec::new();
            if intel_count > 0 {
                parts.push(format!("{} 个小号已获得情报", intel_count));
            }
            if !finished_messages.is_empty() {
                parts.push(format!("{} 个小号今日次数已用完", finished_messages.len()));
            }
            if nochest_count > 0 {
                parts.push(format!("{} 个小号无可用宝箱", nochest_count));
            }
            format!("所有小号已处理完毕：{}", parts.join("；"))
        };
        self.emit_state(RunState::Done, message.clone());
        logging::log_line(&message);
        Ok(())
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

    fn wait_for_boost_cooldown(
        &mut self,
        win: &GameWindow,
        blocked: &[(AdSource, Option<u64>)],
    ) -> FlowResult<()> {
        let mut last_status = String::new();
        loop {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            self.wait_ready(win)?;
            self.daily.ensure_today();
            let image = self.capture(win)?;
            if !vision::is_main_screen(&image) {
                return Ok(());
            }
            let mut still_blocked: Vec<(AdSource, u64)> = Vec::new();
            let mut considered = 0usize;
            for (source, _) in blocked {
                let kind = match source {
                    AdSource::Exp => BoostKind::Exp,
                    AdSource::Money => BoostKind::Money,
                    AdSource::Chest => continue,
                };
                considered += 1;
                if let Some(secs) = vision::boost_timer_seconds(&image, kind) {
                    if secs >= vision::BOOST_TIMER_LIMIT_SECS {
                        still_blocked.push((*source, secs));
                    }
                }
            }
            if still_blocked.is_empty() || still_blocked.len() < considered {
                if !last_status.is_empty() {
                    self.log("3倍奖励时长已低于 3 小时，继续运行…");
                }
                return Ok(());
            }
            let (source, secs) = still_blocked[0];
            let status = format!(
                "等待{}奖励时长降至 3 小时以下（当前 {}）…",
                source.label(),
                vision::format_timer_seconds(secs)
            );
            if status != last_status {
                last_status = status.clone();
                self.emit_state(RunState::Running, status);
            }
            for _ in 0..10 {
                if self.stopped() {
                    return Err(FlowError::Stopped);
                }
                if !self.cont.load(Ordering::SeqCst) {
                    break;
                }
                thread::sleep(Duration::from_millis(500));
            }
        }
    }

    fn run_target(&mut self, win: &GameWindow) -> FlowResult<TargetResult> {
        self.log(&format!(
            "开始处理小号窗口 PID {}（窗口句柄 {}）",
            win.pid, win.hwnd
        ));
        self.chest_no_chest_logged = false;
        self.exp_failed = false;
        self.money_failed = false;
        self.exp_exhausted = false;
        self.money_exhausted = false;
        self.exp_consume_failures = 0;
        self.money_consume_failures = 0;
        self.next_source = 0;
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
                    if !self.sources.chest {
                        return Err(FlowError::Attention(
                            "当前停留在开箱页，请先回到游戏主界面后点击继续".into(),
                        ));
                    }
                    let variant = vision::button_3x_variant(&image);
                    match variant {
                        Some("share") => {
                            cycles += 1;
                            let remaining = self.claim_share_threefold(win, cycles)?;
                            if remaining == Some(0) {
                                return Ok(TargetResult::Finished(
                                    "今日分享次数已用完，任务暂停".into(),
                                ));
                            }
                        }
                        None => {
                            return Err(FlowError::Attention(
                                "无法识别三倍领取按钮类型，请人工查看".into(),
                            ));
                        }
                        Some(_) => {
                            cycles += 1;
                            if self.claim_threefold(win, cycles)? {
                                self.record_ad(AdSource::Chest);
                            }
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
                    self.daily.ensure_today();
                    let mut exp_count = if self.sources.exp {
                        vision::boost_reward_count(&image, BoostKind::Exp)
                    } else {
                        vision::BoostCount::Zero
                    };
                    let mut money_count = if self.sources.money {
                        vision::boost_reward_count(&image, BoostKind::Money)
                    } else {
                        vision::BoostCount::Zero
                    };
                    // 未知可能来自怪物走动或动画遮挡，重试数帧再判定。
                    let mut retries = 0;
                    while retries < 5
                        && (self.sources.exp && exp_count == vision::BoostCount::Unknown
                            || self.sources.money
                                && money_count == vision::BoostCount::Unknown)
                    {
                        retries += 1;
                        thread::sleep(Duration::from_millis(350));
                        let retry_image = self.capture(win)?;
                        if !vision::is_main_screen(&retry_image) {
                            break;
                        }
                        if self.sources.exp && exp_count == vision::BoostCount::Unknown {
                            exp_count = vision::boost_reward_count(&retry_image, BoostKind::Exp);
                        }
                        if self.sources.money && money_count == vision::BoostCount::Unknown {
                            money_count =
                                vision::boost_reward_count(&retry_image, BoostKind::Money);
                        }
                    }
                    if self.sources.exp {
                        match exp_count {
                            vision::BoostCount::Unknown => {
                                return Err(FlowError::Attention(
                                    "无法识别3倍经验奖励次数，请人工查看".into(),
                                ));
                            }
                            vision::BoostCount::Limited => {
                                self.mark_exhausted(AdSource::Exp, "按钮显示禁止图标");
                            }
                            _ => {}
                        }
                    }
                    if self.sources.money {
                        match money_count {
                            vision::BoostCount::Unknown => {
                                return Err(FlowError::Attention(
                                    "无法识别3倍金钱奖励次数，请人工查看".into(),
                                ));
                            }
                            vision::BoostCount::Limited => {
                                self.mark_exhausted(AdSource::Money, "按钮显示禁止图标");
                            }
                            _ => {}
                        }
                    }
                    let exp_timer = if self.sources.exp {
                        vision::boost_timer_seconds(&image, BoostKind::Exp)
                    } else {
                        None
                    };
                    let money_timer = if self.sources.money {
                        vision::boost_timer_seconds(&image, BoostKind::Money)
                    } else {
                        None
                    };
                    let mut pending_use: Vec<(AdSource, u32, Option<u64>)> = Vec::new();
                    if self.sources.exp {
                        if let vision::BoostCount::Count(n) = exp_count {
                            if n > 0 {
                                pending_use.push((AdSource::Exp, n, exp_timer));
                            }
                        }
                    }
                    if self.sources.money {
                        if let vision::BoostCount::Count(n) = money_count {
                            if n > 0 {
                                pending_use.push((AdSource::Money, n, money_timer));
                            }
                        }
                    }
                    if !pending_use.is_empty() {
                        let (source, count, timer) = pending_use
                            .iter()
                            .find(|(_, _, timer)| !vision::is_boost_timer_blocked(*timer))
                            .copied()
                            .unwrap_or(pending_use[0]);
                        self.consume_one_boost_reward(win, source, count, timer)?;
                        continue;
                    }
                    let chest_available = vision::has_chest(&image);
                    if self.sources.chest && !self.sources.exp && !self.sources.money {
                        if !chest_available {
                            self.log("宝箱数量为 0");
                            return Ok(TargetResult::NoChest);
                        }
                        self.log(&format!("第 {} 轮：点击宝箱", cycles + 1));
                        self.open_chest(win)?;
                        continue;
                    }
                    let order = self.source_order.clone();
                    if order.is_empty() {
                        return Err(FlowError::Attention(
                            "未勾选任何广告来源，请至少在界面中勾选一个来源".into(),
                        ));
                    }
                    let mut cooldown_blocked: Vec<(AdSource, Option<u64>)> = Vec::new();
                    let mut chosen: Option<(usize, AdSource)> = None;
                    for offset in 0..order.len() {
                        let idx = (self.next_source + offset) % order.len();
                        let source = order[idx];
                        match source {
                            AdSource::Chest => {
                                if !chest_available {
                                    if !self.chest_no_chest_logged {
                                        self.log("宝箱数量为 0，跳过开宝箱");
                                        self.chest_no_chest_logged = true;
                                    }
                                    continue;
                                }
                                chosen = Some((idx, source));
                                break;
                            }
                            AdSource::Exp | AdSource::Money => {
                                let exhausted = match source {
                                    AdSource::Exp => self.exp_exhausted,
                                    AdSource::Money => self.money_exhausted,
                                    AdSource::Chest => false,
                                };
                                if exhausted {
                                    continue;
                                }
                                let failed = match source {
                                    AdSource::Exp => self.exp_failed,
                                    AdSource::Money => self.money_failed,
                                    AdSource::Chest => false,
                                };
                                if failed {
                                    continue;
                                }
                                let timer = match source {
                                    AdSource::Exp => exp_timer,
                                    AdSource::Money => money_timer,
                                    AdSource::Chest => None,
                                };
                                if vision::is_boost_timer_blocked(timer) {
                                    cooldown_blocked.push((source, timer));
                                    continue;
                                }
                                chosen = Some((idx, source));
                                break;
                            }
                        }
                    }
                    if let Some((idx, source)) = chosen {
                        self.next_source = (idx + 1) % order.len();
                        match source {
                            AdSource::Chest => {
                                self.log(&format!("第 {} 轮：点击宝箱", cycles + 1));
                                self.open_chest(win)?;
                            }
                            AdSource::Exp | AdSource::Money => {
                                let timer = match source {
                                    AdSource::Exp => exp_timer,
                                    AdSource::Money => money_timer,
                                    AdSource::Chest => None,
                                };
                                if let Some(secs) = timer {
                                    self.log(&format!(
                                        "{}奖励时长 {}，本程序今日已记 {} 次",
                                        source.label(),
                                        vision::format_timer_seconds(secs),
                                        self.daily.ad_count(source)
                                    ));
                                }
                                match self.claim_boost_ad(win, source)? {
                                    BoostOutcome::AdCompleted => self.record_ad(source),
                                    BoostOutcome::ShareCompleted(remaining) => {
                                        if remaining == Some(0) {
                                            return Ok(TargetResult::Finished(
                                                "今日分享次数已用完，任务暂停".into(),
                                            ));
                                        }
                                    }
                                    BoostOutcome::DailyLimit => {
                                        self.mark_exhausted(source, "游戏提示：本功能每天限10次");
                                    }
                                    BoostOutcome::NotStarted => match source {
                                        AdSource::Exp => self.exp_failed = true,
                                        AdSource::Money => self.money_failed = true,
                                        AdSource::Chest => {}
                                    },
                                }
                            }
                        }
                        continue;
                    }
                    if !cooldown_blocked.is_empty() {
                        self.log(&format!(
                            "{}奖励时长已达 3 小时，等待降至 3 小时以下…",
                            cooldown_blocked[0].0.label()
                        ));
                        self.wait_for_boost_cooldown(win, &cooldown_blocked)?;
                        continue;
                    }
                    let any_failed = (self.sources.exp && self.exp_failed)
                        || (self.sources.money && self.money_failed);
                    if any_failed {
                        let failed_source = if self.sources.exp && self.exp_failed {
                            AdSource::Exp
                        } else {
                            AdSource::Money
                        };
                        return Err(FlowError::Attention(format!(
                            "{}广告未能开始，请人工查看",
                            failed_source.label()
                        )));
                    }
                    let message = if self.sources.exp
                        && !self.sources.money
                        && !self.sources.chest
                    {
                        "今日3倍经验广告次数已用完，任务暂停".to_string()
                    } else if self.sources.money && !self.sources.exp && !self.sources.chest {
                        "今日3倍金钱广告次数已用完，任务暂停".to_string()
                    } else {
                        "今日所选广告来源次数已用完，任务暂停".to_string()
                    };
                    return Ok(TargetResult::Finished(message));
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
            let image = self.wait_until_stable(win, vision::has_3x_button, 20.0, 0.25, 2)?;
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

    fn log_share_result(&mut self, remaining: Option<u32>) {
        match remaining {
            Some(0) => self.log("分享成功，今日剩余分享 0 次"),
            Some(n) => self.log(&format!("分享成功，今日剩余分享 {} 次", n)),
            None => self.log("分享成功，3倍奖励已领取"),
        }
    }

    fn wait_share_dialog(&mut self, timeout: f64) -> FlowResult<Option<isize>> {
        let started = Instant::now();
        loop {
            if let Some(h) = win::find_share_dialog() {
                return Ok(Some(h));
            }
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            if started.elapsed().as_secs_f64() >= timeout {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(80));
        }
    }

    fn wait_share_outcome(&mut self, win: &GameWindow) -> FlowResult<ShareOutcome> {
        let image = self.wait_until_stable(
            win,
            |img| {
                vision::is_main_screen(img)
                    || vision::has_intel_badge(img)
                    || vision::is_intel_reward_popup(img)
                    || vision::has_3x_button(img)
            },
            5.0,
            0.25,
            2,
        )?;
        let image = match image {
            Some(img) => img,
            None => {
                let current = self.capture(win)?;
                if vision::is_main_screen(&current)
                    || vision::has_intel_badge(&current)
                    || vision::is_intel_reward_popup(&current)
                {
                    current
                } else if vision::has_3x_button(&current) {
                    return Ok(ShareOutcome::Retry);
                } else {
                    return Err(FlowError::Attention(
                        "取消分享窗口后未识别到游戏画面，请人工查看".into(),
                    ));
                }
            }
        };
        if vision::has_3x_button(&image) && !vision::is_main_screen(&image) {
            return Ok(ShareOutcome::Retry);
        }
        let mut remaining = vision::parse_share_remaining(&vision::share_toast_text(&image));
        if remaining.is_none() && vision::is_main_screen(&image) {
            if let Ok(current) = self.capture(win) {
                if vision::is_main_screen(&current) {
                    if let Some(r) =
                        vision::parse_share_remaining(&vision::share_toast_text(&current))
                    {
                        remaining = Some(r);
                    }
                }
            }
        }
        Ok(ShareOutcome::Success(remaining))
    }

    fn wait_boost_start(&mut self, win: &GameWindow, timeout: f64) -> FlowResult<BoostStart> {
        let started = Instant::now();
        let mut blocked_total = 0.0f64;
        let mut streak = 0usize;
        loop {
            blocked_total += self.wait_ready(win)?;
            if started.elapsed().as_secs_f64() - blocked_total >= timeout {
                return Ok(BoostStart::None);
            }
            if let Some(dialog) = win::find_share_dialog() {
                return Ok(BoostStart::ShareDialog(dialog));
            }
            let image = self.capture(win)?;
            if vision::is_boost_limit_toast(&image) {
                return Ok(BoostStart::LimitToast);
            }
            if vision::is_ad_playing(&image) || vision::is_ad_done(&image) {
                streak += 1;
                if streak >= 2 {
                    return Ok(BoostStart::Ad(image));
                }
            } else {
                streak = 0;
            }
            thread::sleep(Duration::from_millis(200));
        }
    }

    fn share_reward_granted(
        &mut self,
        win: &GameWindow,
        kind: BoostKind,
        before_timer: Option<u64>,
        before_count: vision::BoostCount,
    ) -> FlowResult<bool> {
        // 分享后游戏会播放领取动画，等待计时器/徽章更新后再判定。
        let started = Instant::now();
        while started.elapsed().as_secs_f64() < 5.0 {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            let image = self.capture(win)?;
            if vision::is_main_screen(&image) {
                if let (Some(before), Some(after)) = (
                    before_timer,
                    vision::boost_timer_seconds(&image, kind),
                ) {
                    if after >= before + 240 {
                        return Ok(true);
                    }
                }
                let after_count = vision::boost_reward_count(&image, kind);
                if matches!(before_count, vision::BoostCount::Share)
                    && !matches!(
                        after_count,
                        vision::BoostCount::Share | vision::BoostCount::Unknown
                    )
                {
                    return Ok(true);
                }
            }
            thread::sleep(Duration::from_millis(300));
        }
        Ok(false)
    }

    fn reset_consume_failures(&mut self, source: AdSource) {
        match source {
            AdSource::Exp => self.exp_consume_failures = 0,
            AdSource::Money => self.money_consume_failures = 0,
            AdSource::Chest => {}
        }
    }

    fn bump_consume_failure(&mut self, source: AdSource) -> u32 {
        match source {
            AdSource::Exp => {
                self.exp_consume_failures += 1;
                self.exp_consume_failures
            }
            AdSource::Money => {
                self.money_consume_failures += 1;
                self.money_consume_failures
            }
            AdSource::Chest => 0,
        }
    }

    fn consume_one_boost_reward(
        &mut self,
        win: &GameWindow,
        source: AdSource,
        before_count: u32,
        _before_timer: Option<u64>,
    ) -> FlowResult<()> {
        let (kind, point, label) = match source {
            AdSource::Exp => (BoostKind::Exp, vision::BOOST_EXP_POINT, "3倍经验"),
            AdSource::Money => (BoostKind::Money, vision::BOOST_MONEY_POINT, "3倍金钱"),
            AdSource::Chest => return Ok(()),
        };
        self.emit_state(
            RunState::Running,
            format!("使用{}奖励次数（剩余 {} 次）", label, before_count),
        );
        self.click(win, point)?;
        let started = Instant::now();
        let mut saw_main = false;
        while started.elapsed().as_secs_f64() < 3.0 {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            thread::sleep(Duration::from_millis(160));
            let image = self.capture(win)?;
            if !vision::is_main_screen(&image) {
                return Ok(());
            }
            saw_main = true;
            let count = vision::boost_reward_count(&image, kind);
            let timer = vision::boost_timer_seconds(&image, kind);
            match count {
                vision::BoostCount::Zero => {
                    self.reset_consume_failures(source);
                    let tdesc = timer
                        .map(vision::format_timer_seconds)
                        .unwrap_or_else(|| "0:00".into());
                    self.log(&format!(
                        "已使用 1 次{}奖励（剩余 0 次，奖励时长 {}）",
                        label, tdesc
                    ));
                    return Ok(());
                }
                vision::BoostCount::Limited => {
                    self.reset_consume_failures(source);
                    self.mark_exhausted(source, "按钮显示禁止图标");
                    return Ok(());
                }
                vision::BoostCount::Share => {
                    self.reset_consume_failures(source);
                    return Ok(());
                }
                vision::BoostCount::Count(n) if n < before_count => {
                    self.reset_consume_failures(source);
                    let tdesc = timer
                        .map(vision::format_timer_seconds)
                        .unwrap_or_else(|| "未显示".into());
                    self.log(&format!(
                        "已使用 1 次{}奖励（剩余 {} 次，奖励时长 {}）",
                        label, n, tdesc
                    ));
                    return Ok(());
                }
                _ => {}
            }
        }
        if !saw_main {
            return Ok(());
        }
        let current = self.capture(win)?;
        if !vision::is_main_screen(&current) {
            return Ok(());
        }
        let count = vision::boost_reward_count(&current, kind);
        let timer = vision::boost_timer_seconds(&current, kind);
        match count {
            vision::BoostCount::Limited => {
                self.reset_consume_failures(source);
                self.mark_exhausted(source, "按钮显示禁止图标");
                return Ok(());
            }
            vision::BoostCount::Share => {
                self.reset_consume_failures(source);
                return Ok(());
            }
            _ => {}
        }
        if matches!(count, vision::BoostCount::Zero)
            || matches!(count, vision::BoostCount::Count(n) if n < before_count)
        {
            self.reset_consume_failures(source);
            let left = match count {
                vision::BoostCount::Zero => "0".to_string(),
                vision::BoostCount::Count(n) => n.to_string(),
                _ => "?".to_string(),
            };
            let tdesc = timer
                .map(vision::format_timer_seconds)
                .unwrap_or_else(|| "未显示".into());
            self.log(&format!(
                "已使用 1 次{}奖励（剩余 {} 次，奖励时长 {}）",
                label, left, tdesc
            ));
            return Ok(());
        }
        if vision::is_boost_timer_blocked(timer) {
            self.log(&format!(
                "{}奖励时长已达 3 小时，等待降至 3 小时以下后继续使用次数…",
                label
            ));
            self.emit_state(
                RunState::Running,
                format!("等待{}奖励时长降至 3 小时以下…", label),
            );
            let blocked = [(source, timer)];
            self.wait_for_boost_cooldown(win, &blocked)?;
            return Ok(());
        }
        let failures = self.bump_consume_failure(source);
        if failures >= 2 {
            return Err(FlowError::Attention(format!(
                "点击{}按钮后奖励次数未减少，请人工查看",
                label
            )));
        }
        self.log(&format!("点击{}按钮后未检测到次数减少，重试", label));
        thread::sleep(Duration::from_millis(500));
        Ok(())
    }

    fn claim_share_threefold(
        &mut self,
        win: &GameWindow,
        cycle: usize,
    ) -> FlowResult<Option<u32>> {
        for attempt in 1..=5 {
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            if let Some(dialog) = win::find_share_dialog() {
                let _ = win::close_share_dialog(dialog);
            }
            self.emit_state(
                RunState::Running,
                format!("第 {} 轮：分享版三倍领取（{}/5）", cycle, attempt),
            );
            if attempt == 1 {
                self.log("检测到分享版三倍领取，点击分享按钮并取消分享窗口");
            }
            self.click(win, vision::CLAIM_3X_POINT)?;
            let dialog = self.wait_share_dialog(3.0)?;
            if let Some(h) = dialog {
                self.log("已打开“微信发送给”窗口，取消分享");
                if !win::close_share_dialog(h) {
                    return Err(FlowError::Attention(
                        "无法关闭“微信发送给”分享窗口，请人工查看".into(),
                    ));
                }
            } else {
                self.log("未出现“微信发送给”窗口，检查游戏画面");
            }
            if self.stopped() {
                return Err(FlowError::Stopped);
            }
            match self.wait_share_outcome(win)? {
                ShareOutcome::Success(remaining) => {
                    self.log_share_result(remaining);
                    return Ok(remaining);
                }
                ShareOutcome::Retry => {
                    if attempt < 5 {
                        self.log("分享奖励尚未触发，重试分享");
                        thread::sleep(Duration::from_millis(800));
                        continue;
                    }
                }
            }
        }
        Err(FlowError::Attention(
            "分享版三倍领取已重试 5 次仍未触发奖励，请人工查看".into(),
        ))
    }

    fn claim_threefold(&mut self, win: &GameWindow, cycle: usize) -> FlowResult<bool> {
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
                    return Ok(true);
                }
                if vision::is_main_screen(&image) {
                    self.log("点击三倍领取后直接返回主界面，继续下一轮");
                    return Ok(false);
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
                        return Ok(true);
                    }
                    if vision::is_main_screen(&current) {
                        self.log("广告已自动关闭");
                        return Ok(true);
                    }
                    return Err(FlowError::Attention(
                        "广告在 90 秒内未完成，请人工查看".into(),
                    ));
                }
            };
            if vision::is_ad_done(&image) {
                self.log("广告显示已获得奖励");
                self.close_ad_and_return_main(win)?;
                return Ok(true);
            }
            if vision::is_main_screen(&image) {
                self.log("广告已自动关闭");
                return Ok(true);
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

    fn claim_boost_ad(&mut self, win: &GameWindow, source: AdSource) -> FlowResult<BoostOutcome> {
        let point = match source {
            AdSource::Exp => vision::BOOST_EXP_POINT,
            AdSource::Money => vision::BOOST_MONEY_POINT,
            AdSource::Chest => return Ok(BoostOutcome::NotStarted),
        };
        let kind = match source {
            AdSource::Exp => BoostKind::Exp,
            AdSource::Money => BoostKind::Money,
            AdSource::Chest => return Ok(BoostOutcome::NotStarted),
        };
        let label = source.label();
        let before_image = self.capture(win)?;
        let before_timer = vision::boost_timer_seconds(&before_image, kind);
        let before_count = vision::boost_reward_count(&before_image, kind);
        for attempt in 1..=2 {
            self.emit_state(RunState::Running, format!("点击{}广告", label));
            self.click(win, point)?;
            self.log(&format!("已点击{}按钮，等待广告开始…", label));
            match self.wait_boost_start(win, 8.0)? {
                BoostStart::ShareDialog(dialog) => {
                    self.log(&format!("{}：已打开“微信发送给”窗口，取消分享", label));
                    if !win::close_share_dialog(dialog) {
                        return Err(FlowError::Attention(
                            "无法关闭“微信发送给”分享窗口，请人工查看".into(),
                        ));
                    }
                    if self.stopped() {
                        return Err(FlowError::Stopped);
                    }
                    match self.wait_share_outcome(win)? {
                        ShareOutcome::Success(remaining) => {
                            self.log_share_result(remaining);
                            if self.share_reward_granted(
                                win,
                                kind,
                                before_timer,
                                before_count,
                            )? {
                                return Ok(BoostOutcome::ShareCompleted(remaining));
                            }
                            self.log(&format!("{}分享未触发奖励，暂时跳过该来源", label));
                            return Ok(BoostOutcome::NotStarted);
                        }
                        ShareOutcome::Retry => {
                            return Err(FlowError::Attention(format!(
                                "{}分享取消后仍停留在开箱页，请人工查看",
                                label
                            )));
                        }
                    }
                }
                BoostStart::Ad(image) => {
                    if vision::is_ad_done(&image) {
                        self.log("广告显示已获得奖励");
                        self.close_ad_and_return_main(win)?;
                        return Ok(BoostOutcome::AdCompleted);
                    }
                    self.log("广告播放中，等待出现“已获得奖励”…");
                    break;
                }
                BoostStart::LimitToast => {
                    return Ok(BoostOutcome::DailyLimit);
                }
                BoostStart::None => {
                    let current = self.capture(win)?;
                    if vision::is_boost_limit_toast(&current) {
                        return Ok(BoostOutcome::DailyLimit);
                    }
                    if vision::is_ad_done(&current) {
                        self.log("广告显示已获得奖励");
                        self.close_ad_and_return_main(win)?;
                        return Ok(BoostOutcome::AdCompleted);
                    }
                    if vision::is_main_screen(&current) {
                        if attempt == 1 {
                            self.log(&format!("{}广告未开始，重试点击", label));
                            continue;
                        }
                        self.log(&format!(
                            "{}广告未开始（可能今日已达上限），暂时跳过该来源",
                            label
                        ));
                        return Ok(BoostOutcome::NotStarted);
                    }
                    return Err(FlowError::Attention(format!(
                        "点击{}按钮后未识别到广告画面，请人工查看",
                        label
                    )));
                }
            }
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
                        self.log("广告显示已获得奖励");
                        self.close_ad_and_return_main(win)?;
                        return Ok(BoostOutcome::AdCompleted);
                    }
                    if vision::is_main_screen(&current) {
                        self.log("广告已自动关闭");
                        return Ok(BoostOutcome::AdCompleted);
                    }
                    return Err(FlowError::Attention(
                        "广告在 90 秒内未完成，请人工查看".into(),
                    ));
                }
            };
            if vision::is_ad_done(&image) {
                self.log("广告显示已获得奖励");
                self.close_ad_and_return_main(win)?;
                return Ok(BoostOutcome::AdCompleted);
            }
            if vision::is_main_screen(&image) {
                self.log("广告已自动关闭");
                return Ok(BoostOutcome::AdCompleted);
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
    sources: SourceSelection,
    role_cache: HashMap<isize, Role>,
    stop: Arc<AtomicBool>,
    cont: Arc<AtomicBool>,
    tx: Sender<WorkerEvent>,
) {
    let source_order = sources.order();
    let daily = DailyState::load_today();
    let mut worker = Worker {
        stop,
        cont,
        tx,
        overrides,
        role_cache,
        sources,
        source_order,
        next_source: 0,
        daily,
        last_running_message: "运行中".into(),
        chest_no_chest_logged: false,
        exp_failed: false,
        money_failed: false,
        exp_exhausted: false,
        money_exhausted: false,
        exp_consume_failures: 0,
        money_consume_failures: 0,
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
