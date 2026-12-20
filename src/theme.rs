// Copyright © 2026 鹤仙人
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;

use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "跟随系统",
            ThemeMode::Light => "浅色",
            ThemeMode::Dark => "深色",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }

    pub fn index(self) -> usize {
        match self {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        }
    }
}

pub fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

pub fn rgb(r: u8, g: u8, b: u8) -> u32 {
    argb(255, r, g, b)
}

pub fn lerp_color(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let ca = ((a >> shift) & 0xFF) as f32;
        let cb = ((b >> shift) & 0xFF) as f32;
        (ca + (cb - ca) * t).round().clamp(0.0, 255.0) as u32
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

pub fn alpha(color: u32, a: u8) -> u32 {
    (color & 0x00FF_FFFF) | ((a as u32) << 24)
}

pub fn color_to_colorref(color: u32) -> u32 {
    let r = (color >> 16) & 0xFF;
    let g = (color >> 8) & 0xFF;
    let b = color & 0xFF;
    (r << 0) | (g << 8) | (b << 16)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg_top: u32,
    pub bg_bottom: u32,
    pub glow1: u32,
    pub glow2: u32,
    pub glow3: u32,
    pub panel: u32,
    pub panel_alt: u32,
    pub panel_hover: u32,
    pub panel_selected: u32,
    pub panel_selected_border: u32,
    pub border: u32,
    pub border_strong: u32,
    pub text: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent: u32,
    pub accent2: u32,
    pub accent3: u32,
    pub accent_text: u32,
    pub green: u32,
    pub red: u32,
    pub amber: u32,
    pub blue: u32,
    pub violet: u32,
    pub teal: u32,
    pub control: u32,
    pub control_hover: u32,
    pub control_pressed: u32,
    pub control_border: u32,
    pub switch_off: u32,
    pub switch_knob: u32,
    pub log_bg: u32,
    pub scrollbar: u32,
    pub shadow: u32,
    pub caption_bg: u32,
    pub caption_text: u32,
    pub tab_active: u32,
    pub input_bg: u32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg_top: rgb(247, 243, 239),
            bg_bottom: rgb(238, 241, 252),
            glow1: argb(74, 255, 166, 148),
            glow2: argb(60, 166, 140, 255),
            glow3: argb(58, 122, 202, 255),
            panel: argb(188, 255, 255, 255),
            panel_alt: argb(128, 255, 255, 255),
            panel_hover: argb(226, 255, 255, 255),
            panel_selected: argb(34, 124, 108, 255),
            panel_selected_border: argb(132, 124, 108, 255),
            border: argb(26, 42, 32, 66),
            border_strong: argb(50, 42, 32, 66),
            text: rgb(38, 35, 46),
            text_secondary: rgb(103, 99, 116),
            text_muted: rgb(146, 142, 160),
            accent: rgb(124, 108, 255),
            accent2: rgb(244, 114, 182),
            accent3: rgb(255, 138, 101),
            accent_text: rgb(255, 255, 255),
            green: rgb(34, 197, 94),
            red: rgb(239, 68, 68),
            amber: rgb(245, 158, 11),
            blue: rgb(59, 130, 246),
            violet: rgb(139, 92, 246),
            teal: rgb(20, 184, 166),
            control: argb(184, 255, 255, 255),
            control_hover: argb(236, 255, 255, 255),
            control_pressed: rgb(255, 255, 255),
            control_border: argb(36, 42, 32, 66),
            switch_off: rgb(214, 211, 223),
            switch_knob: rgb(255, 255, 255),
            log_bg: argb(138, 255, 255, 255),
            scrollbar: argb(58, 90, 84, 108),
            shadow: argb(22, 38, 30, 58),
            caption_bg: rgb(245, 241, 236),
            caption_text: rgb(38, 35, 46),
            tab_active: argb(236, 255, 255, 255),
            input_bg: argb(112, 255, 255, 255),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg_top: rgb(18, 18, 26),
            bg_bottom: rgb(26, 27, 40),
            glow1: argb(74, 133, 92, 255),
            glow2: argb(52, 255, 93, 143),
            glow3: argb(42, 34, 211, 238),
            panel: argb(206, 30, 31, 43),
            panel_alt: argb(132, 38, 40, 56),
            panel_hover: argb(230, 42, 44, 61),
            panel_selected: argb(54, 139, 124, 255),
            panel_selected_border: argb(148, 139, 124, 255),
            border: argb(30, 255, 255, 255),
            border_strong: argb(58, 255, 255, 255),
            text: rgb(244, 242, 250),
            text_secondary: rgb(172, 169, 188),
            text_muted: rgb(120, 118, 138),
            accent: rgb(139, 124, 255),
            accent2: rgb(244, 114, 182),
            accent3: rgb(255, 154, 122),
            accent_text: rgb(255, 255, 255),
            green: rgb(52, 211, 153),
            red: rgb(248, 113, 113),
            amber: rgb(251, 191, 36),
            blue: rgb(96, 165, 250),
            violet: rgb(167, 139, 250),
            teal: rgb(45, 212, 191),
            control: argb(220, 42, 44, 58),
            control_hover: argb(245, 54, 57, 73),
            control_pressed: argb(255, 68, 72, 94),
            control_border: argb(44, 255, 255, 255),
            switch_off: rgb(60, 63, 83),
            switch_knob: rgb(248, 247, 252),
            log_bg: argb(153, 20, 21, 30),
            scrollbar: argb(88, 255, 255, 255),
            shadow: argb(92, 0, 0, 0),
            caption_bg: rgb(22, 22, 31),
            caption_text: rgb(244, 242, 250),
            tab_active: argb(245, 46, 48, 66),
            input_bg: argb(120, 20, 21, 30),
        }
    }

    pub fn lerp(a: &Palette, b: &Palette, t: f32) -> Palette {
        let t = t.clamp(0.0, 1.0);
        macro_rules! c {
            ($field:ident) => {
                lerp_color(a.$field, b.$field, t)
            };
        }
        Palette {
            dark: if t >= 0.5 { b.dark } else { a.dark },
            bg_top: c!(bg_top),
            bg_bottom: c!(bg_bottom),
            glow1: c!(glow1),
            glow2: c!(glow2),
            glow3: c!(glow3),
            panel: c!(panel),
            panel_alt: c!(panel_alt),
            panel_hover: c!(panel_hover),
            panel_selected: c!(panel_selected),
            panel_selected_border: c!(panel_selected_border),
            border: c!(border),
            border_strong: c!(border_strong),
            text: c!(text),
            text_secondary: c!(text_secondary),
            text_muted: c!(text_muted),
            accent: c!(accent),
            accent2: c!(accent2),
            accent3: c!(accent3),
            accent_text: c!(accent_text),
            green: c!(green),
            red: c!(red),
            amber: c!(amber),
            blue: c!(blue),
            violet: c!(violet),
            teal: c!(teal),
            control: c!(control),
            control_hover: c!(control_hover),
            control_pressed: c!(control_pressed),
            control_border: c!(control_border),
            switch_off: c!(switch_off),
            switch_knob: c!(switch_knob),
            log_bg: c!(log_bg),
            scrollbar: c!(scrollbar),
            shadow: c!(shadow),
            caption_bg: c!(caption_bg),
            caption_text: c!(caption_text),
            tab_active: c!(tab_active),
            input_bg: c!(input_bg),
        }
    }
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("SanguoAssistant").join("settings.txt")
}

pub fn load_mode() -> ThemeMode {
    let Ok(text) = fs::read_to_string(settings_path()) else {
        return ThemeMode::System;
    };
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "theme" {
                return ThemeMode::parse(value);
            }
        }
    }
    ThemeMode::System
}

pub fn save_mode(mode: ThemeMode) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, format!("theme={}\n", mode.as_str())).map_err(|e| e.to_string())
}

pub fn system_uses_dark() -> bool {
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value: Vec<u16> = "AppsUseLightTheme"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut data: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut ty: u32 = 0;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            &mut ty,
            &mut data as *mut u32 as *mut c_void,
            &mut size,
        )
    };
    if status == 0 {
        data == 0
    } else {
        false
    }
}

pub fn effective_dark(mode: ThemeMode, system_dark: bool) -> bool {
    match mode {
        ThemeMode::System => system_dark,
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    }
}

pub fn palette_for(dark: bool) -> Palette {
    if dark {
        Palette::dark()
    } else {
        Palette::light()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_mode_roundtrip() {
        assert_eq!(ThemeMode::parse("system"), ThemeMode::System);
        assert_eq!(ThemeMode::parse("LIGHT"), ThemeMode::Light);
        assert_eq!(ThemeMode::parse("dark"), ThemeMode::Dark);
        assert_eq!(ThemeMode::parse("what"), ThemeMode::System);
        assert_eq!(ThemeMode::Dark.as_str(), "dark");
    }

    #[test]
    fn palette_lerp_endpoints() {
        let a = Palette::light();
        let b = Palette::dark();
        assert_eq!(Palette::lerp(&a, &b, 0.0), a);
        assert_eq!(Palette::lerp(&a, &b, 1.0), b);
    }
}
