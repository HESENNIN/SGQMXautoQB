// Copyright © 2026 鹤仙人
use std::sync::OnceLock;

use crate::image::{rgb_to_gray, Gray, Rgb};
use crate::ocr;
use crate::win;

pub const CANON_W: usize = 488;
pub const CANON_H: usize = 866;

pub const CHEST_POINT: (f64, f64) = (30.0, 352.0);
pub const CLAIM_3X_POINT: (f64, f64) = (244.0, 587.0);
pub const AD_CLOSE_POINT: (f64, f64) = (460.0, 24.0);
pub const AD_ABORT_CONTINUE_POINT: (f64, f64) = (320.0, 477.0);
pub const INTEL_CLAIM_POINT: (f64, f64) = (245.0, 583.0);
pub const BOOST_EXP_POINT: (f64, f64) = (30.0, 460.0);
pub const BOOST_MONEY_POINT: (f64, f64) = (30.0, 522.0);
pub const BOOST_TIMER_LIMIT_SECS: u64 = 3 * 3600;

const EXP_TIMER_CROPS: [(usize, usize, usize, usize); 2] = [(6, 483, 58, 498), (10, 484, 54, 497)];
const MONEY_TIMER_CROPS: [(usize, usize, usize, usize); 2] = [(8, 541, 60, 560), (6, 543, 58, 558)];

const MAIN_NAV_Y0: usize = 755;
const MAIN_NAV_Y1: usize = 866;
const MAIN_NAV_X0: usize = 40;
const MAIN_NAV_X1: usize = 145;
const MAIN_NAV_MIN_BRIGHTNESS: f64 = 70.0;
const MAIN_NAV_MIN_CORR: f64 = 0.80;

const BUTTON_3X_Y0: usize = 583;
const BUTTON_3X_Y1: usize = 659;
const BUTTON_3X_X0: usize = 117;
const BUTTON_3X_X1: usize = 373;

const BUTTON_ICON_Y0: usize = 575;
const BUTTON_ICON_Y1: usize = 632;
const BUTTON_ICON_X0: usize = 150;
const BUTTON_ICON_X1: usize = 240;

const INTEL_BADGE_Y0: usize = 778;
const INTEL_BADGE_Y1: usize = 812;
const INTEL_BADGE_X0: usize = 326;
const INTEL_BADGE_X1: usize = 360;

const INTEL_POPUP_Y0: usize = 148;
const INTEL_POPUP_Y1: usize = 206;
const INTEL_POPUP_X0: usize = 180;
const INTEL_POPUP_X1: usize = 309;

const CHEST_BADGE_Y0: usize = 326;
const CHEST_BADGE_Y1: usize = 348;
const CHEST_BADGE_X0: usize = 36;
const CHEST_BADGE_X1: usize = 62;

const ROLE_Y0: usize = 22;
const ROLE_Y1: usize = 52;
const ROLE_X0: usize = 4;
const ROLE_X1: usize = 32;

const ABORT_Y0: usize = 340;
const ABORT_Y1: usize = 530;
const ABORT_X0: usize = 80;
const ABORT_X1: usize = 410;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Role {
    Big,
    Small,
    Unknown,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Big => "大号",
            Role::Small => "小号",
            Role::Unknown => "待确认",
        }
    }
}

struct Templates {
    bottom_nav: Gray,
    button_3x: Gray,
    button_3x_video: Gray,
    button_3x_share: Gray,
    intel_popup_title: Gray,
    ad_abort_dialog: Gray,
    play_badge_orange: Rgb,
    play_badge_cyan: Rgb,
    limit_badge_cyan: Rgb,
    share_badge_cyan: Rgb,
    share_badge_orange: Rgb,
}

fn templates() -> &'static Templates {
    static T: OnceLock<Templates> = OnceLock::new();
    T.get_or_init(|| Templates {
        bottom_nav: Gray::from_png_bytes(include_bytes!("../assets/templates/bottom_nav.png"))
            .expect("bottom_nav template"),
        button_3x: Gray::from_png_bytes(include_bytes!("../assets/templates/button_3x.png"))
            .expect("button_3x template"),
        button_3x_video: Gray::from_png_bytes(include_bytes!(
            "../assets/templates/button_3x_video.png"
        ))
        .expect("button_3x_video template"),
        button_3x_share: Gray::from_png_bytes(include_bytes!(
            "../assets/templates/button_3x_share.png"
        ))
        .expect("button_3x_share template"),
        intel_popup_title: Gray::from_png_bytes(include_bytes!(
            "../assets/templates/intel_popup_title.png"
        ))
        .expect("intel_popup_title template"),
        ad_abort_dialog: Gray::from_png_bytes(include_bytes!(
            "../assets/templates/ad_abort_dialog.png"
        ))
        .expect("ad_abort_dialog template"),
        play_badge_orange: Rgb::from_image_bytes(include_bytes!(
            "../assets/templates/play_badge_orange.png"
        ))
        .expect("play_badge_orange template"),
        play_badge_cyan: Rgb::from_image_bytes(include_bytes!(
            "../assets/templates/play_badge_cyan.png"
        ))
        .expect("play_badge_cyan template"),
        limit_badge_cyan: Rgb::from_image_bytes(include_bytes!(
            "../assets/templates/limit_badge_cyan.png"
        ))
        .expect("limit_badge_cyan template"),
        share_badge_cyan: Rgb::from_image_bytes(include_bytes!(
            "../assets/templates/share_badge_cyan.png"
        ))
        .expect("share_badge_cyan template"),
        share_badge_orange: Rgb::from_image_bytes(include_bytes!(
            "../assets/templates/share_badge_orange.png"
        ))
        .expect("share_badge_orange template"),
    })
}

fn corr(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let n = a.len() as f64;
    let mut sa = 0.0f64;
    let mut sb = 0.0f64;
    for i in 0..a.len() {
        sa += a[i] as f64;
        sb += b[i] as f64;
    }
    let ma = sa / n;
    let mb = sb / n;
    let mut num = 0.0f64;
    let mut da = 0.0f64;
    let mut db = 0.0f64;
    for i in 0..a.len() {
        let x = a[i] as f64 - ma;
        let y = b[i] as f64 - mb;
        num += x * y;
        da += x * x;
        db += y * y;
    }
    let denom = (da * db).sqrt();
    if denom < 1e-6 {
        0.0
    } else {
        num / denom
    }
}

fn template_gray_crop(gray: &Gray, x0: usize, y0: usize, x1: usize, y1: usize) -> Gray {
    gray.crop(x0, y0, x1, y1)
}

fn match_template_coeff_normed(search: &[f32], sw: usize, sh: usize, templ: &[f32], tw: usize, th: usize) -> f32 {
    if tw == 0 || th == 0 || sw < tw || sh < th || search.len() != sw * sh || templ.len() != tw * th {
        return f32::NEG_INFINITY;
    }
    let n = (tw * th) as f64;
    let mut sum_t = 0.0f64;
    let mut sum_t2 = 0.0f64;
    for &v in templ {
        let v = v as f64;
        sum_t += v;
        sum_t2 += v * v;
    }
    let t_var = sum_t2 - sum_t * sum_t / n;
    if t_var <= 1e-12 {
        return f32::NEG_INFINITY;
    }
    let iw = sw + 1;
    let mut integral_sum = vec![0.0f64; iw * (sh + 1)];
    let mut integral_sq = vec![0.0f64; iw * (sh + 1)];
    for y in 0..sh {
        let mut row_sum = 0.0f64;
        let mut row_sq = 0.0f64;
        for x in 0..sw {
            let v = search[y * sw + x] as f64;
            row_sum += v;
            row_sq += v * v;
            let idx = (y + 1) * iw + (x + 1);
            integral_sum[idx] = integral_sum[y * iw + (x + 1)] + row_sum;
            integral_sq[idx] = integral_sq[y * iw + (x + 1)] + row_sq;
        }
    }
    let mut best = f32::NEG_INFINITY;
    for y in 0..=(sh - th) {
        for x in 0..=(sw - tw) {
            let x0 = x;
            let x1 = x + tw;
            let y0 = y;
            let y1 = y + th;
            let s = integral_sum[y1 * iw + x1] - integral_sum[y0 * iw + x1]
                - integral_sum[y1 * iw + x0]
                + integral_sum[y0 * iw + x0];
            let s2 = integral_sq[y1 * iw + x1] - integral_sq[y0 * iw + x1]
                - integral_sq[y1 * iw + x0]
                + integral_sq[y0 * iw + x0];
            let i_var = s2 - s * s / n;
            if i_var <= 1e-12 {
                continue;
            }
            let mut dot = 0.0f64;
            for ty in 0..th {
                let srow = &search[(y + ty) * sw + x..(y + ty) * sw + x + tw];
                let trow = &templ[ty * tw..(ty + 1) * tw];
                let mut row_dot = 0.0f32;
                for i in 0..tw {
                    row_dot += srow[i] * trow[i];
                }
                dot += row_dot as f64;
            }
            let num = dot - sum_t * s / n;
            let corr = (num / (t_var * i_var).sqrt()) as f32;
            if corr > best {
                best = corr;
            }
        }
    }
    best
}

pub fn canonicalize(image: &Rgb, titlebar_px: usize) -> Result<Rgb, String> {
    if titlebar_px >= image.height {
        return Err("窗口内容区为空".into());
    }
    let content = image.crop(0, titlebar_px, image.width, image.height);
    if content.width == 0 || content.height == 0 {
        return Err("窗口内容区为空".into());
    }
    if content.width != CANON_W || content.height != CANON_H {
        Ok(content.resize_area(CANON_W, CANON_H))
    } else {
        Ok(content)
    }
}

pub fn capture_canonical(hwnd: isize) -> Result<Rgb, String> {
    let (image, ok) = win::capture_client(hwnd)?;
    if !ok {
        return Err("PrintWindow 截图失败".into());
    }
    canonicalize(&image, win::titlebar_height(hwnd).max(0) as usize)
}

pub fn map_canonical_point(point: (f64, f64), client_w: i32, client_h: i32, titlebar_px: i32) -> (i32, i32) {
    let content_height = (client_h - titlebar_px).max(1) as f64;
    let x = (point.0 * client_w as f64 / CANON_W as f64).round() as i32;
    let y = titlebar_px + (point.1 * content_height / CANON_H as f64).round() as i32;
    (x, y)
}

pub fn canonical_to_client(hwnd: isize, point: (f64, f64)) -> (i32, i32) {
    let (w, h) = win::get_client_size(hwnd);
    map_canonical_point(point, w, h, win::titlebar_height(hwnd))
}

pub fn classify_role(image: &Rgb) -> Role {
    let mut purple = 0usize;
    let mut total = 0usize;
    for y in ROLE_Y0..ROLE_Y1.min(image.height) {
        for x in ROLE_X0..ROLE_X1.min(image.width) {
            let (r, g, b) = image.get(x, y);
            let (r, g, b) = (r as i32, g as i32, b as i32);
            if b > 90 && b > g + 30 && r > g + 15 {
                purple += 1;
            }
            total += 1;
        }
    }
    // 活动期间大号角标可能显示为红色信封样式（同样带粉紫色像素），
    // 宁可保持判大：误判小号会导致程序操作大号。
    if total > 0 && purple as f64 / total as f64 > 0.04 {
        Role::Big
    } else {
        Role::Small
    }
}

fn nav_roi_gray(image: &Rgb) -> Gray {
    let gray = image.grayscale();
    template_gray_crop(&gray, MAIN_NAV_X0, MAIN_NAV_Y0, MAIN_NAV_X1, MAIN_NAV_Y1)
}

pub fn main_screen_score(image: &Rgb) -> f64 {
    let t = templates();
    let roi = nav_roi_gray(image);
    corr(&t.bottom_nav.data, &roi.data)
}

pub fn is_main_screen(image: &Rgb) -> bool {
    if image.width < MAIN_NAV_X1 || image.height < MAIN_NAV_Y1 {
        return false;
    }
    if main_screen_score(image) <= MAIN_NAV_MIN_CORR {
        return false;
    }
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for y in MAIN_NAV_Y0..MAIN_NAV_Y1 {
        for x in MAIN_NAV_X0..MAIN_NAV_X1 {
            let (r, g, b) = image.get(x, y);
            sum += (r as f64 + g as f64 + b as f64) / 3.0;
            count += 1;
        }
    }
    count > 0 && (sum / count as f64) > MAIN_NAV_MIN_BRIGHTNESS
}

fn mask_from_gray(gray: &Gray, threshold: u8) -> Vec<f32> {
    gray.data
        .iter()
        .map(|&v| if v > threshold { 1.0 } else { 0.0 })
        .collect()
}

pub fn has_3x_button(image: &Rgb) -> bool {
    if image.width <= BUTTON_3X_X1 || image.height <= BUTTON_3X_Y1 {
        return false;
    }
    let sw = BUTTON_3X_X1 - BUTTON_3X_X0;
    let sh = BUTTON_3X_Y1 - BUTTON_3X_Y0;
    let mut search = vec![0f32; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let (r, g, b) = image.get(BUTTON_3X_X0 + x, BUTTON_3X_Y0 + y);
            let (r, g, b) = (r as i32, g as i32, b as i32);
            search[y * sw + x] = if g > 150 && g - r > 50 && g - b > 50 {
                1.0
            } else {
                0.0
            };
        }
    }
    let t = templates();
    let templ = mask_from_gray(&t.button_3x, 127);
    match_template_coeff_normed(&search, sw, sh, &templ, t.button_3x.width, t.button_3x.height)
        > 0.70
}

pub fn button_3x_variant(image: &Rgb) -> Option<&'static str> {
    if image.width <= BUTTON_ICON_X1 || image.height <= BUTTON_ICON_Y1 {
        return None;
    }
    let sw = BUTTON_ICON_X1 - BUTTON_ICON_X0;
    let sh = BUTTON_ICON_Y1 - BUTTON_ICON_Y0;
    let mut search = vec![0f32; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let (_r, g, _b) = image.get(BUTTON_ICON_X0 + x, BUTTON_ICON_Y0 + y);
            search[y * sw + x] = if g > 190 { 1.0 } else { 0.0 };
        }
    }
    let t = templates();
    let tv = mask_from_gray(&t.button_3x_video, 127);
    let ts = mask_from_gray(&t.button_3x_share, 127);
    let sv = match_template_coeff_normed(
        &search,
        sw,
        sh,
        &tv,
        t.button_3x_video.width,
        t.button_3x_video.height,
    );
    let ss = match_template_coeff_normed(
        &search,
        sw,
        sh,
        &ts,
        t.button_3x_share.width,
        t.button_3x_share.height,
    );
    if sv.max(ss) < 0.70 {
        None
    } else if sv >= ss {
        Some("video")
    } else {
        Some("share")
    }
}

fn ad_status_fallback_text(image: &Rgb) -> String {
    if image.width < 140 || image.height < 32 {
        return String::new();
    }
    let crop = image.crop(70, 10, 140, 32);
    let gray_rgb = crop.grayscale().to_rgb();
    ocr::recognize_line(&gray_rgb).unwrap_or_default()
}

pub fn is_ad_done(image: &Rgb) -> bool {
    if is_main_screen(image) {
        return false;
    }
    let primary = ocr::pill_text(image);
    if ocr::text_is_done(&primary) {
        return true;
    }
    if primary.chars().any(|c| c.is_numeric()) || primary.contains('秒') {
        return false;
    }
    ocr::text_is_done(&ad_status_fallback_text(image))
}

pub fn is_ad_abort_dialog(image: &Rgb) -> bool {
    if is_main_screen(image) {
        return false;
    }
    if image.width < ABORT_X1 || image.height < ABORT_Y1 {
        return false;
    }
    let gray = image.grayscale();
    let search = template_gray_crop(&gray, ABORT_X0, ABORT_Y0, ABORT_X1, ABORT_Y1);
    let t = templates();
    let sw = search.width;
    let sh = search.height;
    let tw = t.ad_abort_dialog.width;
    let th = t.ad_abort_dialog.height;
    if sw < tw || sh < th {
        return false;
    }
    let search_f: Vec<f32> = search.data.iter().map(|&v| v as f32).collect();
    let templ_f: Vec<f32> = t.ad_abort_dialog.data.iter().map(|&v| v as f32).collect();
    match_template_coeff_normed(&search_f, sw, sh, &templ_f, tw, th) > 0.70
}

pub fn is_ad_playing(image: &Rgb) -> bool {
    !is_main_screen(image) && !has_3x_button(image)
}

fn rgb_to_hsv_opencv(r: i32, g: i32, b: i32) -> (i32, i32, i32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let v = max;
    let s = if max == 0 { 0 } else { delta * 255 / max };
    let mut h = if delta == 0 {
        0
    } else if max == r {
        (g - b) * 30 / delta
    } else if max == g {
        (b - r) * 30 / delta + 60
    } else {
        (r - g) * 30 / delta + 120
    };
    if h < 0 {
        h += 180;
    }
    (h, s, v)
}

pub fn intel_badge_score(image: &Rgb) -> i32 {
    let mut count = 0i32;
    for y in INTEL_BADGE_Y0..INTEL_BADGE_Y1.min(image.height) {
        for x in INTEL_BADGE_X0..INTEL_BADGE_X1.min(image.width) {
            let (r, g, b) = image.get(x, y);
            let (r, g, b) = (r as i32, g as i32, b as i32);
            let (h, s, v) = rgb_to_hsv_opencv(r, g, b);
            if h <= 7
                && s >= 150
                && v >= 35
                && (r as f64) > 1.7 * g as f64 + 8.0
                && (r as f64) > 1.7 * b as f64 + 8.0
            {
                count += 1;
            }
        }
    }
    count
}

pub fn has_intel_badge(image: &Rgb) -> bool {
    let score = intel_badge_score(image);
    score > 60 && score < 450
}

pub fn intel_popup_score(image: &Rgb) -> f64 {
    if image.width <= INTEL_POPUP_X1 || image.height <= INTEL_POPUP_Y1 {
        return 0.0;
    }
    let gray = image.grayscale();
    let search = template_gray_crop(&gray, INTEL_POPUP_X0, INTEL_POPUP_Y0, INTEL_POPUP_X1, INTEL_POPUP_Y1);
    let t = templates();
    let sw = search.width;
    let sh = search.height;
    let tw = t.intel_popup_title.width;
    let th = t.intel_popup_title.height;
    if sw < tw || sh < th {
        return 0.0;
    }
    let search_f: Vec<f32> = search.data.iter().map(|&v| v as f32).collect();
    let templ_f: Vec<f32> = t.intel_popup_title.data.iter().map(|&v| v as f32).collect();
    match_template_coeff_normed(&search_f, sw, sh, &templ_f, tw, th).max(0.0) as f64
}

pub fn is_intel_reward_popup(image: &Rgb) -> bool {
    if is_main_screen(image) {
        return false;
    }
    intel_popup_score(image) > 0.65
}

pub fn has_chest(image: &Rgb) -> bool {
    let mut red = 0i32;
    for y in CHEST_BADGE_Y0..CHEST_BADGE_Y1.min(image.height) {
        for x in CHEST_BADGE_X0..CHEST_BADGE_X1.min(image.width) {
            let (r, g, b) = image.get(x, y);
            if r > 190 && g < 80 && b < 80 {
                red += 1;
            }
        }
    }
    red > 20
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BoostKind {
    Exp,
    Money,
}

impl BoostKind {
    pub fn label(self) -> &'static str {
        match self {
            BoostKind::Exp => "3倍经验",
            BoostKind::Money => "3倍金钱",
        }
    }
}

fn ocr_crop_box(image: &Rgb, b: (usize, usize, usize, usize)) -> String {
    if image.width < b.2 || image.height < b.3 {
        return String::new();
    }
    let crop = image.crop(b.0, b.1, b.2, b.3);
    ocr::recognize_line(&crop).unwrap_or_default()
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BoostCount {
    Count(u32),
    Zero,
    Limited,
    Share,
    Unknown,
}

const BOOST_BADGE_ROIS: [(usize, usize, usize, usize); 2] = [(34, 435, 64, 465), (33, 488, 63, 519)];
const PLAY_BADGE_ROIS: [(usize, usize, usize, usize); 2] = [(30, 430, 68, 468), (30, 486, 68, 524)];

struct BadgeComponent {
    area: u32,
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
    sum_x: f64,
    sum_y: f64,
}

fn find_numeric_badge(image: &Rgb, roi: (usize, usize, usize, usize)) -> Option<(f64, f64, f32)> {
    let (rx0, ry0, rx1, ry1) = roi;
    if image.width < rx1 || image.height < ry1 || rx1 <= rx0 || ry1 <= ry0 {
        return None;
    }
    let w = rx1 - rx0;
    let h = ry1 - ry0;
    let mut best: Option<BadgeComponent> = None;
    for kind in 0..2 {
        let mut mask = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let (r, g, b) = image.get(rx0 + x, ry0 + y);
                let (r, g, b) = (r as i32, g as i32, b as i32);
                let on = if kind == 0 {
                    r > 150 && g < 110 && b < 110 && r - g > 80
                } else {
                    b > 140 && r < 90 && g < 110 && b - r > 90
                };
                mask[y * w + x] = on;
            }
        }
        let mut visited = vec![false; w * h];
        for start in 0..(w * h) {
            if !mask[start] || visited[start] {
                continue;
            }
            let mut stack = vec![start];
            visited[start] = true;
            let mut comp = BadgeComponent {
                area: 0,
                min_x: w,
                max_x: 0,
                min_y: h,
                max_y: 0,
                sum_x: 0.0,
                sum_y: 0.0,
            };
            while let Some(idx) = stack.pop() {
                let x = idx % w;
                let y = idx / w;
                comp.area += 1;
                comp.min_x = comp.min_x.min(x);
                comp.max_x = comp.max_x.max(x);
                comp.min_y = comp.min_y.min(y);
                comp.max_y = comp.max_y.max(y);
                comp.sum_x += (x + rx0) as f64;
                comp.sum_y += (y + ry0) as f64;
                if x > 0 {
                    let ni = idx - 1;
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        stack.push(ni);
                    }
                }
                if x + 1 < w {
                    let ni = idx + 1;
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        stack.push(ni);
                    }
                }
                if y > 0 {
                    let ni = idx - w;
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        stack.push(ni);
                    }
                }
                if y + 1 < h {
                    let ni = idx + w;
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        stack.push(ni);
                    }
                }
            }
            let cw = comp.max_x - comp.min_x + 1;
            let ch = comp.max_y - comp.min_y + 1;
            let aspect = cw as f32 / ch.max(1) as f32;
            if comp.area >= 70
                && (10..=22).contains(&cw)
                && (10..=22).contains(&ch)
                && (0.55..=1.8).contains(&aspect)
            {
                if best.as_ref().map_or(true, |b| comp.area > b.area) {
                    best = Some(comp);
                }
            }
        }
    }
    best.map(|c| {
        let cx = c.sum_x / c.area as f64;
        let cy = c.sum_y / c.area as f64;
        let cw = (c.max_x - c.min_x + 1) as f32;
        let ch = (c.max_y - c.min_y + 1) as f32;
        (cx, cy, (cw + ch) / 4.0)
    })
}

fn clean_digits(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '0'..='9' => out.push(ch),
            '０'..='９' => {
                if let Some(c) = char::from_u32('0' as u32 + (ch as u32 - '０' as u32)) {
                    out.push(c);
                }
            }
            _ => {}
        }
    }
    out
}

fn ocr_badge_count(image: &Rgb, cx: f64, cy: f64, radius: f32) -> Option<u32> {
    let x0 = (cx - radius as f64 - 1.0).floor().max(0.0) as usize;
    let y0 = (cy - radius as f64 - 1.0).floor().max(0.0) as usize;
    let x1 = ((cx + radius as f64 + 2.0).ceil() as usize).min(image.width);
    let y1 = ((cy + radius as f64 + 2.0).ceil() as usize).min(image.height);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let sub = image.crop(x0, y0, x1, y1);
    let inner_r = (radius - 0.2).max(1.0) as f64;
    for threshold in [150u8, 170, 130] {
        let mut mask = Rgb::new(sub.width, sub.height);
        for y in 0..sub.height {
            for x in 0..sub.width {
                let (r, g, b) = sub.get(x, y);
                let gx = (x0 + x) as f64;
                let gy = (y0 + y) as f64;
                let dx = gx - cx;
                let dy = gy - cy;
                let inside = dx * dx + dy * dy <= inner_r * inner_r;
                let v = if inside && r.min(g).min(b) > threshold {
                    255
                } else {
                    0
                };
                let idx = (y * sub.width + x) * 3;
                mask.data[idx] = v;
                mask.data[idx + 1] = v;
                mask.data[idx + 2] = v;
            }
        }
        let text = ocr::recognize_line(&mask).unwrap_or_default();
        let digits = clean_digits(&text);
        if !digits.is_empty() && digits.len() <= 3 {
            if let Ok(n) = digits.parse::<u32>() {
                return Some(n);
            }
        }
    }
    None
}

pub fn match_template_color_roi(
    image: &Rgb,
    roi: (usize, usize, usize, usize),
    templ: &Rgb,
) -> f32 {
    let (rx0, ry0, rx1, ry1) = roi;
    if image.width < rx1 || image.height < ry1 || rx1 <= rx0 || ry1 <= ry0 {
        return -1.0;
    }
    let sw = rx1 - rx0;
    let sh = ry1 - ry0;
    let tw = templ.width;
    let th = templ.height;
    if tw == 0 || th == 0 || sw < tw || sh < th {
        return -1.0;
    }
    let n = (tw * th) as f64;
    let mut t_sum = [0.0f64; 3];
    let mut t_sq = [0.0f64; 3];
    for py in 0..th {
        for px in 0..tw {
            let (r, g, b) = templ.get(px, py);
            let vals = [r as f64, g as f64, b as f64];
            for c in 0..3 {
                t_sum[c] += vals[c];
                t_sq[c] += vals[c] * vals[c];
            }
        }
    }
    let var_t: f64 = (0..3).map(|c| t_sq[c] - t_sum[c] * t_sum[c] / n).sum();
    if var_t <= 1e-9 {
        return -1.0;
    }
    let mut best = -1.0f32;
    for sy in 0..=(sh - th) {
        for sx in 0..=(sw - tw) {
            let mut i_sum = [0.0f64; 3];
            let mut i_sq = [0.0f64; 3];
            let mut dot = [0.0f64; 3];
            for py in 0..th {
                for px in 0..tw {
                    let (ir, ig, ib) = image.get(rx0 + sx + px, ry0 + sy + py);
                    let (tr, tg, tb) = templ.get(px, py);
                    let iv = [ir as f64, ig as f64, ib as f64];
                    let tv = [tr as f64, tg as f64, tb as f64];
                    for c in 0..3 {
                        i_sum[c] += iv[c];
                        i_sq[c] += iv[c] * iv[c];
                        dot[c] += iv[c] * tv[c];
                    }
                }
            }
            let mut num = 0.0f64;
            let mut var_i = 0.0f64;
            for c in 0..3 {
                num += dot[c] - t_sum[c] * i_sum[c] / n;
                var_i += i_sq[c] - i_sum[c] * i_sum[c] / n;
            }
            let corr = if var_i <= 1e-9 {
                0.0
            } else {
                (num / (var_t * var_i).sqrt()) as f32
            };
            if corr > best {
                best = corr;
            }
        }
    }
    best
}

fn is_play_badge(image: &Rgb, roi: (usize, usize, usize, usize)) -> bool {
    let t = templates();
    let a = match_template_color_roi(image, roi, &t.play_badge_orange);
    let b = match_template_color_roi(image, roi, &t.play_badge_cyan);
    a.max(b) > 0.45
}

fn is_limit_badge(image: &Rgb, roi: (usize, usize, usize, usize)) -> bool {
    let t = templates();
    match_template_color_roi(image, roi, &t.limit_badge_cyan) > 0.7
}

fn is_share_badge(image: &Rgb, roi: (usize, usize, usize, usize)) -> bool {
    let t = templates();
    let cyan = match_template_color_roi(image, roi, &t.share_badge_cyan);
    let orange = match_template_color_roi(image, roi, &t.share_badge_orange);
    cyan.max(orange) > 0.8
}

pub fn boost_reward_count(image: &Rgb, kind: BoostKind) -> BoostCount {
    let idx = match kind {
        BoostKind::Exp => 0,
        BoostKind::Money => 1,
    };
    if let Some((cx, cy, radius)) = find_numeric_badge(image, BOOST_BADGE_ROIS[idx]) {
        return match ocr_badge_count(image, cx, cy, radius) {
            Some(n) => BoostCount::Count(n),
            None => BoostCount::Unknown,
        };
    }
    if is_limit_badge(image, PLAY_BADGE_ROIS[idx]) {
        return BoostCount::Limited;
    }
    if is_share_badge(image, PLAY_BADGE_ROIS[idx]) {
        return BoostCount::Share;
    }
    if is_play_badge(image, PLAY_BADGE_ROIS[idx]) {
        return BoostCount::Zero;
    }
    BoostCount::Unknown
}

pub fn boost_timer_seconds(image: &Rgb, kind: BoostKind) -> Option<u64> {
    let crops = match kind {
        BoostKind::Exp => EXP_TIMER_CROPS,
        BoostKind::Money => MONEY_TIMER_CROPS,
    };
    let first = ocr_crop_box(image, crops[0]);
    if let Some(secs) = parse_timer_seconds(&first) {
        return Some(secs);
    }
    if !first.trim().is_empty() {
        let second = ocr_crop_box(image, crops[1]);
        if let Some(secs) = parse_timer_seconds(&second) {
            return Some(secs);
        }
    }
    None
}

pub fn is_boost_timer_blocked(seconds: Option<u64>) -> bool {
    matches!(seconds, Some(secs) if secs >= BOOST_TIMER_LIMIT_SECS)
}

pub fn format_timer_seconds(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

pub fn parse_timer_seconds(text: &str) -> Option<u64> {
    let mut norm = String::new();
    for ch in text.chars() {
        let mapped = match ch {
            '0'..='9' => Some(ch),
            '\u{ff10}'..='\u{ff19}' => {
                char::from_u32('0' as u32 + (ch as u32 - '\u{ff10}' as u32))
            }
            'O' | 'o' | 'D' | 'Q' => Some('0'),
            'I' | 'l' | 'i' | '|' | '!' => Some('1'),
            'S' | 's' => Some('5'),
            'B' => Some('8'),
            'Z' | 'z' => Some('2'),
            ':' | '\u{ff1a}' | ';' | '\u{ff1b}' | '.' | ',' | '\u{ff0c}' | '-' | '\u{2014}'
            | '_' | '+' | '=' | '~' | ' ' | '\t' | '\u{4e28}' | '\u{ff5c}' => Some(':'),
            _ => None,
        };
        match mapped {
            Some(c) => norm.push(c),
            None => return None,
        }
    }
    let norm = norm.trim_matches(':');
    if norm.is_empty() {
        return None;
    }
    let parts: Vec<&str> = norm.split(':').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || p.len() > 2 || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    match parts.len() {
        2 => {
            let minutes: u64 = parts[0].parse().ok()?;
            let seconds: u64 = parts[1].parse().ok()?;
            if minutes <= 59 && seconds <= 59 {
                Some(minutes * 60 + seconds)
            } else {
                None
            }
        }
        3 => {
            let hours: u64 = parts[0].parse().ok()?;
            let minutes: u64 = parts[1].parse().ok()?;
            let seconds: u64 = parts[2].parse().ok()?;
            if hours <= 99 && minutes <= 59 && seconds <= 59 {
                Some(hours * 3600 + minutes * 60 + seconds)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn ad_done_text(image: &Rgb) -> String {
    ocr::pill_text(image)
}

#[allow(dead_code)]
pub fn gray_pixel(rgb: (u8, u8, u8)) -> u8 {
    rgb_to_gray(rgb.0, rgb.1, rgb.2)
}

pub fn share_toast_text(image: &Rgb) -> String {
    if image.width < 430 || image.height < 335 {
        return String::new();
    }
    let crop = image.crop(60, 285, 430, 335);
    ocr::recognize_line(&crop).unwrap_or_default()
}

pub fn boost_limit_toast_text(image: &Rgb) -> String {
    share_toast_text(image)
}

pub fn is_boost_limit_toast(image: &Rgb) -> bool {
    let text = boost_limit_toast_text(image);
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    cleaned.contains("每天限") && (cleaned.contains("10") || cleaned.contains("次"))
}

pub fn parse_share_remaining(text: &str) -> Option<u32> {
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.contains("次数已用完") || cleaned.contains("已达上限") {
        return Some(0);
    }
    let idx = cleaned.find("剩余分享")?;
    let rest = &cleaned[idx + "剩余分享".len()..];
    let mut digits = String::new();
    for ch in rest.chars() {
        let mapped = match ch {
            '0'..='9' => Some(ch),
            '０'..='９' => {
                char::from_u32('0' as u32 + (ch as u32 - '０' as u32))
            }
            _ => None,
        };
        match mapped {
            Some(d) => digits.push(d),
            None => break,
        }
    }
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}
