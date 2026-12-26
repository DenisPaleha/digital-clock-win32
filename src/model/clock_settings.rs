use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct ClockSettings {
    pub pos_x: i32,
    pub pos_y: i32,
    pub color_hex: u32,
    pub clock_height_dp: f32,
    pub clock_reveal_delay_min: i32,   // Через сколько минут бездействия проявить часы (1..30)
    pub screen_dim_delay_min: i32,     // Через сколько минут после часов начать затемнение экрана
    pub fade_duration_sec: i32,        // Длительность плавного затухания (0..50 сек)
    pub is_position_locked: bool,      // Заблокировать перетаскивание
    pub is_pixel_shift_enabled: bool,  // Защита от выгорания (сдвиг пикселей после затухания)
    pub is_auto_start_enabled: bool,   // Автозапуск вместе с Windows
}

impl Default for ClockSettings {
    fn default() -> Self {
        Self {
            pos_x: 120,
            pos_y: 120,
            color_hex: 0xFF8CE63C,
            clock_height_dp: 110.0,
            clock_reveal_delay_min: 5,
            screen_dim_delay_min: 30,
            fade_duration_sec: 15,
            is_position_locked: false,
            is_pixel_shift_enabled: true,
            is_auto_start_enabled: false,
        }
    }
}

/// Дискретные значения задержек (в минутах). 0 означает OFF.
pub const DELAY_STEPS_MIN: [i32; 12] = [1, 3, 5, 10, 15, 20, 25, 30, 40, 50, 60, 0];

/// Находит индекс в DELAY_STEPS_MIN, ближайший к заданному числу минут (0 -> индекс OFF).
pub fn delay_min_to_index(min: i32) -> i32 {
    if min <= 0 {
        return (DELAY_STEPS_MIN.len() - 1) as i32; // OFF
    }
    let mut best_idx = 0usize;
    let mut best_diff = i32::MAX;
    for (i, &val) in DELAY_STEPS_MIN.iter().enumerate() {
        if val == 0 {
            continue;
        }
        let diff = (val - min).abs();
        if diff < best_diff {
            best_diff = diff;
            best_idx = i;
        }
    }
    best_idx as i32
}

/// Возвращает минуты по индексу ползунка (0..=11). 0 означает OFF.
pub fn index_to_delay_min(idx: i32) -> i32 {
    let clamped = idx.clamp(0, (DELAY_STEPS_MIN.len() - 1) as i32) as usize;
    DELAY_STEPS_MIN[clamped]
}

impl ClockSettings {
    /// Возвращает RGB-компоненты цвета (r, g, b)
    pub fn rgb(&self) -> (u8, u8, u8) {
        let r = ((self.color_hex >> 16) & 0xFF) as u8;
        let g = ((self.color_hex >> 8) & 0xFF) as u8;
        let b = (self.color_hex & 0xFF) as u8;
        (r, g, b)
    }

    fn config_dir() -> Option<PathBuf> {
        // На Windows это C:\Users\<Имя>\.digital-clock-widget
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))?;
        Some(PathBuf::from(home).join(".digital-clock-widget"))
    }

    fn config_file() -> Option<PathBuf> {
        Some(Self::config_dir()?.join("settings.properties"))
    }

    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(path) = Self::config_file() else {
            return settings;
        };
        let Ok(content) = fs::read_to_string(path) else {
            return settings;
        };

        let mut props = HashMap::new();
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                props.insert(key.trim().to_string(), value.trim().to_string());
            }
        }

        if let Some(v) = props.get("posX").and_then(|s| s.parse::<f32>().ok()) {
            settings.pos_x = v as i32;
        }
        if let Some(v) = props.get("posY").and_then(|s| s.parse::<f32>().ok()) {
            settings.pos_y = v as i32;
        }
        // В Java colorHex сохраняется как signed 32-bit int (например, -7543236)
        if let Some(v) = props.get("colorHex").and_then(|s| s.parse::<i32>().ok()) {
            settings.color_hex = v as u32;
        }
        if let Some(v) = props.get("clockHeightDp").and_then(|s| s.parse::<f32>().ok()) {
            settings.clock_height_dp = v;
        }
        if let Some(v) = props.get("clockRevealDelayMin").and_then(|s| s.parse::<i32>().ok()) {
            settings.clock_reveal_delay_min = index_to_delay_min(delay_min_to_index(v));
        }
        if let Some(v) = props.get("screenDimDelayMin").and_then(|s| s.parse::<i32>().ok()) {
            settings.screen_dim_delay_min = index_to_delay_min(delay_min_to_index(v));
        }
        if let Some(v) = props.get("fadeDurationSec").and_then(|s| s.parse::<i32>().ok()) {
            settings.fade_duration_sec = v;
        }
        if let Some(v) = props.get("isPositionLocked").and_then(|s| s.parse::<bool>().ok()) {
            settings.is_position_locked = v;
        }
        if let Some(v) = props.get("isPixelShiftEnabled").and_then(|s| s.parse::<bool>().ok()) {
            settings.is_pixel_shift_enabled = v;
        }
        if let Some(v) = props.get("isAutoStartEnabled").and_then(|s| s.parse::<bool>().ok()) {
            settings.is_auto_start_enabled = v;
        }

        settings
    }

    pub fn save(&self) {
        let (Some(dir), Some(file)) = (Self::config_dir(), Self::config_file()) else {
            return;
        };
        if !dir.exists() {
            let _ = fs::create_dir_all(&dir);
        }

        let content = format!(
            "# Digital Clock Widget Settings\n\
             posX={}\n\
             posY={}\n\
             colorHex={}\n\
             clockHeightDp={}\n\
             clockRevealDelayMin={}\n\
             screenDimDelayMin={}\n\
             fadeDurationSec={}\n\
             isPositionLocked={}\n\
             isPixelShiftEnabled={}\n\
             isAutoStartEnabled={}\n",
            self.pos_x,
            self.pos_y,
            self.color_hex as i32,
            self.clock_height_dp,
            self.clock_reveal_delay_min,
            self.screen_dim_delay_min,
            self.fade_duration_sec,
            self.is_position_locked,
            self.is_pixel_shift_enabled,
            self.is_auto_start_enabled,
        );

        let _ = fs::write(file, content);
    }
}
