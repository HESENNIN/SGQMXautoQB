// Copyright © 2026 鹤仙人
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::vision::{self, Role};
use crate::win::{self, GameWindow};

#[derive(Clone, Debug)]
pub struct WindowStatus {
    pub window: GameWindow,
    pub auto_role: Role,
    pub effective_role: Role,
    pub role_source: String,
    pub on_main_screen: bool,
    pub error: String,
}

pub fn scan_windows(
    overrides: &HashMap<isize, Role>,
    role_cache: &mut HashMap<isize, Role>,
) -> Vec<WindowStatus> {
    let mut results = Vec::new();
    for window in win::find_game_windows() {
        let mut auto_role = Role::Unknown;
        let mut on_main = false;
        let mut error = String::new();
        if !window.minimized {
            match vision::capture_canonical(window.hwnd) {
                Ok(image) => {
                    on_main = vision::is_main_screen(&image);
                    if on_main {
                        auto_role = vision::classify_role(&image);
                        role_cache.insert(window.hwnd, auto_role);
                    }
                }
                Err(err) => error = err,
            }
        }
        if auto_role == Role::Unknown {
            if let Some(&cached) = role_cache.get(&window.hwnd) {
                auto_role = cached;
            }
        }
        let override_role = overrides.get(&window.hwnd).copied();
        let (effective_role, role_source) = match override_role {
            Some(role @ (Role::Big | Role::Small)) => (role, "手动".to_string()),
            _ => (auto_role, "自动".to_string()),
        };
        results.push(WindowStatus {
            window,
            auto_role,
            effective_role,
            role_source,
            on_main_screen: on_main,
            error,
        });
    }
    results
}

fn roles_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("SanguoAssistant").join("roles.txt")
}

pub fn load_role_cache() -> HashMap<isize, Role> {
    let mut cache = HashMap::new();
    let Ok(text) = fs::read_to_string(roles_path()) else {
        return cache;
    };
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Ok(hwnd) = key.trim().parse::<isize>() else {
            continue;
        };
        match value.trim() {
            "大号" => {
                cache.insert(hwnd, Role::Big);
            }
            "小号" => {
                cache.insert(hwnd, Role::Small);
            }
            _ => {}
        }
    }
    cache
}

pub fn save_role_cache(cache: &HashMap<isize, Role>) -> Result<(), String> {
    let path = roles_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut entries: Vec<(isize, Role)> = cache
        .iter()
        .filter(|(_, role)| matches!(role, Role::Big | Role::Small))
        .map(|(hwnd, role)| (*hwnd, *role))
        .collect();
    entries.sort_by_key(|(hwnd, _)| *hwnd);
    let mut text = String::new();
    for (hwnd, role) in entries {
        text.push_str(&format!("{}={}
", hwnd, role.label()));
    }
    fs::write(path, text).map_err(|e| e.to_string())
}
