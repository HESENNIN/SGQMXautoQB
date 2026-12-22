// Copyright © 2026 鹤仙人
use std::path::PathBuf;

use sanguo_assistant::image::Rgb;
use sanguo_assistant::vision::{self, Role};

fn load(name: &str) -> Rgb {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    Rgb::load_png(&path).unwrap_or_else(|e| panic!("load {name}: {e}"))
}

fn copy_roi(dst: &mut Rgb, src: &Rgb, x0: usize, y0: usize, x1: usize, y1: usize) {
    for y in y0..y1 {
        for x in x0..x1 {
            let si = (y * src.width + x) * 3;
            let di = (y * dst.width + x) * 3;
            dst.data[di..di + 3].copy_from_slice(&src.data[si..si + 3]);
        }
    }
}

fn fill_roi(dst: &mut Rgb, x0: usize, y0: usize, x1: usize, y1: usize, rgb: (u8, u8, u8)) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * dst.width + x) * 3;
            dst.data[i] = rgb.0;
            dst.data[i + 1] = rgb.1;
            dst.data[i + 2] = rgb.2;
        }
    }
}

#[test]
fn role_detection() {
    assert_eq!(vision::classify_role(&load("main_big.png")), Role::Big);
    assert_eq!(vision::classify_role(&load("main_big_live.png")), Role::Big);
    assert_eq!(vision::classify_role(&load("main_small.png")), Role::Small);
    assert_eq!(vision::classify_role(&load("main_small_tan.png")), Role::Small);
    // 活动期间大号角标会变成红色信封样式，仍须判为大号。
    assert_eq!(
        vision::classify_role(&load("main_big_event_badge.png")),
        Role::Big
    );
}

#[test]
fn main_screen() {
    assert!(vision::is_main_screen(&load("main_small.png")));
    assert!(vision::is_main_screen(&load("main_big.png")));
    assert!(vision::is_main_screen(&load("main_small_victory.png")));
    assert!(!vision::is_main_screen(&load("chest_page_small.png")));
    assert!(!vision::is_main_screen(&load("ad_countdown_small.png")));
    assert!(!vision::is_main_screen(&load("ad_done_a.png")));
}

#[test]
fn threefold_button() {
    assert!(vision::has_3x_button(&load("chest_page_small.png")));
    assert!(vision::has_3x_button(&load("chest_page_small2.png")));
    assert!(vision::has_3x_button(&load("chest_page_video.png")));
    assert!(vision::has_3x_button(&load("chest_page_share.png")));
    assert!(vision::has_3x_button(&load("chest_page_blue.png")));
    assert!(!vision::has_3x_button(&load("main_small.png")));
    assert!(!vision::has_3x_button(&load("ad_countdown_small.png")));
    assert!(!vision::has_3x_button(&load("ad_done_a.png")));
    assert!(!vision::has_3x_button(&load("ad_colorful_green.png")));
}

#[test]
fn threefold_variant() {
    assert_eq!(vision::button_3x_variant(&load("chest_page_small.png")), Some("video"));
    assert_eq!(vision::button_3x_variant(&load("chest_page_small2.png")), Some("video"));
    assert_eq!(vision::button_3x_variant(&load("chest_page_video.png")), Some("video"));
    assert_eq!(vision::button_3x_variant(&load("chest_page_share.png")), Some("share"));
    assert_eq!(vision::button_3x_variant(&load("chest_page_blue.png")), Some("video"));
    assert_eq!(vision::button_3x_variant(&load("main_small.png")), None);
    assert_eq!(vision::button_3x_variant(&load("ad_done_a.png")), None);
}

#[test]
fn ad_done() {
    for name in [
        "ad_done_a.png",
        "ad_done_b.png",
        "ad_done_c_clock.png",
        "ad_done_orange.png",
        "ad_done_scaled.png",
        "ad_done_snowy.png",
        "ad_done_grassy.png",
        "ad_done_small_font.png",
        "ad_done_faint_snow.png",
    ] {
        let img = load(name);
        let text = vision::ad_done_text(&img);
        assert!(vision::is_ad_done(&img), "{name} should be ad_done, text={text:?}");
    }
    for name in [
        "ad_countdown_snow.png",
        "ad_snow_bright.png",
        "ad_bright_white.png",
        "ad_countdown_small.png",
        "ad_countdown_bright.png",
        "main_small.png",
        "main_big.png",
        "chest_page_small.png",
    ] {
        let img = load(name);
        let text = vision::ad_done_text(&img);
        assert!(!vision::is_ad_done(&img), "{name} should not be ad_done, text={text:?}");
    }
}

#[test]
fn ad_playing() {
    assert!(vision::is_ad_playing(&load("ad_countdown_small.png")));
    assert!(vision::is_ad_playing(&load("ad_done_a.png")));
    assert!(!vision::is_ad_playing(&load("main_small.png")));
    assert!(!vision::is_ad_playing(&load("chest_page_small.png")));
}

#[test]
fn intel_badge() {
    assert!(vision::has_intel_badge(&load("main_big.png")));
    assert!(!vision::has_intel_badge(&load("main_small.png")));
    assert!(!vision::has_intel_badge(&load("chest_page_small.png")));
    assert!(!vision::has_intel_badge(&load("ad_done_a.png")));
    assert!(!vision::has_intel_badge(&load("intel_false_transition.png")));

    let mut dimmed_big = load("main_big.png");
    for px in dimmed_big.data.iter_mut() {
        *px = (*px as f64 * 0.2) as u8;
    }
    assert!(vision::has_intel_badge(&dimmed_big));

    let big = load("main_big.png");
    let mut synthetic_small = load("main_small.png");
    copy_roi(&mut synthetic_small, &big, 332, 784, 358, 806);
    assert!(vision::has_intel_badge(&synthetic_small));
    assert!(vision::is_main_screen(&synthetic_small));
    let real = load("main_small_intel_real.png");
    assert!(vision::has_intel_badge(&real));
    assert_eq!(vision::classify_role(&real), Role::Small);

    let mut red_ad = load("main_small.png");
    fill_roi(&mut red_ad, 326, 778, 360, 812, (255, 0, 0));
    assert!(!vision::has_intel_badge(&red_ad));
}

#[test]
fn ad_abort_dialog() {
    let dialog = load("ad_abort_dialog.png");
    assert!(vision::is_ad_abort_dialog(&dialog));
    assert!(!vision::is_ad_done(&dialog));
    for name in [
        "main_small.png",
        "main_big.png",
        "chest_page_small.png",
        "ad_done_a.png",
        "ad_done_scaled.png",
        "ad_countdown_small.png",
        "ad_countdown_bright.png",
        "ad_bright_white.png",
        "ad_snow_bright.png",
        "intel_reward_popup.png",
    ] {
        let img = load(name);
        assert!(!vision::is_ad_abort_dialog(&img), "{name} should not match abort dialog");
    }
}

#[test]
fn intel_reward_popup() {
    let popup = load("intel_reward_popup.png");
    assert!(vision::is_intel_reward_popup(&popup));
    assert!(!vision::is_main_screen(&popup));
    assert!(!vision::has_3x_button(&popup));
    assert!(!vision::is_ad_done(&popup));
    for name in [
        "main_small.png",
        "main_big.png",
        "main_small_intel_real.png",
        "chest_page_small.png",
        "ad_done_a.png",
        "ad_countdown_small.png",
        "ad_colorful_green.png",
        "intel_false_transition.png",
    ] {
        let img = load(name);
        let score = vision::intel_popup_score(&img);
        assert!(
            !vision::is_intel_reward_popup(&img),
            "{name} should not match intel popup, score={score}"
        );
    }
}

#[test]
fn chest_available() {
    assert!(vision::has_chest(&load("main_small.png")));
    assert!(vision::has_chest(&load("main_big.png")));
    assert!(!vision::has_chest(&load("ad_done_a.png")));
}

#[test]
fn point_mapping() {
    assert_eq!(vision::map_canonical_point(vision::CHEST_POINT, 488, 910, 44), (30, 396));
    assert_eq!(
        vision::map_canonical_point(vision::CLAIM_3X_POINT, 488, 910, 44),
        (244, 631)
    );
    assert_eq!(
        vision::map_canonical_point(vision::AD_CLOSE_POINT, 488, 910, 44),
        (460, 68)
    );
    assert_eq!(vision::map_canonical_point(vision::CHEST_POINT, 469, 878, 44), (29, 383));
    assert_eq!(
        vision::map_canonical_point(vision::AD_ABORT_CONTINUE_POINT, 488, 910, 44),
        (320, 521)
    );
}

#[test]
fn scaled_window_canonicalization() {
    for name in [
        "main_small.png",
        "chest_page_small.png",
        "chest_page_share.png",
        "ad_done_c_clock.png",
        "intel_reward_popup.png",
        "main_small_intel_real.png",
    ] {
        let content = load(name);
        let scaled = content.resize_bilinear(610, 1082);
        let mut canvas = Rgb::new(610, 44 + 1082);
        for px in canvas.data.iter_mut() {
            *px = 255;
        }
        let top = 44 * 610 * 3;
        canvas.data[top..top + scaled.data.len()].copy_from_slice(&scaled.data);
        let canonical = vision::canonicalize(&canvas, 44).unwrap();
        assert_eq!((canonical.width, canonical.height), (488, 866));
        match name {
            "main_small.png" => {
                assert!(vision::is_main_screen(&canonical));
                assert_eq!(vision::classify_role(&canonical), Role::Small);
            }
            "chest_page_small.png" => {
                assert!(vision::has_3x_button(&canonical));
                assert_eq!(vision::button_3x_variant(&canonical), Some("video"));
            }
            "chest_page_share.png" => {
                assert!(vision::has_3x_button(&canonical));
                assert_eq!(vision::button_3x_variant(&canonical), Some("share"));
            }
            "intel_reward_popup.png" => {
                assert!(vision::is_intel_reward_popup(&canonical));
            }
            "main_small_intel_real.png" => {
                assert!(vision::is_main_screen(&canonical));
                assert!(vision::has_intel_badge(&canonical));
            }
            _ => {
                assert!(vision::is_ad_done(&canonical));
            }
        }
    }
}

#[test]
fn timer_text_parsing() {
    assert_eq!(vision::parse_timer_seconds("1:02:51"), Some(3771));
    assert_eq!(vision::parse_timer_seconds("2:04+19"), Some(7459));
    assert_eq!(vision::parse_timer_seconds("2-29:12"), Some(8952));
    assert_eq!(vision::parse_timer_seconds("27:54"), Some(1674));
    assert_eq!(vision::parse_timer_seconds("2:59:59"), Some(10799));
    assert_eq!(vision::parse_timer_seconds("3:00:00"), Some(10800));
    assert_eq!(vision::parse_timer_seconds("3：00：00"), Some(10800));
    assert_eq!(vision::parse_timer_seconds("2:23017"), None);
    assert_eq!(vision::parse_timer_seconds("M"), None);
    assert_eq!(vision::parse_timer_seconds("N1:1"), None);
    assert_eq!(vision::parse_timer_seconds(""), None);
    assert!(!vision::is_boost_timer_blocked(None));
    assert!(!vision::is_boost_timer_blocked(Some(10799)));
    assert!(vision::is_boost_timer_blocked(Some(10800)));
    assert_eq!(vision::format_timer_seconds(3771), "1:02:51");
    assert_eq!(vision::format_timer_seconds(1674), "27:54");
}

#[test]
fn boost_timer_ocr() {
    use vision::BoostKind::{Exp, Money};
    let cases: [(&str, Option<u64>, Option<u64>); 7] = [
        ("main_small.png", Some(8952), Some(10745)),
        ("main_big.png", Some(1561), Some(2475)),
        ("main_big_live.png", None, Some(7459)),
        ("main_small_tan.png", None, Some(1009)),
        ("main_small_victory.png", Some(8597), Some(10390)),
        ("main_small_intel_real.png", Some(6151), Some(7942)),
        ("main_small_boost_blue.png", Some(4766), Some(3269)),
    ];
    for (name, exp, money) in cases {
        let img = load(name);
        assert_eq!(vision::boost_timer_seconds(&img, Exp), exp, "{name} exp timer");
        assert_eq!(vision::boost_timer_seconds(&img, Money), money, "{name} money timer");
    }
}

#[test]
fn share_toast() {
    let img = load("share_success_toast.png");
    let text = vision::share_toast_text(&img);
    assert!(text.contains("分享成功"), "toast text={text:?}");
    assert_eq!(vision::parse_share_remaining(&text), Some(1));
    assert_eq!(vision::parse_share_remaining("分享成功，今日剩余分享0次"), Some(0));
    assert_eq!(vision::parse_share_remaining("分享成功，今日剩余分享12次"), Some(12));
    assert_eq!(vision::parse_share_remaining("今日分享次数已用完"), Some(0));
    assert_eq!(vision::parse_share_remaining("分享成功"), None);
}

#[test]
fn boost_limit_toast() {
    let toast = load("main_small_limit_toast.png");
    println!("toast text: {:?}", vision::boost_limit_toast_text(&toast));
    assert!(vision::is_boost_limit_toast(&toast));
    for name in ["main_small.png", "main_small_boost_blue.png", "main_small_blue_badges.png"] {
        assert!(!vision::is_boost_limit_toast(&load(name)), "{name}");
    }
}

#[test]
fn boost_reward_counts() {
    use vision::{BoostCount, BoostKind};
    let cases: [(&str, BoostCount, BoostCount); 8] = [
        ("main_small.png", BoostCount::Zero, BoostCount::Count(99)),
        ("main_big.png", BoostCount::Zero, BoostCount::Count(65)),
        ("main_big_live.png", BoostCount::Zero, BoostCount::Count(91)),
        ("main_small_tan.png", BoostCount::Zero, BoostCount::Count(3)),
        ("main_small_victory.png", BoostCount::Count(10), BoostCount::Count(99)),
        ("main_small_intel_real.png", BoostCount::Count(47), BoostCount::Count(99)),
        ("main_small_boost_blue.png", BoostCount::Zero, BoostCount::Zero),
        ("main_small_blue_badges.png", BoostCount::Count(10), BoostCount::Count(2)),
    ];
    for (name, exp, money) in cases {
        let img = load(name);
        assert_eq!(vision::boost_reward_count(&img, BoostKind::Exp), exp, "{name} exp count");
        assert_eq!(vision::boost_reward_count(&img, BoostKind::Money), money, "{name} money count");
    }
}

#[test]
fn boost_badge_variants() {
    use vision::{BoostCount, BoostKind};
    // 亮态摄像头/数字徽章不得被误判为禁止或分享图标。
    for name in [
        "main_small.png",
        "main_small_boost_blue.png",
        "main_small_blue_badges.png",
        "main_small_victory.png",
        "main_small_tan.png",
    ] {
        let img = load(name);
        assert_ne!(
            vision::boost_reward_count(&img, BoostKind::Exp),
            BoostCount::Limited,
            "{name} exp false limit"
        );
        assert_ne!(
            vision::boost_reward_count(&img, BoostKind::Exp),
            BoostCount::Share,
            "{name} exp false share"
        );
    }
    let limit = load("main_small_limit_badge.png");
    assert_eq!(
        vision::boost_reward_count(&limit, BoostKind::Exp),
        BoostCount::Limited,
        "limit fixture exp"
    );
    assert_eq!(
        vision::boost_reward_count(&limit, BoostKind::Money),
        BoostCount::Count(4),
        "limit fixture money"
    );
    let share = load("main_small_share_badge.png");
    assert_eq!(
        vision::boost_reward_count(&share, BoostKind::Exp),
        BoostCount::Share,
        "share fixture exp"
    );
    assert_eq!(
        vision::boost_reward_count(&share, BoostKind::Money),
        BoostCount::Share,
        "share fixture money"
    );
    let tan_share = load("main_tan_share_badge.png");
    assert_eq!(
        vision::boost_reward_count(&tan_share, BoostKind::Exp),
        BoostCount::Share,
        "tan share fixture exp"
    );
    assert_eq!(
        vision::boost_reward_count(&tan_share, BoostKind::Money),
        BoostCount::Share,
        "tan share fixture money"
    );
}

