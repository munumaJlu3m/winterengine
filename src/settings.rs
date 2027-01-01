use crate::entities::{FilterMode, TimeOfDay};
use std::fs;
use std::path::Path;

pub const SETTINGS_PATH: &str = "settings.cfg";

#[derive(Clone, Debug)]
pub struct GraphicsSettings {
    pub time_of_day: TimeOfDay,
    pub filter_mode: FilterMode,
    pub shadow_quality: u8, // 0 off, 1 medium, 2 high, 3 ultra
    pub draw_distance: f32, // 60..360m
    pub bloom_strength: f32,// 0..1
    pub exposure: f32,      // 0.5..2.0
    pub contrast: f32,      // 0.7..1.5
    pub saturation: f32,    // 0..1.6
    pub fog_density: f32,   // 0..0.025
    pub vignette: f32,      // 0..0.6
    pub fov_deg: f32,       // 55..105
    pub mouse_sens: f32,    // 0.2..3.0
    pub snow_enabled: bool,
    pub auto_cycle: bool,
    pub vsync: bool,
    pub show_fps: bool,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            time_of_day: TimeOfDay::Dusk,
            filter_mode: FilterMode::Cinematic,
            shadow_quality: 2,
            draw_distance: 300.0,
            bloom_strength: 0.24,
            exposure: 1.14,
            contrast: 1.06,
            saturation: 1.02,
            fog_density: 0.0038,
            vignette: 0.18,
            fov_deg: 72.0,
            mouse_sens: 1.0,
            snow_enabled: true,
            auto_cycle: false,
            vsync: true,
            show_fps: false,
        }
    }
}

impl GraphicsSettings {
    pub fn load() -> Self {
        let mut s = Self::default();
        let Ok(txt) = fs::read_to_string(Path::new(SETTINGS_PATH)) else {
            return s;
        };
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "time_of_day" => if let Ok(n) = v.parse::<u8>() { s.time_of_day = TimeOfDay::from_u8(n); },
                "filter_mode" => if let Ok(n) = v.parse::<u8>() { s.filter_mode = FilterMode::from_u8(n); },
                "shadow_quality" => if let Ok(n) = v.parse::<u8>() { s.shadow_quality = n.min(3); },
                "draw_distance" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.draw_distance = n.clamp(60.0, 360.0); } },
                "bloom_strength" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.bloom_strength = n.clamp(0.0, 1.0); } },
                "exposure" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.exposure = n.clamp(0.5, 2.0); } },
                "contrast" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.contrast = n.clamp(0.7, 1.5); } },
                "saturation" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.saturation = n.clamp(0.0, 1.6); } },
                "fog_density" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.fog_density = n.clamp(0.0, 0.025); } },
                "vignette" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.vignette = n.clamp(0.0, 0.6); } },
                "fov_deg" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.fov_deg = n.clamp(55.0, 105.0); } },
                "mouse_sens" => if let Ok(n) = v.parse::<f32>() { if n.is_finite() { s.mouse_sens = n.clamp(0.2, 3.0); } },
                "snow_enabled" => s.snow_enabled = v == "1" || v == "true",
                "auto_cycle" => s.auto_cycle = v == "1" || v == "true",
                "vsync" => s.vsync = v == "1" || v == "true",
                "show_fps" => s.show_fps = v == "1" || v == "true",
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let body = format!(
            "time_of_day={}\nfilter_mode={}\nshadow_quality={}\ndraw_distance={:.2}\nbloom_strength={:.3}\nexposure={:.3}\ncontrast={:.3}\nsaturation={:.3}\nfog_density={:.5}\nvignette={:.3}\nfov_deg={:.1}\nmouse_sens={:.2}\nsnow_enabled={}\nauto_cycle={}\nvsync={}\nshow_fps={}\n",
            self.time_of_day as u8,
            self.filter_mode as u8,
            self.shadow_quality,
            self.draw_distance,
            self.bloom_strength,
            self.exposure,
            self.contrast,
            self.saturation,
            self.fog_density,
            self.vignette,
            self.fov_deg,
            self.mouse_sens,
            if self.snow_enabled { 1 } else { 0 },
            if self.auto_cycle { 1 } else { 0 },
            if self.vsync { 1 } else { 0 },
            if self.show_fps { 1 } else { 0 },
        );
        let tmp = format!("{}.tmp", SETTINGS_PATH);
        if fs::write(&tmp, body).is_ok() {
            let _ = fs::rename(&tmp, SETTINGS_PATH);
        }
    }
}
