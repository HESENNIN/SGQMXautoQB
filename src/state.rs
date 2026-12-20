// Copyright © 2026 鹤仙人
use std::fs;
use std::path::PathBuf;

use crate::logging;

pub const DAILY_TOTAL_LIMIT: u32 = 60;
pub const DAILY_BOOST_LIMIT: u32 = 10;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum AdSource {
    Chest,
    Exp,
    Money,
}

impl AdSource {
    pub fn label(self) -> &'static str {
        match self {
            AdSource::Chest => "开宝箱",
            AdSource::Exp => "3倍经验",
            AdSource::Money => "3倍金钱",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DailyState {
    pub date: String,
    pub total_ads: u32,
    pub exp_ads: u32,
    pub money_ads: u32,
}

impl DailyState {
    pub fn new(date: &str) -> Self {
        Self {
            date: date.to_string(),
            total_ads: 0,
            exp_ads: 0,
            money_ads: 0,
        }
    }

    pub fn today() -> String {
        let t = logging::now();
        format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay)
    }

    pub fn load_today() -> Self {
        let today = Self::today();
        let path = state_path();
        match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text, &today),
            Err(_) => Self::new(&today),
        }
    }

    pub fn ensure_today(&mut self) {
        let today = Self::today();
        if self.date != today {
            *self = Self::new(&today);
        }
    }

    pub fn ad_count(&self, source: AdSource) -> u32 {
        match source {
            AdSource::Chest => self.total_ads,
            AdSource::Exp => self.exp_ads,
            AdSource::Money => self.money_ads,
        }
    }

    pub fn boost_limit_reached(&self, source: AdSource) -> bool {
        matches!(source, AdSource::Exp | AdSource::Money)
            && self.ad_count(source) >= DAILY_BOOST_LIMIT
    }

    pub fn total_limit_reached(&self) -> bool {
        self.total_ads >= DAILY_TOTAL_LIMIT
    }

    pub fn record_ad(&mut self, source: AdSource) {
        self.ensure_today();
        self.total_ads = self.total_ads.saturating_add(1);
        match source {
            AdSource::Chest => {}
            AdSource::Exp => self.exp_ads = self.exp_ads.saturating_add(1),
            AdSource::Money => self.money_ads = self.money_ads.saturating_add(1),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = state_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建状态目录失败：{e}"))?;
        }
        fs::write(&path, self.serialize()).map_err(|e| format!("写入状态文件失败：{e}"))
    }

    pub fn serialize(&self) -> String {
        format!(
            "date={}\ntotal_ads={}\nexp_ads={}\nmoney_ads={}\n",
            self.date, self.total_ads, self.exp_ads, self.money_ads
        )
    }

    pub fn parse(text: &str, today: &str) -> Self {
        let mut date: Option<String> = None;
        let mut total_ads = 0u32;
        let mut exp_ads = 0u32;
        let mut money_ads = 0u32;
        for line in text.lines() {
            let line = line.trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "date" => date = Some(value.to_string()),
                "total_ads" => total_ads = value.parse().unwrap_or(0),
                "exp_ads" => exp_ads = value.parse().unwrap_or(0),
                "money_ads" => money_ads = value.parse().unwrap_or(0),
                _ => {}
            }
        }
        if date.as_deref() != Some(today) {
            return Self::new(today);
        }
        Self {
            date: today.to_string(),
            total_ads,
            exp_ads,
            money_ads,
        }
    }
}

fn state_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("SanguoAssistant").join("state.txt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_daily_reset() {
        let state = DailyState {
            date: "20261219".into(),
            total_ads: 5,
            exp_ads: 2,
            money_ads: 1,
        };
        let text = state.serialize();
        assert_eq!(DailyState::parse(&text, "20261219"), state);
        assert_eq!(
            DailyState::parse(&text, "20261220"),
            DailyState::new("20261220")
        );
    }

    #[test]
    fn record_and_limits() {
        let mut state = DailyState::new("20261219");
        state.record_ad(AdSource::Chest);
        state.record_ad(AdSource::Exp);
        state.record_ad(AdSource::Money);
        assert_eq!(state.total_ads, 3);
        assert_eq!(state.exp_ads, 1);
        assert_eq!(state.money_ads, 1);
        state.exp_ads = DAILY_BOOST_LIMIT;
        assert!(state.boost_limit_reached(AdSource::Exp));
        assert!(!state.boost_limit_reached(AdSource::Money));
        assert!(!state.total_limit_reached());
        state.total_ads = DAILY_TOTAL_LIMIT;
        assert!(state.total_limit_reached());
    }
}
