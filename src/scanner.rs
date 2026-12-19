use std::collections::HashMap;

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
