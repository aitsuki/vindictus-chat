use crate::{
    diagnostics::{directory, log},
    filter::{Filter, Replacements},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io::ErrorKind};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const SETTINGS_FILE: &str = "settings-v2.json";

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub key: u16,
    pub modifiers: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub primary: String,
    pub backup: String,
    pub replacements: Replacements,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            primary: "Ins".into(),
            backup: "Ctrl+Alt+I".into(),
            replacements: Replacements::new(),
        }
    }
}

impl Config {
    pub fn load(filter: &Filter) -> Self {
        let Some(dir) = directory() else {
            return Self::default();
        };
        let mut cfg: Self = match fs::read(dir.join(SETTINGS_FILE)) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(config) => config,
                Err(_) => {
                    log("settings: invalid JSON; using defaults");
                    return Self::default();
                }
            },
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    log(format_args!(
                        "settings: read failed: {:?}",
                        error.raw_os_error()
                    ));
                }
                return Self::default();
            }
        };
        if cfg.hotkeys().is_err() {
            log("settings: ignoring invalid shortcuts");
            cfg.primary = Self::default().primary;
            cfg.backup = Self::default().backup;
        }
        if !cfg.replacements.is_empty() {
            let keys: HashSet<_> = filter
                .catalogue
                .iter()
                .map(|word| word.key.as_str())
                .collect();
            cfg.replacements.retain(|word, value| {
                keys.contains(word.as_str()) && filter.replacement_allowed(value)
            });
        }
        cfg
    }

    pub fn save(&self) -> Result<()> {
        let dir = directory().context("找不到本地设置目录")?;
        fs::create_dir_all(&dir).context("无法创建本地设置目录")?;
        let stage = dir.join(SETTINGS_FILE).with_extension("json.tmp");
        fs::write(&stage, serde_json::to_vec_pretty(self)?).context("无法写入设置")?;
        fs::rename(stage, dir.join(SETTINGS_FILE)).context("无法保存设置")?;
        Ok(())
    }

    pub fn hotkeys(&self) -> Result<[Option<Hotkey>; 2]> {
        let primary = parse_hotkey(&self.primary).context("主快捷键格式无效")?;
        let backup = (!self.backup.trim().is_empty())
            .then(|| parse_hotkey(&self.backup))
            .transpose()
            .context("备用快捷键格式无效")?;
        ensure!(Some(primary) != backup, "主快捷键与备用快捷键不能相同");
        Ok([Some(primary), backup])
    }
}

pub fn parse_hotkey(text: &str) -> Result<Hotkey> {
    let text = text.to_ascii_uppercase();
    let parts: Vec<_> = text.split('+').map(str::trim).collect();
    let (&key, mods) = parts.split_last().context("没有快捷键")?;
    let mut modifiers = 0;
    for &part in mods {
        let flag = match part {
            "CTRL" | "CONTROL" => MOD_CONTROL,
            "ALT" => MOD_ALT,
            "SHIFT" => MOD_SHIFT,
            "WIN" | "WINDOWS" => MOD_WIN,
            _ => anyhow::bail!("未知修饰键"),
        };
        ensure!(modifiers & flag == 0, "修饰键重复");
        modifiers |= flag;
    }
    let key = match key {
        "INS" | "INSERT" => VK_INSERT,
        "HOME" => VK_HOME,
        "END" => VK_END,
        "PGUP" | "PAGEUP" => VK_PRIOR,
        "PGDN" | "PAGEDOWN" => VK_NEXT,
        "DEL" | "DELETE" => VK_DELETE,
        "SPACE" if modifiers != 0 => VK_SPACE,
        _ if key.as_bytes().len() == 1
            && key.as_bytes()[0].is_ascii_alphanumeric()
            && modifiers != 0 =>
        {
            u16::from(key.as_bytes()[0])
        }
        _ => {
            let number = key
                .strip_prefix('F')
                .and_then(|f| f.parse::<u16>().ok())
                .filter(|n| (1..=11).contains(n) || (13..=24).contains(n))
                .context("不支持的按键")?;
            VK_F1 + number - 1
        }
    };
    Ok(Hotkey { key, modifiers })
}
