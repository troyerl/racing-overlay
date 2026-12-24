//! Load / merge `overlay_config.json` (schema 2) into a live CFG map.

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

use crate::paths;

pub const GARAGE_KEY: &str = "garage";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConfigContext {
    #[default]
    Race,
    Garage,
}

impl ConfigContext {
    pub fn label(self) -> &'static str {
        match self {
            Self::Race => "On track",
            Self::Garage => "In garage",
        }
    }
}

/// Per-widget presentation: dense telemetry (`Data`) vs softer minimal (`Elegant`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelStyle {
    #[default]
    Data,
    Elegant,
}

const DASH_SLOTS: &[&str] = &[
    "top_left",
    "top_right",
    "primary_left",
    "primary_right",
    "stat_left",
    "stat_right",
    "strip_left",
    "strip_center",
    "strip_right",
];
/// Dash v3 card slots and the metric each one shows by default.
pub const DASH_V3_SLOTS: &[(&str, &str)] = &[
    ("header_1", "lap"),
    ("header_2", "position"),
    ("header_3", "cautions"),
    ("header_4", "incidents"),
    ("header_5", "brake_bias"),
    ("header_6", "wedge"),
    ("center_speed", "speed"),
    ("center_rpm", "rpm"),
    ("fuel_1", "fuel"),
    ("fuel_2", "est_laps"),
    ("fuel_3", "fuel_per_lap"),
    ("fuel_4", "refuel"),
    ("fuel_5", "pit"),
    ("fuel_6", "tire_sets"),
    ("footer_1", "ahead"),
    ("footer_2", "behind"),
    ("footer_3", "delta"),
    ("footer_4", "last_lap"),
    ("footer_5", "best_lap"),
    ("track", "track_temp"),
];
const TABLE_SLOT_SIDES: &[&str] = &["left", "center", "right"];

fn dash_slot_default(slot: &str) -> &'static str {
    match slot {
        "top_right" => "incidents",
        "primary_left" => "lap_count",
        "primary_right" => "speed",
        "stat_left" => "tires",
        "stat_right" => "fuel_stack",
        "strip_left" => "air_temp",
        "strip_center" => "track_temp",
        "strip_right" => "last_lap",
        _ => "",
    }
}

pub fn dash_v3_slot_default(slot: &str) -> &'static str {
    DASH_V3_SLOTS
        .iter()
        .find(|(key, _)| *key == slot)
        .map(|(_, default)| *default)
        .unwrap_or("")
}

fn table_slot_default(section: &str, group: &str, side: &str) -> &'static str {
    match (section, group, side) {
        ("standings", "header", "left") => "order_pill",
        ("standings", "header", "center") => "title",
        ("standings", "header", "right") => "count",
        ("standings", "footer", "left") => "track_temp",
        ("standings", "footer", "center") => "session_time",
        ("standings", "footer", "right") => "air_temp",
        ("relative", "header", "left") => "sof",
        ("relative", "header", "center") => "none",
        ("relative", "header", "right") => "position",
        ("relative", "footer", "left") => "race_time",
        ("relative", "footer", "center") => "lap",
        ("relative", "footer", "right") => "incidents",
        _ => "",
    }
}

fn default_column_order(section: &str) -> &'static [&'static str] {
    match section {
        "laptime_log" => &["lap", "time", "delta", "temp"],
        "relative" | "standings" => &["badge", "position", "name", "license", "irating", "gap"],
        _ => &[],
    }
}

/// Pipelines to run for the live preset (skip work no enabled widget uses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TelemNeeds {
    pub weather: bool,
    pub air_temp: bool,
    pub track_temp: bool,
    pub wind: bool,
    pub skies: bool,
    pub rain: bool,
    pub weather_model: bool,
    pub fuel: bool,
    pub pit_loss: bool,
    pub pit_advisor: bool,
    pub pit_stops: bool,
    pub sector: bool,
    pub lap_compare: bool,
    pub lap_log: bool,
    pub lap_log_temp: bool,
    pub session_laps: bool,
    pub sys: bool,
    pub sys_gpu: bool,
    pub relative: bool,
    pub standings: bool,
    pub leaderboard: bool,
    pub radar: bool,
    pub radio: bool,
    pub delta: bool,
    pub dash: bool,
    pub map: bool,
    pub flags: bool,
}

impl TelemNeeds {
    pub fn from_cfg(cfg: &OverlayConfig) -> Self {
        let wx_panel = cfg.widget_shown("weather_panel");
        let show_temps = wx_panel && cfg.bool_key("weather_panel", "show_temps", true);
        let show_wind = wx_panel && cfg.bool_key("weather_panel", "show_wind", true);
        let show_skies = wx_panel && cfg.bool_key("weather_panel", "show_skies", true);
        let show_rain = wx_panel && cfg.bool_key("weather_panel", "show_rain", true);
        let map = cfg.widget_shown("map");
        let map_wind = map && cfg.bool_key("map", "show_wind", true);
        let map_exp = map_wind && cfg.bool_key("map", "show_expanded_weather", false);
        let lap_log = cfg.widget_shown("laptime_log");
        let lap_log_temp = lap_log && cfg.has_column("laptime_log", "temp");
        let dash_v3 = cfg.widget_shown("dash_v3");
        let air_temp = show_temps || cfg.uses_metric("air_temp");
        let track_temp_ui = show_temps || cfg.uses_metric("track_temp") || lap_log_temp || dash_v3;
        let wind = show_wind || map_wind;
        let skies = show_skies || cfg.uses_metric("weather");
        let rain = show_rain || map_exp || cfg.uses_metric("track_wetness");
        let pit_advisor = cfg.widget_shown("pit_advisor");
        let fuel_calc = cfg.widget_shown("fuel_calc");
        let relative = cfg.widget_shown("relative") || dash_v3;
        let standings = cfg.widget_shown("standings");
        let leaderboard = cfg.widget_shown("leaderboard_strip");
        let sys_panel = cfg.widget_shown("system_panel");
        let sys_cpu = sys_panel && cfg.bool_key("system_panel", "show_cpu", true);
        let sys_mem = sys_panel && cfg.bool_key("system_panel", "show_mem", true);
        let sys_gpu_panel = sys_panel && cfg.bool_key("system_panel", "show_gpu", true);
        let sys_net = sys_panel && cfg.bool_key("system_panel", "show_network", true);
        let sys_procs = sys_panel && cfg.bool_key("system_panel", "show_process_breakdown", true);
        let sys_slots = cfg.uses_metric("cpu")
            || cfg.uses_metric("mem")
            || cfg.uses_metric("gpu")
            || cfg.uses_metric("wifi");
        let sys_gpu = sys_gpu_panel || sys_procs || cfg.uses_metric("gpu");
        let lap_compare = cfg.widget_shown("lap_compare");
        let upload = cfg
            .cfg
            .get("upload_race_laps")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let dash = cfg.widget_shown("dash") || dash_v3;
        let map_sector_hl =
            map && cfg.bool_key("sector_timing", "highlight_active_sector_on_map", false);
        let pit_col = (relative && cfg.has_column("relative", "pit"))
            || (standings && cfg.has_column("standings", "pit"));
        Self {
            weather: air_temp || track_temp_ui || wind || skies || rain,
            air_temp,
            track_temp: track_temp_ui || pit_advisor,
            wind,
            skies,
            rain,
            weather_model: pit_advisor,
            // Fuel EMA + snapshot only for widgets that display them.
            fuel: fuel_calc || pit_advisor || dash_v3,
            pit_loss: pit_advisor
                || (fuel_calc && cfg.bool_key("fuel_calc", "show_pit_compare", true)),
            pit_advisor,
            pit_stops: pit_advisor || pit_col,
            sector: cfg.widget_shown("sector_timing") || map_sector_hl,
            lap_compare,
            lap_log,
            lap_log_temp,
            session_laps: lap_compare || upload,
            sys: sys_cpu || sys_mem || sys_gpu_panel || sys_net || sys_procs || sys_slots,
            sys_gpu,
            relative,
            standings,
            leaderboard,
            radar: cfg.widget_shown("radar"),
            radio: cfg.widget_shown("radio_tower"),
            delta: cfg.widget_shown("delta_bar")
                || (cfg.widget_shown("dash") && cfg.bool_key("dash", "show_delta_bar", false))
                || cfg.uses_metric("delta")
                || dash_v3,
            dash,
            map,
            flags: cfg.widget_shown("flags"),
        }
    }

    /// Shared field order for dash POS, map labels, radio, leaderboard, tables.
    pub fn standings_order(&self) -> bool {
        self.relative || self.standings || self.leaderboard || self.dash || self.map || self.radio
    }
}

/// Widget section keys owned by the Rust overlay.
pub const WIDGET_KEYS: &[&str] = &[
    "standings",
    "relative",
    "radar",
    "map",
    "dash",
    "dash_v3",
    "laptime_log",
    "fuel_calc",
    "inputs",
    "delta_bar",
    "flags",
    "sector_timing",
    "lap_compare",
    "tire_panel",
    "pit_board",
    "weather_panel",
    "leaderboard_strip",
    "radio_tower",
    "ers_hybrid",
    "system_panel",
    "pit_advisor",
    "pace_caution",
];

/// Snap a resized panel to its locked aspect ratio, if the widget has one.
pub fn snap_panel_size(key: &str, w: i32, h: i32) -> (i32, i32) {
    if key != "dash_v3" {
        return (w, h);
    }
    let aspect = crate::widgets::dash_v3::ART_W / crate::widgets::dash_v3::ART_H;
    let w = (w as f32).max(h as f32 * aspect);
    (w.round() as i32, (w / aspect).round() as i32)
}

/// Default geometries (x, y, w, h) for **Data** panel style.
pub fn default_geom(key: &str) -> (i32, i32, i32, i32) {
    match key {
        "standings" => (40, 40, 420, 520),
        "relative" => (480, 40, 420, 360),
        "radar" => (920, 40, 220, 220),
        "map" => (920, 280, 360, 360),
        "dash" => (40, 580, 520, 160),
        "dash_v3" => (40, 360, 702, 460),
        "laptime_log" => (580, 580, 320, 220),
        "fuel_calc" => (440, 500, 460, 380),
        "inputs" => (340, 760, 280, 160),
        "delta_bar" => (640, 760, 280, 120),
        "flags" => (940, 660, 220, 100),
        "sector_timing" => (1160, 40, 280, 200),
        "lap_compare" => (1160, 260, 280, 220),
        "tire_panel" => (1160, 500, 280, 200),
        "pit_board" => (40, 980, 320, 160),
        "weather_panel" => (380, 980, 260, 180),
        "leaderboard_strip" => (660, 980, 480, 80),
        "radio_tower" => (1160, 720, 220, 56),
        "ers_hybrid" => (920, 780, 220, 140),
        "system_panel" => (1160, 940, 220, 160),
        "pit_advisor" => (660, 1080, 340, 220),
        "pace_caution" => (40, 40, 320, 72),
        _ => (100, 100, 280, 160),
    }
}

/// Content-fitted (w, h) for Elegant — panels hug their content (no empty band below).
pub fn elegant_content_size(cfg: &OverlayConfig, key: &str) -> (i32, i32) {
    match key {
        "delta_bar" => (260, 40),
        "flags" => (200, 48),
        "radio_tower" => (240, 44),
        "inputs" => (300, 120),
        "leaderboard_strip" => (480, 72),
        "radar" => (200, 200),
        "map" => (320, 320),
        "ers_hybrid" => (200, 78),
        "pit_advisor" => (320, 148),
        "tire_panel" => (240, 128),
        "sector_timing" => {
            let pred = cfg.bool_key(key, "show_predicted_lap", false);
            let delta = cfg.bool_key(key, "show_sector_delta", false);
            let h = 96 + if pred { 14 } else { 0 } + if delta { 8 } else { 0 };
            (260, h)
        }
        "lap_compare" => {
            let graph = cfg.bool_key(key, "show_graph", true);
            let turns = cfg.f64_key(key, "max_turns", 6.0).clamp(1.0, 8.0) as i32;
            let h = 36 + if graph { 28 } else { 0 } + turns * 20 + 12;
            (260, h)
        }
        "laptime_log" => {
            let rows = cfg.f64_key(key, "rows", 8.0).clamp(1.0, 20.0) as i32;
            let header = if cfg.bool_key(key, "show_header", true) {
                22
            } else {
                0
            };
            (300, 16 + header + rows * 20)
        }
        "weather_panel" => {
            let mut h = 14; // pad
            if cfg.bool_key(key, "show_title", true) {
                h += 12;
            }
            if cfg.bool_key(key, "show_skies", true) {
                h += 22;
            }
            if cfg.bool_key(key, "show_rain", true) {
                h += 18;
            }
            if cfg.bool_key(key, "show_temps", true) || cfg.bool_key(key, "show_wind", true) {
                h += 18;
            }
            h += 10;
            (240, h.max(56))
        }
        "system_panel" => {
            // Parent metrics only — live fit adds process subtasks when present.
            let mut n = 0;
            for k in [
                "show_cpu",
                "show_mem",
                "show_gpu",
                "show_fps",
                "show_network",
                "show_ffb",
            ] {
                if cfg.bool_key(key, k, true) {
                    n += 1;
                }
            }
            let title = if cfg.bool_key(key, "show_title", true) {
                14
            } else {
                0
            };
            (200, 14 + title + n.max(1) * 20)
        }
        "pace_caution" => {
            let mut h = 12;
            if cfg.bool_key(key, "show_title", true) {
                h += 14;
            }
            h += 40; // label + value row
            let n = 3 + if cfg.bool_key(key, "show_delta", true) {
                2
            } else {
                0
            };
            // Hard cap — never auto-expand into a huge caution banner.
            ((n * 52).min(300), h.clamp(52, 72))
        }
        "pit_board" => {
            // Typical 3 services + title; grows with live list via host fit slack.
            let title = if cfg.bool_key(key, "show_title", true) {
                14
            } else {
                0
            };
            (260, 14 + title + 3 * 24 + 20)
        }
        "fuel_calc" => {
            let mut h = 16;
            if cfg.bool_key(key, "show_title", true) {
                h += 18;
            }
            if cfg.bool_key(key, "show_pill", true)
                || cfg.bool_key(key, "show_add", true)
                || cfg.bool_key(key, "show_gauge", true)
            {
                h += 56 + 8;
            }
            if cfg.bool_key(key, "show_time", true) {
                h += 40 + 8;
            }
            if cfg.bool_key(key, "show_laps", true) {
                h += 40;
            }
            h += 14;
            (360, h.max(170))
        }
        "dash" | "dash_v3" | "standings" | "relative" => {
            let (_, _, w, h) = default_geom(key);
            (w, h)
        }
        _ => {
            let (_, _, w, h) = default_geom(key);
            // Slightly tighter than Data for unknown widgets.
            (w, (h as f32 * 0.78).round() as i32)
        }
    }
}

/// Preferred size for the widget's current panel style.
pub fn preferred_panel_size(cfg: &OverlayConfig, key: &str) -> (i32, i32) {
    // System panel always hugs content (Data and Elegant); live fit refines height.
    if key == "system_panel" {
        return elegant_content_size(cfg, key);
    }
    match cfg.panel_style(key) {
        PanelStyle::Elegant => elegant_content_size(cfg, key),
        PanelStyle::Data => {
            let (_, _, w, h) = default_geom(key);
            (w, h)
        }
    }
}

#[derive(Debug, Clone)]
pub struct OverlayConfig {
    /// Live merged CFG (same shape as Python `config.CFG`).
    pub cfg: Value,
    /// Raw schema-2 document (presets etc.).
    pub doc: Value,
    pub generation: u64,
    pub active_preset: String,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            cfg: default_cfg(),
            doc: json!({
                "schema": 2,
                "auto_switch_by_league": false,
                "auto_switch_by_car": false,
                "auto_switch_to_default": false,
                "driver_groups": [],
                "active_preset": "Default",
                "presets": {
                    "Default": {
                        "config": {},
                        "layout": {},
                        "layout_garage": {},
                        "cars": [],
                        "leagues": [],
                        "default": true
                    }
                }
            }),
            generation: 0,
            active_preset: "Default".into(),
        }
    }
}

impl OverlayConfig {
    pub fn load() -> Result<Self> {
        let path = paths::config_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        let mut doc: Value = serde_json::from_str(&text).context("parse overlay_config.json")?;
        sanitize_loaded_config(&mut doc);
        let active = doc
            .get("active_preset")
            .and_then(|v| v.as_str())
            .unwrap_or("Default")
            .to_string();
        let mut cfg = if doc.get("schema").and_then(|s| s.as_u64()) == Some(2) {
            Self::cfg_from_doc(&doc, &active, ConfigContext::Race)
        } else {
            // Legacy flat config
            let mut cfg = default_cfg();
            deep_merge(&mut cfg, &doc);
            sanitize_config_sections(&mut cfg);
            let legacy_groups = cfg
                .get("driver_groups")
                .cloned()
                .unwrap_or_else(|| json!([]));
            if let Some(obj) = cfg.as_object_mut() {
                obj.remove("driver_groups");
            }
            let mut sparse = sparse_diff(&default_cfg(), &cfg);
            if let Some(obj) = sparse.as_object_mut() {
                obj.remove("driver_groups");
            }
            doc = json!({
                "schema": 2,
                "active_preset": "Default",
                "auto_switch_by_league": false,
                "auto_switch_by_car": false,
                "auto_switch_to_default": false,
                "driver_groups": legacy_groups,
                "presets": {
                    "Default": {
                        "config": sparse,
                        "layout": {},
                        "layout_garage": {},
                        "cars": [],
                        "leagues": [],
                        "default": true
                    }
                }
            });
            hoist_driver_groups_to_doc(&mut doc);
            Self::cfg_from_doc(&doc, "Default", ConfigContext::Race)
        };
        inject_doc_driver_groups(&mut cfg, &doc);
        inject_doc_lan_keys(&mut cfg, &doc);
        Ok(Self {
            cfg,
            doc,
            generation: 0,
            active_preset: active,
        })
    }

    fn cfg_from_doc(doc: &Value, preset_name: &str, context: ConfigContext) -> Value {
        let mut cfg = default_cfg();
        if let Some(preset) = doc
            .get("presets")
            .and_then(|p| p.as_object())
            .and_then(|presets| presets.get(preset_name))
        {
            if let Some(overrides) = preset.get("config") {
                let mut base = overrides.clone();
                let garage = base.as_object_mut().and_then(|obj| obj.remove(GARAGE_KEY));
                deep_merge(&mut cfg, &base);
                if context == ConfigContext::Garage {
                    if let Some(garage) = garage {
                        deep_merge(&mut cfg, &garage);
                    }
                }
            }
        }
        cfg
    }

    pub fn section(&self, key: &str) -> &Value {
        self.cfg.get(key).unwrap_or(&Value::Null)
    }

    pub fn widget_shown(&self, key: &str) -> bool {
        self.section(key)
            .get("show")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// Which derived telemetry pipelines the current preset actually displays.
    pub fn telem_needs(&self) -> TelemNeeds {
        TelemNeeds::from_cfg(self)
    }

    pub fn apply_cfg_patch(&mut self, patch: &Value) {
        deep_merge(&mut self.cfg, patch);
        persist_lan_keys_to_doc(patch, &mut self.doc);
        self.generation = self.generation.saturating_add(1);
    }

    /// Write a shared preference onto the race base of the active preset and
    /// clear any garage-only copy so on-track / in-garage stay aligned.
    pub fn write_shared_section_key(&mut self, section: &str, key: &str, val: Value) {
        if !SHARED_SECTION_KEYS
            .iter()
            .any(|&(s, k)| s == section && k == key)
        {
            return;
        }
        if let Some(obj) = self.cfg.as_object_mut() {
            let sec = obj.entry(section.to_string()).or_insert_with(|| json!({}));
            if let Some(sec_obj) = sec.as_object_mut() {
                sec_obj.insert(key.into(), val.clone());
            }
        }
        if let Some(config) = self.active_preset_config_mut() {
            let Some(cfg_obj) = config.as_object_mut() else {
                return;
            };
            let race_sec = cfg_obj
                .entry(section.to_string())
                .or_insert_with(|| json!({}));
            if let Some(sec_obj) = race_sec.as_object_mut() {
                sec_obj.insert(key.into(), val);
            }
            if let Some(garage_obj) = cfg_obj.get_mut(GARAGE_KEY).and_then(|v| v.as_object_mut()) {
                if let Some(sec) = garage_obj.get_mut(section).and_then(|v| v.as_object_mut()) {
                    sec.remove(key);
                    if sec.is_empty() {
                        garage_obj.remove(section);
                    }
                }
                if garage_obj.is_empty() {
                    cfg_obj.remove(GARAGE_KEY);
                }
            }
        }
        self.generation = self.generation.saturating_add(1);
    }

    /// App-wide driver groups (document root — not per preset / garage profile).
    pub fn set_driver_groups(&mut self, groups: Value) {
        let normalized = Value::Array(crate::driver_groups::normalize_driver_groups(&groups));
        if let Some(doc) = self.doc.as_object_mut() {
            doc.insert("driver_groups".into(), normalized.clone());
        }
        if let Some(obj) = self.cfg.as_object_mut() {
            obj.insert("driver_groups".into(), normalized);
        }
        // Keep presets clean if a prior build wrote groups into them.
        strip_driver_groups_from_all_presets(&mut self.doc);
        self.generation = self.generation.saturating_add(1);
    }

    /// Effective `driver_groups` for UI / telemetry (document root).
    pub fn driver_groups_value(&self) -> Value {
        self.doc
            .get("driver_groups")
            .cloned()
            .or_else(|| self.cfg.get("driver_groups").cloned())
            .unwrap_or_else(|| json!([]))
    }

    pub fn context_cfg(&self, context: ConfigContext) -> Value {
        let mut cfg = Self::cfg_from_doc(&self.doc, &self.active_preset, context);
        inject_doc_driver_groups(&mut cfg, &self.doc);
        inject_doc_lan_keys(&mut cfg, &self.doc);
        cfg
    }

    pub fn apply_context(&mut self, context: ConfigContext) {
        self.cfg = self.context_cfg(context);
        self.generation = self.generation.saturating_add(1);
    }

    pub fn auto_switch_flag(&self, key: &str) -> bool {
        self.doc.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    pub fn set_auto_switch_flag(&mut self, key: &str, on: bool) {
        if matches!(
            key,
            "auto_switch_by_league" | "auto_switch_by_car" | "auto_switch_to_default"
        ) {
            if let Some(doc) = self.doc.as_object_mut() {
                doc.insert(key.into(), json!(on));
            }
        }
    }

    /// Resolve which preset a session should use (Python `preset_for_session`).
    pub fn preset_for_session(&self, league_id: Option<i32>, car_path: &str) -> Option<String> {
        let by_league = self.auto_switch_flag("auto_switch_by_league");
        let by_car = self.auto_switch_flag("auto_switch_by_car");
        let to_default = self.auto_switch_flag("auto_switch_to_default");
        if !by_league && !by_car && !to_default {
            return None;
        }
        let presets = self.doc.get("presets").and_then(|p| p.as_object())?;
        if by_league {
            if let Some(lid) = league_id {
                if lid > 0 {
                    for (name, entry) in presets {
                        if let Some(arr) = entry.get("leagues").and_then(|a| a.as_array()) {
                            if arr.iter().any(|v| {
                                v.as_i64() == Some(lid as i64)
                                    || v.as_u64() == Some(lid as u64)
                                    || v.as_str().and_then(|s| s.parse().ok()) == Some(lid)
                            }) {
                                return Some(name.clone());
                            }
                        }
                    }
                }
            }
        }
        if by_car && !car_path.is_empty() {
            for (name, entry) in presets {
                if let Some(arr) = entry.get("cars").and_then(|a| a.as_array()) {
                    if arr.iter().any(|v| v.as_str() == Some(car_path)) {
                        return Some(name.clone());
                    }
                }
            }
        }
        if to_default {
            for (name, entry) in presets {
                if entry.get("default").and_then(|d| d.as_bool()) == Some(true) {
                    return Some(name.clone());
                }
            }
        }
        None
    }

    pub fn active_preset_cars(&self) -> Vec<String> {
        self.doc
            .get("presets")
            .and_then(|p| p.get(&self.active_preset))
            .and_then(|e| e.get("cars"))
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn active_preset_leagues(&self) -> Vec<i32> {
        self.doc
            .get("presets")
            .and_then(|p| p.get(&self.active_preset))
            .and_then(|e| e.get("leagues"))
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| {
                        v.as_i64()
                            .map(|i| i as i32)
                            .or_else(|| v.as_u64().map(|u| u as i32))
                            .or_else(|| v.as_str()?.parse().ok())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn set_active_preset_cars(&mut self, cars: Vec<String>) {
        let active = self.active_preset.clone();
        if let Some(entry) = self
            .doc
            .get_mut("presets")
            .and_then(|p| p.as_object_mut())
            .and_then(|p| p.get_mut(&active))
            .and_then(|e| e.as_object_mut())
        {
            entry.insert("cars".into(), json!(cars));
            self.generation = self.generation.saturating_add(1);
        }
    }

    pub fn set_active_preset_leagues(&mut self, leagues: Vec<i32>) {
        let active = self.active_preset.clone();
        if let Some(entry) = self
            .doc
            .get_mut("presets")
            .and_then(|p| p.as_object_mut())
            .and_then(|p| p.get_mut(&active))
            .and_then(|e| e.as_object_mut())
        {
            entry.insert("leagues".into(), json!(leagues));
            self.generation = self.generation.saturating_add(1);
        }
    }

    /// Preset names from the schema-2 document.
    pub fn preset_names(&self) -> Vec<String> {
        self.doc
            .get("presets")
            .and_then(|p| p.as_object())
            .map(|m| {
                let mut names: Vec<_> = m.keys().cloned().collect();
                names.sort();
                names
            })
            .unwrap_or_else(|| vec!["Default".into()])
    }

    /// Switch active preset and rebuild live CFG from its on-track config overrides.
    pub fn set_active_preset(&mut self, name: &str) -> Result<()> {
        if !self
            .doc
            .get("presets")
            .and_then(|p| p.as_object())
            .map(|p| p.contains_key(name))
            .unwrap_or(false)
        {
            anyhow::bail!("unknown preset: {name}");
        }
        self.active_preset = name.to_string();
        if let Some(doc) = self.doc.as_object_mut() {
            doc.insert("active_preset".into(), Value::String(name.into()));
        }
        self.cfg = self.context_cfg(ConfigContext::Race);
        self.generation = self.generation.saturating_add(1);
        Ok(())
    }

    fn ensure_presets_object(&mut self) -> &mut Map<String, Value> {
        if !self.doc.is_object() {
            self.doc = json!({ "schema": 2, "presets": {} });
        }
        let doc = self.doc.as_object_mut().unwrap();
        if !doc.contains_key("presets") {
            doc.insert(
                "presets".into(),
                json!({
                    "Default": {
                        "config": {},
                        "layout": {},
                        "layout_garage": {},
                        "cars": [],
                        "leagues": [],
                        "default": true
                    }
                }),
            );
        }
        doc.get_mut("presets")
            .and_then(|v| v.as_object_mut())
            .expect("presets object")
    }

    fn blank_preset_entry() -> Value {
        json!({
            "config": {},
            "layout": {},
            "layout_garage": {},
            "cars": [],
            "leagues": [],
            "default": false
        })
    }

    /// Create a new empty preset and switch to it.
    pub fn create_preset(&mut self, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!("preset name required");
        }
        {
            let presets = self.ensure_presets_object();
            if presets.contains_key(name) {
                anyhow::bail!("preset already exists: {name}");
            }
            presets.insert(name.to_string(), Self::blank_preset_entry());
        }
        self.set_active_preset(name)?;
        Ok(())
    }

    /// Duplicate an existing preset under a new name.
    pub fn duplicate_preset(&mut self, from: &str, to: &str) -> Result<()> {
        let to = to.trim();
        if to.is_empty() {
            anyhow::bail!("preset name required");
        }
        let src = self
            .doc
            .get("presets")
            .and_then(|p| p.get(from))
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("unknown preset: {from}"))?;
        {
            let presets = self.ensure_presets_object();
            if presets.contains_key(to) {
                anyhow::bail!("preset already exists: {to}");
            }
            presets.insert(to.to_string(), src);
        }
        self.set_active_preset(to)?;
        Ok(())
    }

    /// Rename a preset (updates active_preset if needed).
    pub fn rename_preset(&mut self, from: &str, to: &str) -> Result<()> {
        let to = to.trim();
        if to.is_empty() {
            anyhow::bail!("preset name required");
        }
        if from == to {
            return Ok(());
        }
        let became_active = self.active_preset == from;
        {
            let presets = self.ensure_presets_object();
            if !presets.contains_key(from) {
                anyhow::bail!("unknown preset: {from}");
            }
            if presets.contains_key(to) {
                anyhow::bail!("preset already exists: {to}");
            }
            let entry = presets.remove(from).unwrap();
            presets.insert(to.to_string(), entry);
        }
        if became_active {
            self.active_preset = to.to_string();
            if let Some(doc) = self.doc.as_object_mut() {
                doc.insert("active_preset".into(), Value::String(to.into()));
            }
        }
        Ok(())
    }

    /// Delete a preset (refuses if it is the only one).
    pub fn delete_preset(&mut self, name: &str) -> Result<()> {
        let was_active = self.active_preset == name;
        let fallback = {
            let presets = self.ensure_presets_object();
            if presets.len() <= 1 {
                anyhow::bail!("cannot delete the only preset");
            }
            if !presets.contains_key(name) {
                anyhow::bail!("unknown preset: {name}");
            }
            presets.remove(name);
            if was_active {
                presets.keys().next().cloned()
            } else {
                None
            }
        };
        if let Some(fallback) = fallback {
            self.set_active_preset(&fallback)?;
        }
        Ok(())
    }

    pub fn save_for_context(&mut self, context: ConfigContext) -> Result<()> {
        self.sync_active_preset_for_context(context);
        self.save_doc()
    }

    /// Atomic write of the schema-2 document.
    pub fn save_doc(&self) -> Result<()> {
        let path = paths::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("mkdir {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&self.doc).context("serialize config")?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &text).with_context(|| format!("write {}", tmp.display()))?;
        fs::rename(&tmp, &path).with_context(|| format!("rename to {}", path.display()))?;
        Ok(())
    }

    /// Diff live CFG against defaults and store under the active preset.
    pub fn sync_active_preset_config(&mut self) {
        let defaults = default_cfg();
        let mut sparse = sparse_diff(&defaults, &self.cfg);
        // Always keep an object so we can re-attach garage overrides.
        if !sparse.is_object() {
            sparse = json!({});
        }
        // App-wide keys live on the document root, never in preset sparse.
        strip_driver_groups_from_value(&mut sparse);
        strip_lan_keys_from_value(&mut sparse);
        persist_lan_keys_to_doc(&self.cfg, &mut self.doc);
        // Preserve garage overrides already on the preset if present.
        if let Some(presets) = self.doc.get("presets").and_then(|p| p.as_object()) {
            if let Some(preset) = presets.get(&self.active_preset) {
                if let Some(mut garage) =
                    preset.get("config").and_then(|c| c.get("garage")).cloned()
                {
                    strip_driver_groups_from_value(&mut garage);
                    strip_lan_keys_from_value(&mut garage);
                    if let Some(obj) = sparse.as_object_mut() {
                        if garage.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                            obj.insert("garage".into(), garage);
                        }
                    }
                }
            }
        }
        if let Some(presets) = self.doc.get_mut("presets").and_then(|p| p.as_object_mut()) {
            let entry = presets
                .entry(self.active_preset.clone())
                .or_insert_with(|| json!({ "config": {}, "layout": {}, "layout_garage": {} }));
            if let Some(obj) = entry.as_object_mut() {
                obj.insert("config".into(), sparse);
            }
        }
        if let Some(doc) = self.doc.as_object_mut() {
            doc.insert("schema".into(), json!(2));
            doc.entry("auto_switch_by_league").or_insert(json!(false));
            doc.entry("auto_switch_by_car").or_insert(json!(false));
            doc.entry("auto_switch_to_default").or_insert(json!(false));
            doc.entry("driver_groups").or_insert_with(|| json!([]));
            doc.insert(
                "active_preset".into(),
                Value::String(self.active_preset.clone()),
            );
        }
        self.ensure_one_default();
    }

    pub fn sync_active_preset_for_context(&mut self, context: ConfigContext) {
        match context {
            ConfigContext::Race => self.sync_active_preset_config(),
            ConfigContext::Garage => {
                let race = self.context_cfg(ConfigContext::Race);
                let mut garage = sparse_diff(&race, &self.cfg);
                strip_driver_groups_from_value(&mut garage);
                strip_lan_keys_from_value(&mut garage);
                persist_lan_keys_to_doc(&self.cfg, &mut self.doc);
                if let Some(presets) = self.doc.get_mut("presets").and_then(|p| p.as_object_mut()) {
                    let entry = presets
                        .entry(self.active_preset.clone())
                        .or_insert_with(Self::blank_preset_entry);
                    let obj = entry.as_object_mut().expect("preset object");
                    let cfg = obj.entry("config").or_insert_with(|| json!({}));
                    if !cfg.is_object() {
                        *cfg = json!({});
                    }
                    if let Some(cfg_obj) = cfg.as_object_mut() {
                        if garage == Value::Null
                            || garage.as_object().map(|o| o.is_empty()).unwrap_or(false)
                        {
                            cfg_obj.remove(GARAGE_KEY);
                        } else {
                            cfg_obj.insert(GARAGE_KEY.into(), garage);
                        }
                    }
                }
            }
        }
    }

    pub fn reset_context(&mut self, context: ConfigContext) {
        match context {
            ConfigContext::Race => {
                self.cfg = default_cfg();
                self.sync_active_preset_config();
            }
            ConfigContext::Garage => {
                if let Some(cfg) = self.active_preset_config_mut() {
                    if let Some(obj) = cfg.as_object_mut() {
                        obj.remove(GARAGE_KEY);
                    }
                }
                self.cfg = self.context_cfg(ConfigContext::Garage);
            }
        }
        self.generation = self.generation.saturating_add(1);
    }

    pub fn reset_section(&mut self, context: ConfigContext, section: &str) {
        let default = default_cfg().get(section).cloned().unwrap_or(Value::Null);
        if default != Value::Null {
            if let Some(obj) = self.cfg.as_object_mut() {
                obj.insert(section.into(), default);
            }
            self.sync_active_preset_for_context(context);
            self.generation = self.generation.saturating_add(1);
        }
    }

    pub fn default_preset(&self) -> Option<String> {
        self.doc
            .get("presets")
            .and_then(|p| p.as_object())
            .and_then(|presets| {
                presets.iter().find_map(|(name, entry)| {
                    entry
                        .get("default")
                        .and_then(|v| v.as_bool())
                        .filter(|v| *v)
                        .map(|_| name.clone())
                })
            })
    }

    pub fn set_default_preset(&mut self, name: &str) -> Result<()> {
        let presets = self.ensure_presets_object();
        if !presets.contains_key(name) {
            anyhow::bail!("unknown preset: {name}");
        }
        for (preset_name, entry) in presets.iter_mut() {
            if let Some(obj) = entry.as_object_mut() {
                obj.insert("default".into(), json!(preset_name == name));
            }
        }
        Ok(())
    }

    fn ensure_one_default(&mut self) {
        let names = self.preset_names();
        if names.is_empty() || self.default_preset().is_some() {
            return;
        }
        let fallback = if names.iter().any(|n| n == "Default") {
            "Default".to_string()
        } else {
            names[0].clone()
        };
        let _ = self.set_default_preset(&fallback);
    }

    fn active_preset_config_mut(&mut self) -> Option<&mut Value> {
        let active = self.active_preset.clone();
        let presets = self.ensure_presets_object();
        let entry = presets
            .entry(active)
            .or_insert_with(Self::blank_preset_entry);
        let obj = entry.as_object_mut()?;
        Some(obj.entry("config").or_insert_with(|| json!({})))
    }

    pub fn active_layout_doc(&self, context: ConfigContext) -> Value {
        let preset = self
            .doc
            .get("presets")
            .and_then(|p| p.get(&self.active_preset));
        let race = preset
            .and_then(|p| p.get("layout"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        if context == ConfigContext::Race {
            return race;
        }
        let mut garage = race;
        if let Some(delta) = preset.and_then(|p| p.get("layout_garage")) {
            deep_merge(&mut garage, delta);
        }
        garage
    }

    pub fn store_active_layout_doc(&mut self, context: ConfigContext, layout: Value) {
        let active = self.active_preset.clone();
        let presets = self.ensure_presets_object();
        let entry = presets
            .entry(active)
            .or_insert_with(Self::blank_preset_entry);
        let obj = entry.as_object_mut().expect("preset object");
        match context {
            ConfigContext::Race => {
                obj.insert("layout".into(), layout);
            }
            ConfigContext::Garage => {
                let race = obj.get("layout").cloned().unwrap_or_else(|| json!({}));
                // First-time placements often happen while In garage. Promote any
                // keys missing from the on-track layout so Race inherits them.
                let mut race_map = match race {
                    Value::Object(m) => m,
                    _ => Map::new(),
                };
                if let Some(cur) = layout.as_object() {
                    for (k, v) in cur {
                        race_map.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                }
                let race = Value::Object(race_map);
                obj.insert("layout".into(), race.clone());
                obj.insert("layout_garage".into(), sparse_diff(&race, &layout));
            }
        }
    }

    pub fn export_preset_value(&self, name: &str) -> Result<Value> {
        let mut preset = self
            .doc
            .get("presets")
            .and_then(|p| p.get(name))
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("unknown preset: {name}"))?;
        if let Some(obj) = preset.as_object_mut() {
            obj.remove("default");
        }
        Ok(json!({
            "kind": "gridglance.preset",
            "version": 1,
            "name": name,
            "preset": preset
        }))
    }

    pub fn import_preset_value(
        &mut self,
        name: &str,
        payload: &Value,
        overwrite: bool,
    ) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!("preset name required");
        }
        let mut preset =
            if payload.get("kind").and_then(|v| v.as_str()) == Some("gridglance.preset") {
                payload
                    .get("preset")
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("preset payload missing preset field"))?
            } else if payload.get("config").is_some() || payload.get("layout").is_some() {
                payload.clone()
            } else if let Some(presets) = payload.get("presets").and_then(|p| p.as_object()) {
                presets
                    .values()
                    .next()
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("no presets in import payload"))?
            } else {
                json!({ "config": payload })
            };
        if !preset.is_object() {
            preset = json!({ "config": preset });
        }
        let preset_obj = preset.as_object_mut().unwrap();
        preset_obj.entry("config").or_insert_with(|| json!({}));
        preset_obj.entry("layout").or_insert_with(|| json!({}));
        preset_obj
            .entry("layout_garage")
            .or_insert_with(|| json!({}));
        preset_obj.entry("cars").or_insert_with(|| json!([]));
        preset_obj.entry("leagues").or_insert_with(|| json!([]));
        preset_obj.insert("default".into(), json!(false));

        {
            let presets = self.ensure_presets_object();
            if presets.contains_key(name) && !overwrite {
                anyhow::bail!("preset already exists: {name}");
            }
            presets.insert(name.into(), preset);
        }
        self.set_active_preset(name)?;
        Ok(())
    }

    pub fn color(&self, section: &str, key: &str, fallback: &str) -> egui::Color32 {
        let raw = self
            .section(section)
            .get("colors")
            .and_then(|c| c.get(key))
            .or_else(|| {
                // border aliases
                let alias = match key {
                    "border" => "panel_border",
                    "panel_border" => "border",
                    _ => "",
                };
                if alias.is_empty() {
                    None
                } else {
                    self.section(section)
                        .get("colors")
                        .and_then(|c| c.get(alias))
                }
            });
        parse_color(raw, fallback)
    }

    pub fn f64_key(&self, section: &str, key: &str, default: f64) -> f64 {
        self.section(section)
            .get(key)
            .and_then(|v| v.as_f64())
            .unwrap_or(default)
    }

    pub fn bool_key(&self, section: &str, key: &str, default: bool) -> bool {
        self.section(section)
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    }

    pub fn str_key(&self, section: &str, key: &str, default: &str) -> String {
        self.section(section)
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    }

    /// Per-widget Data vs Elegant presentation (standings/relative/dash stay Data).
    pub fn panel_style(&self, section: &str) -> PanelStyle {
        match self
            .str_key(section, "panel_style", "data")
            .to_ascii_lowercase()
            .as_str()
        {
            "elegant" => PanelStyle::Elegant,
            _ => PanelStyle::Data,
        }
    }

    /// Nested string under `section[group][key]` (e.g. `header.left`).
    pub fn nested_str(&self, section: &str, group: &str, key: &str, default: &str) -> String {
        self.section(section)
            .get(group)
            .and_then(|g| g.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    }

    /// Nested bool under `section[group][key]` (e.g. `header_icons.left`).
    pub fn nested_bool(&self, section: &str, group: &str, key: &str, default: bool) -> bool {
        self.section(section)
            .get(group)
            .and_then(|g| g.get(key))
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    }

    /// Whether `column_order` includes `col` (same fallback as paint).
    pub fn has_column(&self, section: &str, col: &str) -> bool {
        let cols = self
            .section(section)
            .get("column_order")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>())
            .filter(|v| !v.is_empty());
        match cols {
            Some(list) => list.contains(&col),
            None => default_column_order(section).contains(&col),
        }
    }

    /// Dash slot keys that may hold `"irating"`.
    pub fn dash_uses_irating(&self) -> bool {
        self.dash_uses_any(&["irating"])
    }

    /// Dash slot keys that may hold `"license"` (SR projection).
    pub fn dash_uses_license(&self) -> bool {
        self.dash_uses_any(&["license"])
    }

    pub fn dash_uses_any(&self, metrics: &[&str]) -> bool {
        let dash = self.widget_shown("dash")
            && DASH_SLOTS.iter().any(|slot| {
                let v = self.str_key("dash", slot, dash_slot_default(slot));
                metrics.iter().any(|m| v == *m)
            });
        let dash_v3 = self.widget_shown("dash_v3")
            && DASH_V3_SLOTS.iter().any(|(slot, default)| {
                let v = self.str_key("dash_v3", slot, default);
                metrics.iter().any(|m| v == *m)
            });
        dash || dash_v3
    }

    /// True if an enabled dash, relative, or standings slot shows `metric`.
    pub fn uses_metric(&self, metric: &str) -> bool {
        if self.dash_uses_any(&[metric]) {
            return true;
        }
        for section in ["relative", "standings"] {
            if !self.widget_shown(section) {
                continue;
            }
            for group in ["header", "footer"] {
                for side in TABLE_SLOT_SIDES {
                    let default = table_slot_default(section, group, side);
                    if self.nested_str(section, group, side, default) == metric {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn conv_temp(&self, celsius: f32) -> f32 {
        if self.imperial_units() {
            celsius * 9.0 / 5.0 + 32.0
        } else {
            celsius
        }
    }

    pub fn temp_unit(&self) -> &'static str {
        if self.imperial_units() {
            "°F"
        } else {
            "°C"
        }
    }

    pub fn global_str(&self, key: &str, default: &str) -> String {
        self.cfg
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    }

    pub fn imperial_units(&self) -> bool {
        matches!(
            self.global_str("units", "metric")
                .to_ascii_lowercase()
                .as_str(),
            "imperial" | "us" | "mph"
        )
    }

    /// Litres → display units (L or US gal).
    pub fn conv_fuel(&self, litres: f32) -> f32 {
        if self.imperial_units() {
            litres * 0.264_172_05
        } else {
            litres
        }
    }

    pub fn fuel_unit(&self) -> &'static str {
        if self.imperial_units() {
            "Gal"
        } else {
            "L"
        }
    }

    /// m/s → display speed (mph or km/h).
    pub fn conv_speed(&self, mps: f32) -> f32 {
        if self.imperial_units() {
            mps * 2.236_936_3
        } else {
            mps * 3.6
        }
    }

    pub fn speed_unit(&self) -> &'static str {
        if self.imperial_units() {
            "mph"
        } else {
            "km/h"
        }
    }

    /// Global `text_scale` × per-section `text_scale` (Python `text_scale_for`).
    pub fn text_scale(&self, section: &str) -> f32 {
        let g = self
            .cfg
            .get("text_scale")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0) as f32;
        let w = self.f64_key(section, "text_scale", 1.0) as f32;
        (g * w).max(0.1)
    }
}

pub fn parse_color(v: Option<&Value>, fallback: &str) -> egui::Color32 {
    match v {
        Some(Value::String(s)) => parse_color_str(s),
        Some(Value::Array(arr)) if arr.len() >= 3 => {
            let r = arr[0].as_u64().unwrap_or(255) as u8;
            let g = arr[1].as_u64().unwrap_or(0) as u8;
            let b = arr[2].as_u64().unwrap_or(255) as u8;
            let a = arr.get(3).and_then(|x| x.as_u64()).unwrap_or(255) as u8;
            egui::Color32::from_rgba_unmultiplied(r, g, b, a)
        }
        _ => parse_color_str(fallback),
    }
}

pub fn parse_color_str(s: &str) -> egui::Color32 {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('#') {
        let (rgb, a) = match rest.len() {
            3 => {
                let r = u8::from_str_radix(&rest[0..1].repeat(2), 16).unwrap_or(255);
                let g = u8::from_str_radix(&rest[1..2].repeat(2), 16).unwrap_or(0);
                let b = u8::from_str_radix(&rest[2..3].repeat(2), 16).unwrap_or(255);
                ([r, g, b], 255)
            }
            6 => {
                let r = u8::from_str_radix(&rest[0..2], 16).unwrap_or(255);
                let g = u8::from_str_radix(&rest[2..4], 16).unwrap_or(0);
                let b = u8::from_str_radix(&rest[4..6], 16).unwrap_or(255);
                ([r, g, b], 255)
            }
            8 => {
                let r = u8::from_str_radix(&rest[0..2], 16).unwrap_or(255);
                let g = u8::from_str_radix(&rest[2..4], 16).unwrap_or(0);
                let b = u8::from_str_radix(&rest[4..6], 16).unwrap_or(255);
                let a = u8::from_str_radix(&rest[6..8], 16).unwrap_or(255);
                ([r, g, b], a)
            }
            _ => ([255, 0, 255], 255),
        };
        return egui::Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a);
    }
    if let Some(inner) = s.strip_prefix("rgba(").and_then(|x| x.strip_suffix(')')) {
        let parts: Vec<_> = inner.split(',').map(|p| p.trim()).collect();
        if parts.len() >= 3 {
            let r: u8 = parts[0].parse().unwrap_or(255);
            let g: u8 = parts[1].parse().unwrap_or(0);
            let b: u8 = parts[2].parse().unwrap_or(255);
            let a_f: f64 = parts.get(3).and_then(|p| p.parse().ok()).unwrap_or(1.0);
            let a = (a_f.clamp(0.0, 1.0) * 255.0).round() as u8;
            return egui::Color32::from_rgba_unmultiplied(r, g, b, a);
        }
    }
    egui::Color32::from_rgb(255, 0, 255)
}

const DEAD_TABLE_COLUMNS: &[&str] = &["qual_pos", "qual_best", "gap_pole"];

/// Strip removed widget keys from a loaded config document (schema 2 presets).
/// Presentation prefs that should not live only under `garage.*` — otherwise
/// editing them in the garage profile leaves on-track stuck on defaults.
const SHARED_SECTION_KEYS: &[(&str, &str)] = &[("map", "car_label")];

fn value_nonempty_array(v: Option<&Value>) -> bool {
    v.and_then(|x| x.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false)
}

fn sanitize_loaded_config(doc: &mut Value) {
    if let Some(presets) = doc.get_mut("presets").and_then(|p| p.as_object_mut()) {
        for preset in presets.values_mut() {
            if let Some(config) = preset.get_mut("config") {
                sanitize_config_sections(config);
                promote_shared_garage_prefs(config);
            }
        }
    }
    hoist_driver_groups_to_doc(doc);
    hoist_lan_keys_to_doc(doc);
}

const LAN_APP_KEYS: &[&str] = &[
    "lan_telemetry_enabled",
    "lan_telemetry_port",
    "lan_telemetry_hz",
];

fn persist_lan_keys_to_doc(src: &Value, doc: &mut Value) {
    let Some(doc_obj) = doc.as_object_mut() else {
        return;
    };
    for key in LAN_APP_KEYS {
        if let Some(mut v) = src.get(*key).cloned() {
            if *key == "lan_telemetry_port" {
                if let Some(p) = v.as_u64().or_else(|| v.as_f64().map(|f| f.round() as u64)) {
                    v = json!(u64::from(crate::telemetry_lan::sanitize_lan_port(
                        p.clamp(1, 65535) as u16
                    )));
                }
            }
            doc_obj.insert((*key).to_string(), v);
        }
    }
}

fn inject_doc_lan_keys(cfg: &mut Value, doc: &Value) {
    let Some(cfg_obj) = cfg.as_object_mut() else {
        return;
    };
    for key in LAN_APP_KEYS {
        if let Some(v) = doc.get(*key) {
            cfg_obj.insert((*key).to_string(), v.clone());
        }
    }
}

fn strip_lan_keys_from_value(v: &mut Value) {
    let Some(obj) = v.as_object_mut() else {
        return;
    };
    for key in LAN_APP_KEYS {
        obj.remove(*key);
    }
    if let Some(garage) = obj.get_mut(GARAGE_KEY).and_then(|g| g.as_object_mut()) {
        for key in LAN_APP_KEYS {
            garage.remove(*key);
        }
        if garage.is_empty() {
            obj.remove(GARAGE_KEY);
        }
    }
}

fn strip_lan_keys_from_all_presets(doc: &mut Value) {
    let Some(presets) = doc.get_mut("presets").and_then(|p| p.as_object_mut()) else {
        return;
    };
    for preset in presets.values_mut() {
        if let Some(config) = preset.get_mut("config") {
            strip_lan_keys_from_value(config);
        }
    }
}

fn merge_hoisted_lan_value(slot: &mut Option<Value>, v: &Value, key: &str) {
    if key == "lan_telemetry_enabled" {
        if v.as_bool() == Some(true) {
            *slot = Some(Value::Bool(true));
        } else if slot.is_none() {
            *slot = Some(v.clone());
        }
    } else if slot.is_none() {
        *slot = Some(v.clone());
    }
}

/// Move LAN telemetry settings to the document root (shared across presets).
fn hoist_lan_keys_to_doc(doc: &mut Value) {
    let mut found: Vec<Option<Value>> = LAN_APP_KEYS.iter().map(|_| None).collect();
    for (i, key) in LAN_APP_KEYS.iter().enumerate() {
        if let Some(v) = doc.get(*key) {
            found[i] = Some(v.clone());
        }
    }
    if let Some(presets) = doc.get("presets").and_then(|p| p.as_object()) {
        for preset in presets.values() {
            let Some(config) = preset.get("config") else {
                continue;
            };
            for (i, key) in LAN_APP_KEYS.iter().enumerate() {
                if let Some(v) = config.get(*key) {
                    merge_hoisted_lan_value(&mut found[i], v, key);
                }
                if let Some(v) = config.get(GARAGE_KEY).and_then(|g| g.get(*key)) {
                    merge_hoisted_lan_value(&mut found[i], v, key);
                }
            }
        }
    }
    if let Some(obj) = doc.as_object_mut() {
        for (i, key) in LAN_APP_KEYS.iter().enumerate() {
            if let Some(mut v) = found[i].take() {
                if *key == "lan_telemetry_port" {
                    if let Some(p) = v.as_u64().or_else(|| v.as_f64().map(|f| f.round() as u64)) {
                        v = json!(u64::from(crate::telemetry_lan::sanitize_lan_port(
                            p.clamp(1, 65535) as u16
                        )));
                    }
                }
                obj.insert((*key).to_string(), v);
            }
        }
    }
    strip_lan_keys_from_all_presets(doc);
}

/// Inject document-root driver groups into a live/context CFG snapshot.
fn inject_doc_driver_groups(cfg: &mut Value, doc: &Value) {
    let groups = doc
        .get("driver_groups")
        .cloned()
        .unwrap_or_else(|| json!([]));
    if let Some(obj) = cfg.as_object_mut() {
        obj.insert("driver_groups".into(), groups);
    }
}

fn strip_driver_groups_from_value(v: &mut Value) {
    let Some(obj) = v.as_object_mut() else {
        return;
    };
    obj.remove("driver_groups");
    if let Some(garage) = obj.get_mut(GARAGE_KEY).and_then(|g| g.as_object_mut()) {
        garage.remove("driver_groups");
        if garage.is_empty() {
            obj.remove(GARAGE_KEY);
        }
    }
}

fn strip_driver_groups_from_all_presets(doc: &mut Value) {
    let Some(presets) = doc.get_mut("presets").and_then(|p| p.as_object_mut()) else {
        return;
    };
    for preset in presets.values_mut() {
        if let Some(config) = preset.get_mut("config") {
            strip_driver_groups_from_value(config);
        }
    }
}

/// Move driver groups to the document root (shared across all presets/profiles).
/// Collects legacy copies from preset race/garage configs, merges by name, then strips them.
fn hoist_driver_groups_to_doc(doc: &mut Value) {
    let mut chunks: Vec<Value> = Vec::new();
    if let Some(root) = doc.get("driver_groups").cloned() {
        if value_nonempty_array(Some(&root)) {
            chunks.push(root);
        }
    }
    if let Some(presets) = doc.get("presets").and_then(|p| p.as_object()) {
        for preset in presets.values() {
            let Some(config) = preset.get("config") else {
                continue;
            };
            if let Some(g) = config.get("driver_groups").cloned() {
                if value_nonempty_array(Some(&g)) {
                    chunks.push(g);
                }
            }
            if let Some(g) = config
                .get(GARAGE_KEY)
                .and_then(|garage| garage.get("driver_groups"))
                .cloned()
            {
                if value_nonempty_array(Some(&g)) {
                    chunks.push(g);
                }
            }
        }
    }

    let mut merged = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for chunk in chunks {
        for group in crate::driver_groups::normalize_driver_groups(&chunk) {
            let name = group
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.is_empty() || !seen.insert(name) {
                continue;
            }
            merged.push(group);
        }
    }

    if let Some(obj) = doc.as_object_mut() {
        obj.insert("driver_groups".into(), Value::Array(merged));
    }
    strip_driver_groups_from_all_presets(doc);
}

/// Lift garage-only copies of shared keys onto the race base when race has no
/// explicit value (fixes Dot number = Position in garage while on-track still
/// showed car numbers).
fn promote_shared_garage_prefs(config: &mut Value) {
    let Some(cfg_obj) = config.as_object_mut() else {
        return;
    };
    let Some(garage_val) = cfg_obj.get(GARAGE_KEY).cloned() else {
        return;
    };
    let Some(garage) = garage_val.as_object() else {
        return;
    };
    let mut changed = false;
    for &(section, key) in SHARED_SECTION_KEYS {
        let Some(val) = garage.get(section).and_then(|s| s.get(key)).cloned() else {
            continue;
        };
        let race_has = cfg_obj.get(section).and_then(|s| s.get(key)).is_some();
        if !race_has {
            let race_sec = cfg_obj
                .entry(section.to_string())
                .or_insert_with(|| json!({}));
            if let Some(obj) = race_sec.as_object_mut() {
                obj.insert(key.into(), val);
                changed = true;
            }
        }
    }
    if !changed {
        return;
    }
    // Drop promoted keys from the garage overlay so both profiles share one value.
    if let Some(garage_obj) = cfg_obj.get_mut(GARAGE_KEY).and_then(|v| v.as_object_mut()) {
        for &(section, key) in SHARED_SECTION_KEYS {
            if let Some(sec) = garage_obj.get_mut(section).and_then(|v| v.as_object_mut()) {
                sec.remove(key);
                if sec.is_empty() {
                    garage_obj.remove(section);
                }
            }
        }
        if garage_obj.is_empty() {
            cfg_obj.remove(GARAGE_KEY);
        }
    }
}

fn sanitize_config_sections(cfg: &mut Value) {
    for section in ["relative", "standings"] {
        if let Some(arr) = cfg
            .get_mut(section)
            .and_then(|s| s.get_mut("column_order"))
            .and_then(|v| v.as_array_mut())
        {
            arr.retain(|v| {
                v.as_str()
                    .map(|s| !DEAD_TABLE_COLUMNS.contains(&s))
                    .unwrap_or(true)
            });
        }
        normalize_table_row_counts(cfg, section);
    }
    strip_section_keys(cfg, "ers_hybrid", &["show_lap_energy", "label_lap"]);
    strip_section_keys(cfg, "inputs", &["show_handbrake", "show_steering_torque"]);
    strip_foreign_widget_keys(cfg);
}

/// Drop keys that do not belong on a widget (legacy defaults stamped every
/// section, so Standings Settings → Other used to list Dash controls).
fn strip_foreign_widget_keys(cfg: &mut Value) {
    let defaults = default_cfg();
    for section in WIDGET_KEYS {
        let Some(allowed) = defaults.get(*section).and_then(|v| v.as_object()) else {
            continue;
        };
        let extras = optional_section_keys(section);
        let Some(obj) = cfg.get_mut(*section).and_then(|v| v.as_object_mut()) else {
            continue;
        };
        obj.retain(|k, _| allowed.contains_key(k) || extras.contains(&k.as_str()));
    }
}

/// Schema-only keys users may have saved that are not always in DEFAULTS.
fn optional_section_keys(section: &str) -> &'static [&'static str] {
    match section {
        "relative" | "standings" => &["widths", "license_colors"],
        "laptime_log" => &["widths"],
        "radar" => &[
            "show_side_labels",
            "show_clear_timer",
            "side_proximity_color",
        ],
        _ => &[],
    }
}

/// Keep Relative / Standings row counts consistent.
/// Relative: on-screen total includes you → `rows == rows_ahead + rows_behind + 1`.
/// Standings: `rows == rows_ahead + rows_behind`.
fn normalize_table_row_counts(cfg: &mut Value, section: &str) {
    let Some(obj) = cfg.get_mut(section).and_then(|v| v.as_object_mut()) else {
        return;
    };
    let include_self = section == "relative";
    let ahead = obj
        .get("rows_ahead")
        .and_then(|v| v.as_f64())
        .unwrap_or(if section == "relative" { 3.0 } else { 4.0 })
        .max(0.0)
        .round() as i64;
    let behind = obj
        .get("rows_behind")
        .and_then(|v| v.as_f64())
        .unwrap_or(if section == "relative" { 3.0 } else { 5.0 })
        .max(0.0)
        .round() as i64;
    let neighbors = ahead.max(0) + behind.max(0);
    let stored_rows = obj
        .get("rows")
        .and_then(|v| v.as_f64())
        .map(|v| v.max(0.0).round() as i64);
    let (ahead, behind, total) = if include_self {
        // Old presets stored neighbor-only totals (`rows == ahead + behind`).
        // Treat that value as the desired on-screen total (including you) so
        // 10 + 5/5 becomes 10 + 5/4 instead of growing to 11.
        let total = match stored_rows {
            Some(r) if r == neighbors && r > 0 => r,
            Some(r) if r == neighbors + 1 => r,
            _ => neighbors + 1,
        }
        .max(1);
        let budget = total - 1;
        let a = ahead.max(0).min(budget);
        (a, budget - a, total)
    } else {
        (ahead.max(0), behind.max(0), neighbors.max(0))
    };
    obj.insert("rows_ahead".into(), json!(ahead));
    obj.insert("rows_behind".into(), json!(behind));
    obj.insert("rows".into(), json!(total));
}

fn strip_section_keys(cfg: &mut Value, section: &str, keys: &[&str]) {
    if let Some(obj) = cfg.get_mut(section).and_then(|v| v.as_object_mut()) {
        for key in keys {
            obj.remove(*key);
        }
    }
}

fn deep_merge(dst: &mut Value, src: &Value) {
    match (dst, src) {
        (Value::Object(d), Value::Object(s)) => {
            for (k, v) in s {
                match d.get_mut(k) {
                    Some(existing) => deep_merge(existing, v),
                    None => {
                        d.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (d, s) => *d = s.clone(),
    }
}

/// Keep only keys/values in `current` that differ from `defaults` (Python `diff_from_defaults`).
fn sparse_diff(defaults: &Value, current: &Value) -> Value {
    match (defaults, current) {
        (Value::Object(d), Value::Object(c)) => {
            let mut out = Map::new();
            for (k, cv) in c {
                match d.get(k) {
                    Some(dv) => {
                        let child = sparse_diff(dv, cv);
                        if child != Value::Null
                            && !(child.is_object() && child.as_object().unwrap().is_empty())
                        {
                            out.insert(k.clone(), child);
                        }
                    }
                    None => {
                        out.insert(k.clone(), cv.clone());
                    }
                }
            }
            Value::Object(out)
        }
        (d, c) if d == c => Value::Null,
        (_, c) => c.clone(),
    }
}

fn default_colors() -> Map<String, Value> {
    const PAIRS: &[(&str, &str)] = &[
        ("bg", "#1b1f26f2"),
        ("bg_top", "#1b1f26f2"),
        ("bg_bottom", "#0f1216f2"),
        ("border", "#ffffff28"),
        ("text", "#f4f6f8"),
        ("title", "#f4f6f8"),
        ("muted", "#8b93a1"),
        ("row_dim_text", "#5a616c"),
        ("header_bg", "#0b0e12bb"),
        ("cell_dark", "#0b0e12"),
        ("faster", "#46df7a"),
        ("slower", "#e23b3b"),
        ("track", "#262b34"),
        ("center", "#8b93a1"),
        ("fill", "#46df7a"),
        ("idle_bg", "#1f242c"),
        ("idle_text", "#9fb0a4"),
        ("flag_yellow", "#ffd23a"),
        ("flag_yellow_text", "#1a1400"),
        ("flag_black", "#0a0a0a"),
        ("flag_black_text", "#ffffff"),
        ("flag_green", "#46df7a"),
        ("flag_green_text", "#06210f"),
        ("flag_white_bg", "#eef1f4"),
        ("flag_white_text", "#14171c"),
        ("flag_red", "#d11f2d"),
        ("flag_red_text", "#ffffff"),
        ("flag_blue", "#2f6bd8"),
        ("flag_blue_text", "#ffffff"),
        ("flag_checker_bg", "#14171c"),
        ("flag_checker_text", "#f4f6f8"),
        ("flag_meatball", "#ff7a1a"),
        ("flag_meatball_text", "#1a0d00"),
        ("flag_furled", "#caa23a"),
        ("flag_furled_text", "#1a1400"),
        ("flag_dq", "#c0392b"),
        ("flag_dq_text", "#ffffff"),
        ("flag_debris", "#e0a72e"),
        ("flag_debris_text", "#1a1400"),
        ("flag_crossed", "#2a2f38"),
        ("flag_crossed_text", "#f4f6f8"),
        ("player_row", "#ff941670"),
        ("row_alt", "#ffffff01"),
        ("accent", "#e23b3b"),
        ("shift_green", "#46df7a"),
        ("shift_yellow", "#ffd23a"),
        ("shift_red", "#e23b3b"),
        ("shift_off", "#333a42"),
        ("shift_idle", "#ffffff18"),
        ("throttle", "#46df7a"),
        ("brake", "#e23b3b"),
        ("clutch", "#4a8cff"),
        ("abs", "#ffd23a"),
        ("ring_track", "#333a42"),
        ("pedal_track", "#333a42"),
        ("cell_border", "#ffffff20"),
        ("orange", "#ff9416"),
        ("warn", "#e0a93a"),
        ("gear", "#ffffff"),
        ("label", "#8b93a1"),
        ("value", "#f4f6f8"),
        ("irating_bg", "#0b0d11cc"),
        ("irating_border", "#ffffff20"),
        ("irating_text", "#f4f6f8"),
        ("irating_delta_up", "#46df7a"),
        ("irating_delta_down", "#e23b3b"),
        ("threat", "#ff505060"),
        ("lapped", "#2563eb60"),
        ("pit_row", "#6b728040"),
        ("inactive_row", "#6b728048"),
        ("speaking_row", "#22c55e50"),
        ("footer_bg", "#0f1216"),
        ("badge_player", "#ff9416"),
        ("badge_pit_bg", "#ebeef0"),
        ("badge_pit_text", "#141414"),
        ("badge_lap", "#7638c4"),
        ("badge_session_best", "#7638c4"),
        ("badge_session_best_text", "#ffffff"),
        ("session_best", "#c084fc"),
        ("badge_speaking_bg", "#22c55e"),
        ("badge_speaking_text", "#ffffff"),
        ("badge_speaking_border", "#ffffffcc"),
        ("badge_empty_border", "#ffffff28"),
        ("badge_empty_fill", "#00000078"),
        ("pro_name", "#f5c542"),
        ("pro_badge", "#f5c542"),
        ("strip_none", "#333a42"),
        ("strip_window", "#46df7a"),
        ("strip_now", "#ffd23a"),
        ("pill_open", "#46df7a"),
        ("pill_closed", "#6e747d"),
        ("pill_text", "#06210f"),
        ("add_text", "#f4f6f8"),
        ("gauge_fill", "#f4f6f8"),
        ("gauge_bg", "#0b0e12"),
        ("box_value", "#f4f6f8"),
        ("box_warn", "#e23b3b"),
        ("header", "#8b93a1"),
        ("asphalt", "#333a42"),
        ("outline", "#8b93a1"),
        ("infield", "#0f1216c8"),
    ];
    let mut colors = Map::new();
    for (k, v) in PAIRS {
        colors.insert((*k).into(), Value::String((*v).into()));
    }
    colors
}

/// Minimal defaults so widgets render without a full Python DEFAULTS dump.
/// `show` flags must match Python `config.DEFAULTS` so sparse preset merges work.
fn default_show(key: &str) -> bool {
    !matches!(
        key,
        "dash_v3"
            | "tire_panel"
            | "pit_board"
            | "weather_panel"
            | "leaderboard_strip"
            | "radio_tower"
            | "ers_hybrid"
            | "system_panel"
            | "pit_advisor"
            | "pace_caution"
    )
}

fn default_cfg() -> Value {
    let mut m = Map::new();
    for key in WIDGET_KEYS {
        let mut section = Map::new();
        // Shared chrome only — widget-specific keys go in the arms below so they
        // do not leak into every panel's Settings → Other list.
        section.insert("show".into(), Value::Bool(default_show(key)));
        section.insert("corner_radius_frac".into(), json!(0.0));
        section.insert("colors".into(), Value::Object(default_colors()));
        if !matches!(*key, "standings" | "relative" | "dash" | "dash_v3") {
            section.insert("panel_style".into(), Value::String("data".into()));
        }
        // Table / radar defaults (Python parity) so demo works without a full CFG dump.
        if *key == "relative" || *key == "standings" {
            section.insert(
                "rows_ahead".into(),
                json!(if *key == "relative" { 3 } else { 4 }),
            );
            section.insert(
                "rows_behind".into(),
                json!(if *key == "relative" { 3 } else { 5 }),
            );
            // Relative total includes you (ahead + self + behind); standings is ahead + behind.
            section.insert("rows".into(), json!(if *key == "relative" { 7 } else { 9 }));
            section.insert("center_on_player".into(), Value::Bool(true));
            section.insert("show_footer".into(), Value::Bool(true));
            section.insert("row_ease_tau".into(), json!(0.24));
            section.insert("fade_ease_tau".into(), json!(0.12));
            section.insert("row_height_px".into(), json!(28));
            section.insert("font_scale".into(), json!(0.48));
            section.insert("header_font_scale".into(), json!(1.0));
            section.insert("footer_font_scale".into(), json!(1.0));
            section.insert("alt_row_shading".into(), Value::Bool(true));
            section.insert("row_dividers".into(), Value::Bool(true));
            section.insert("name_font_bold".into(), Value::Bool(true));
            section.insert("gap_font_scale".into(), json!(1.12));
            section.insert("text_scale".into(), json!(1.0));
            section.insert("pit_mode".into(), Value::String("laps_since".into()));
            section.insert("show_irating_projection".into(), Value::Bool(false));
            section.insert("show_sr_projection".into(), Value::Bool(false));
            section.insert("irating_abbreviate".into(), Value::Bool(true));
            section.insert("irating_show_icon".into(), Value::Bool(false));
            section.insert(
                "column_order".into(),
                json!(["badge", "position", "name", "license", "irating", "gap"]),
            );
            section.insert("columns".into(), json!({ "stripe": true }));
            section.insert("widths".into(), json!({}));
            if *key == "relative" {
                section.insert("show_strategy_hints".into(), Value::Bool(true));
                section.insert("strategy_fuel_pct_thresh".into(), json!(0.18));
                section.insert("undercut_gap_max_s".into(), json!(12.0));
                section.insert("cover_gap_max_s".into(), json!(8.0));
                section.insert("pit_loss_seconds".into(), json!(25.0));
                if let Some(Value::Object(colors)) = section.get_mut("colors") {
                    colors.insert("undercut_row".into(), Value::String("#3aa0ff44".into()));
                    colors.insert("cover_row".into(), Value::String("#ff941644".into()));
                    colors.insert("undercut_gap".into(), Value::String("#3aa0ff".into()));
                    colors.insert("cover_gap".into(), Value::String("#ff9416".into()));
                    colors.insert("badge_undercut".into(), Value::String("#3aa0ff".into()));
                    colors.insert("badge_cover".into(), Value::String("#ff9416".into()));
                }
                section.insert(
                    "header".into(),
                    json!({"left": "sof", "center": "none", "right": "position"}),
                );
                section.insert(
                    "footer".into(),
                    json!({"left": "race_time", "center": "lap", "right": "incidents"}),
                );
                section.insert(
                    "header_icons".into(),
                    json!({"left": false, "center": false, "right": false}),
                );
                section.insert(
                    "footer_icons".into(),
                    json!({"left": false, "center": false, "right": false}),
                );
            }
            if *key == "standings" {
                section.insert("rows".into(), json!(9));
                section.insert("grow".into(), Value::Bool(true));
                section.insert("pin_podium".into(), Value::Bool(false));
                section.insert("title".into(), Value::String("Standings".into()));
                if let Some(Value::Object(colors)) = section.get_mut("colors") {
                    colors.insert("podium_separator".into(), Value::String("#22c55e".into()));
                }
                section.insert(
                    "header".into(),
                    json!({"left": "order_pill", "center": "title", "right": "count"}),
                );
                section.insert(
                    "footer".into(),
                    json!({"left": "track_temp", "center": "session_time", "right": "air_temp"}),
                );
                section.insert(
                    "header_icons".into(),
                    json!({"left": false, "center": false, "right": false}),
                );
                section.insert(
                    "footer_icons".into(),
                    json!({"left": false, "center": false, "right": false}),
                );
            }
        }
        if *key == "dash" {
            section.insert("show_shift_bar".into(), Value::Bool(true));
            section.insert("show_ring".into(), Value::Bool(true));
            section.insert("show_position".into(), Value::Bool(true));
            section.insert("show_flags".into(), Value::Bool(true));
            section.insert("start_go_text".into(), Value::String("GO".into()));
            section.insert("start_set_text".into(), Value::String("SET".into()));
            section.insert("start_ready_text".into(), Value::String("READY".into()));
            section.insert("show_delta_bar".into(), Value::Bool(false));
            section.insert("show_throttle".into(), Value::Bool(true));
            section.insert("show_brake".into(), Value::Bool(true));
            section.insert("show_clutch".into(), Value::Bool(false));
            section.insert("show_input_pct".into(), Value::Bool(true));
            section.insert("center_mode".into(), Value::String("ring".into()));
            section.insert("top_right".into(), Value::String("incidents".into()));
            section.insert("primary_left".into(), Value::String("lap_count".into()));
            section.insert("primary_right".into(), Value::String("speed".into()));
            section.insert("stat_left".into(), Value::String("tires".into()));
            section.insert("stat_right".into(), Value::String("fuel_stack".into()));
            section.insert("strip_left".into(), Value::String("air_temp".into()));
            section.insert("strip_center".into(), Value::String("track_temp".into()));
            section.insert("strip_right".into(), Value::String("last_lap".into()));
            section.insert("text_scale".into(), json!(1.0));
            section.insert("shift_blink".into(), Value::Bool(true));
            section.insert("shift_blink_hz".into(), json!(7.0));
            section.insert("shift_blink_pct".into(), json!(0.99));
            section.insert("shift_blink_max_sec".into(), json!(3.0));
            section.insert("shift_segments".into(), json!(20));
            section.insert("shift_red_frac".into(), json!(0.16));
            section.insert("shift_yellow_frac".into(), json!(0.24));
            section.insert("ring_segments".into(), json!(16));
            section.insert("delta_bar_range".into(), json!(1.0));
            section.insert("show_irating_projection".into(), Value::Bool(false));
            section.insert("show_sr_projection".into(), Value::Bool(false));
            section.insert("irating_abbreviate".into(), Value::Bool(true));
            section.insert("irating_show_icon".into(), Value::Bool(true));
        }
        if *key == "dash_v3" {
            section.insert("text_scale".into(), json!(1.0));
            section.insert("shift_blink".into(), Value::Bool(true));
            section.insert("shift_blink_hz".into(), json!(7.0));
            for (slot, default) in DASH_V3_SLOTS {
                section.insert((*slot).into(), Value::String((*default).into()));
            }
        }
        if *key == "flags" {
            section.insert("idle_text".into(), Value::String("TRACK CLEAR".into()));
            section.insert("show_incident_warning".into(), Value::Bool(true));
            section.insert("incident_warn_pct".into(), json!(80.0));
            section.insert("show_blue_detail".into(), Value::Bool(true));
            section.insert("show_pit_limiter".into(), Value::Bool(true));
            section.insert("show_finish_position".into(), Value::Bool(true));
        }
        if *key == "delta_bar" {
            section.insert("mode".into(), Value::String("session_best".into()));
            section.insert("range".into(), json!(1.0));
            section.insert("show_value".into(), Value::Bool(true));
        }
        if *key == "map" {
            section.insert("show_panel".into(), Value::Bool(false));
            section.insert("show_infield".into(), Value::Bool(true));
            section.insert("show_start_finish".into(), Value::Bool(true));
            section.insert("asphalt_width".into(), json!(12));
            section.insert("outline_width".into(), json!(6));
            section.insert("rotation".into(), json!(0));
            section.insert("mirror".into(), Value::Bool(false));
            section.insert("reverse_path".into(), Value::Bool(false));
            section.insert("dot_radius_frac".into(), json!(0.05));
            section.insert("other_dot_radius_frac".into(), json!(0.05));
            section.insert("pit_dot_opacity".into(), json!(0.45));
            section.insert("show_pit".into(), Value::Bool(true));
            section.insert("show_pit_blends".into(), Value::Bool(true));
            section.insert("show_pit_speed".into(), Value::Bool(true));
            section.insert("pit_lane_opacity".into(), json!(1.0));
            section.insert("car_label".into(), Value::String("number".into()));
            section.insert("show_traffic_markers".into(), Value::Bool(true));
            section.insert("marker_hold_seconds".into(), json!(0.75));
            section.insert("show_car_status".into(), Value::Bool(true));
            section.insert("show_drs_zones".into(), Value::Bool(false));
            section.insert("show_p2p_zones".into(), Value::Bool(false));
            section.insert("show_wind".into(), Value::Bool(true));
            section.insert("show_expanded_weather".into(), Value::Bool(false));
            section.insert("show_pace_safety_line".into(), Value::Bool(true));
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("player".into(), Value::String("#46df7a".into()));
                colors.insert("competitor".into(), Value::String("#b06bff".into()));
                colors.insert("lapped".into(), Value::String("#2563eb".into()));
                colors.insert("lapping".into(), Value::String("#ff5050".into()));
                colors.insert("pit_car".into(), Value::String("#6e747d".into()));
                colors.insert("pit".into(), Value::String("#ff4d4d".into()));
                colors.insert("pit_text".into(), Value::String("#ffffff".into()));
                colors.insert("pit_blend".into(), Value::String("#ffd23a".into()));
                colors.insert("pit_blend_out".into(), Value::String("#3aa0ff".into()));
                colors.insert("pace_car".into(), Value::String("#0b0e12".into()));
                colors.insert("pace_safety".into(), Value::String("#ff9416ee".into()));
                colors.insert("pit_exit_mark".into(), Value::String("#ffd23acc".into()));
                colors.insert("asphalt".into(), Value::String("#333a42".into()));
                colors.insert("outline".into(), Value::String("#8b93a1".into()));
                colors.insert("infield".into(), Value::String("#0f1216c8".into()));
                colors.insert("marker_leader".into(), Value::String("#ffd23a".into()));
                colors.insert("marker_ahead".into(), Value::String("#46df7a".into()));
                colors.insert("marker_behind".into(), Value::String("#ff5050".into()));
                colors.insert("marker_line".into(), Value::String("#ffffff40".into()));
                colors.insert("corner_text".into(), Value::String("#d6dce2".into()));
                colors.insert("speaking_ring".into(), Value::String("#46df7a".into()));
                colors.insert("speaking_glow".into(), Value::String("#46df7a55".into()));
                colors.insert("speaking_badge_bg".into(), Value::String("#22c55e".into()));
                colors.insert(
                    "speaking_badge_text".into(),
                    Value::String("#ffffff".into()),
                );
                colors.insert("status_pit".into(), Value::String("#ffd23a".into()));
                colors.insert("status_off".into(), Value::String("#ff5050".into()));
                colors.insert("status_garage".into(), Value::String("#8b93a1".into()));
                colors.insert("status_black".into(), Value::String("#1a1a1a".into()));
                colors.insert("status_meatball".into(), Value::String("#ff9416".into()));
                colors.insert("status_dq".into(), Value::String("#ff5050".into()));
                colors.insert("status_furled".into(), Value::String("#ffd23a".into()));
                colors.insert("drs_zone".into(), Value::String("#46df7a88".into()));
                colors.insert("p2p_zone".into(), Value::String("#3aa0ff88".into()));
                colors.insert("active_sector".into(), Value::String("#ffd23a66".into()));
                colors.insert("sector_line".into(), Value::String("#a78bfa".into()));
                colors.insert("sector_text".into(), Value::String("#c4b5fd".into()));
                colors.insert("wind".into(), Value::String("#9fd0ff".into()));
                colors.insert("wind_text".into(), Value::String("#eaf3ff".into()));
            }
            section.insert("show_sector_boundaries".into(), Value::Bool(true));
            section.insert("show_corners".into(), Value::Bool(true));
            section.insert("text_scale".into(), json!(1.0));
        }
        if *key == "radar" {
            section.insert("show_panel".into(), Value::Bool(false));
            section.insert("show_front".into(), Value::Bool(true));
            section.insert("show_rear".into(), Value::Bool(true));
            section.insert("side_proximity_color".into(), Value::Bool(true));
            section.insert("show_axis".into(), Value::Bool(true));
            section.insert("show_nose".into(), Value::Bool(true));
            section.insert("text_scale".into(), json!(1.0));
            section.insert("range_pct".into(), json!(0.03));
            section.insert("alongside_zone_pct".into(), json!(0.004));
            section.insert("side_span_pct".into(), json!(0.0045));
            section.insert("ease_side_tau".into(), json!(0.12));
            section.insert("ease_glow_tau".into(), json!(0.16));
            section.insert(
                "sizes".into(),
                json!({
                    "car_w": 0.36,
                    "car_h": 0.48,
                    "bar_h": 0.78,
                    "glow_w": 0.24,
                    "nose_len": 0.16
                }),
            );
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("car".into(), Value::String("#f4f6f8".into()));
                colors.insert("axis".into(), Value::String("#46df7a3a".into()));
                colors.insert("nose".into(), Value::String("#46df7ae6".into()));
                colors.insert("red".into(), Value::String("#ff2424".into()));
                colors.insert("yellow".into(), Value::String("#ffe033".into()));
            }
        }
        if *key == "radio_tower" {
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("RADIO".into()));
            section.insert("show_position".into(), Value::Bool(true));
            section.insert("show_car_number".into(), Value::Bool(true));
            section.insert("show_name".into(), Value::Bool(true));
            section.insert("show_country".into(), Value::Bool(false));
            section.insert("highlight_player".into(), Value::Bool(true));
            section.insert("text_scale".into(), json!(1.0));
            section.insert("row_height_px".into(), json!(0));
            section.insert("panel_opacity".into(), json!(1.0));
        }
        if *key == "fuel_calc" {
            section.insert("title".into(), Value::String("FUEL CALCULATOR".into()));
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("show_pill".into(), Value::Bool(true));
            section.insert("show_add".into(), Value::Bool(true));
            section.insert("show_gauge".into(), Value::Bool(true));
            section.insert("show_stats".into(), Value::Bool(true));
            section.insert("show_strip".into(), Value::Bool(true));
            section.insert("show_time".into(), Value::Bool(true));
            section.insert("show_laps".into(), Value::Bool(true));
            section.insert("show_live_burn".into(), Value::Bool(false));
            section.insert("show_tank_pct".into(), Value::Bool(false));
            section.insert("show_low_fuel_alert".into(), Value::Bool(true));
            section.insert("show_pit_compare".into(), Value::Bool(true));
            section.insert("history_laps".into(), json!(10));
            section.insert("green_history_laps".into(), json!(5));
            section.insert("fuel_ema_alpha".into(), json!(0.35));
            section.insert("pit_loss_seconds".into(), json!(25.0));
            section.insert("low_fuel_laps_threshold".into(), json!(2.0));
            section.insert("low_fuel_time_threshold".into(), json!(120.0));
            section.insert("row_height_px".into(), json!(28));
            section.insert("max_row_height_frac".into(), json!(0.14));
            section.insert("stats_header_font_scale".into(), json!(1.0));
            section.insert("stats_row_font_scale".into(), json!(1.0));
            section.insert("row_dividers".into(), Value::Bool(true));
        }
        if *key == "inputs" {
            section.insert("history_seconds".into(), json!(6.0));
            section.insert("show_throttle".into(), Value::Bool(true));
            section.insert("show_brake".into(), Value::Bool(true));
            section.insert("show_clutch".into(), Value::Bool(false));
            section.insert("show_steering".into(), Value::Bool(false));
            section.insert("show_shift_markers".into(), Value::Bool(false));
            section.insert("show_brake_threshold".into(), Value::Bool(false));
            section.insert("brake_threshold".into(), json!(85));
            section.insert("show_label".into(), Value::Bool(true));
            section.insert("show_graph".into(), Value::Bool(true));
            section.insert("show_bars".into(), Value::Bool(true));
            section.insert("show_gauge".into(), Value::Bool(true));
            section.insert("label_text".into(), Value::String("TELEMETRY".into()));
            section.insert("line_width".into(), json!(2.4));
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("accent".into(), Value::String("#e23b3b".into()));
                colors.insert("label".into(), Value::String("#cdd3db".into()));
                colors.insert("graph_bg".into(), Value::String("#0b0d11".into()));
                colors.insert("grid".into(), Value::String("#ffffff14".into()));
                colors.insert("throttle".into(), Value::String("#46df7a".into()));
                colors.insert("brake".into(), Value::String("#e23b3b".into()));
                colors.insert("clutch".into(), Value::String("#3aa0ff".into()));
                colors.insert("steering".into(), Value::String("#c08bff".into()));
                colors.insert("brake_abs".into(), Value::String("#ffd23a".into()));
                colors.insert("brake_over".into(), Value::String("#ff7a1a".into()));
                colors.insert("threshold".into(), Value::String("#ffffff66".into()));
                colors.insert("bar_track".into(), Value::String("#262b34".into()));
                colors.insert("gauge_bg".into(), Value::String("#0b0d11".into()));
                colors.insert("gauge_ring".into(), Value::String("#333a42".into()));
            }
        }
        if *key == "pit_board" {
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("PIT SERVICES".into()));
            section.insert("show_pit_banner".into(), Value::Bool(true));
            section.insert(
                "pit_banner_text".into(),
                Value::String("PIT STOP ACTIVE".into()),
            );
            section.insert("show_compound".into(), Value::Bool(true));
            section.insert("show_fast_repairs".into(), Value::Bool(true));
            section.insert("show_pressures".into(), Value::Bool(false));
            section.insert("row_dividers".into(), Value::Bool(true));
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("checked".into(), Value::String("#46df7a".into()));
            }
        }
        if *key == "tire_panel" {
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("TIRES".into()));
            section.insert("show_wear".into(), Value::Bool(true));
            section.insert("show_temp".into(), Value::Bool(true));
            section.insert("show_pressure".into(), Value::Bool(false));
            section.insert("warn_wear_pct".into(), json!(30.0));
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("wear".into(), Value::String("#46df7a".into()));
                colors.insert("warn".into(), Value::String("#ff9416".into()));
                colors.insert("temp_cold".into(), Value::String("#5aa9ff".into()));
                colors.insert("temp_hot".into(), Value::String("#ff9416".into()));
                colors.insert("bar_bg".into(), Value::String("#262b34".into()));
                colors.insert("header".into(), Value::String("#8b93a1".into()));
            }
        }
        if *key == "weather_panel" {
            section.insert("panel_style".into(), Value::String("data".into()));
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("WEATHER".into()));
            section.insert("show_skies".into(), Value::Bool(true));
            section.insert("show_rain".into(), Value::Bool(true));
            section.insert("show_temps".into(), Value::Bool(true));
            section.insert("show_wind".into(), Value::Bool(true));
        }
        if *key == "system_panel" {
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("SYSTEM".into()));
            section.insert("show_cpu".into(), Value::Bool(true));
            section.insert("show_mem".into(), Value::Bool(true));
            section.insert("show_gpu".into(), Value::Bool(true));
            section.insert("show_fps".into(), Value::Bool(true));
            section.insert("show_network".into(), Value::Bool(true));
            section.insert("show_ffb".into(), Value::Bool(true));
            section.insert("show_process_breakdown".into(), Value::Bool(true));
            section.insert("show_subtask_iracing".into(), Value::Bool(true));
            section.insert("show_subtask_overlays".into(), Value::Bool(true));
            section.insert("show_subtask_music".into(), Value::Bool(false));
            section.insert("show_icons".into(), Value::Bool(false));
            section.insert("panel_opacity".into(), json!(1.0));
        }
        if *key == "pace_caution" {
            section.insert("panel_style".into(), Value::String("data".into()));
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("PACE".into()));
            section.insert("show_delta".into(), Value::Bool(true));
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("warn".into(), Value::String("#ffd23a".into()));
            }
        }
        if *key == "ers_hybrid" {
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("HYBRID".into()));
            section.insert("empty_text".into(), Value::String("No hybrid data".into()));
            section.insert("show_battery".into(), Value::Bool(true));
            section.insert("show_boost".into(), Value::Bool(true));
            section.insert("show_p2p".into(), Value::Bool(true));
            section.insert("label_battery".into(), Value::String("ERS".into()));
            section.insert("label_boost".into(), Value::String("BOOST".into()));
            section.insert("label_p2p".into(), Value::String("P2P".into()));
        }
        if *key == "leaderboard_strip" {
            section.insert("rows".into(), json!(10));
            section.insert("show_position".into(), Value::Bool(true));
            section.insert("show_car_number".into(), Value::Bool(true));
            section.insert("show_name".into(), Value::Bool(false));
            section.insert("show_gap".into(), Value::Bool(false));
            section.insert("show_lap".into(), Value::Bool(false));
            section.insert("show_mph".into(), Value::Bool(false));
            section.insert("highlight_player".into(), Value::Bool(true));
            section.insert("row_height_px".into(), json!(28));
            section.insert("max_row_height_frac".into(), json!(0.14));
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("pylon_bg".into(), Value::String("#000000".into()));
                colors.insert("digit".into(), Value::String("#ff9416".into()));
                colors.insert("player".into(), Value::String("#ffffff".into()));
            }
        }
        if *key == "laptime_log" {
            section.insert("rows".into(), json!(8));
            section.insert("show_header".into(), Value::Bool(true));
            section.insert("delta_mode".into(), Value::String("previous".into()));
            section.insert("temp_icon".into(), Value::Bool(true));
            section.insert("alt_row_shading".into(), Value::Bool(true));
            section.insert("row_dividers".into(), Value::Bool(true));
            section.insert("row_height_px".into(), json!(28));
            section.insert("font_scale".into(), json!(0.48));
            section.insert("header_font_scale".into(), json!(1.0));
            section.insert("text_scale".into(), json!(1.0));
            section.insert("max_row_height_frac".into(), json!(0.14));
            section.insert(
                "column_order".into(),
                json!(["lap", "time", "delta", "temp"]),
            );
            if let Some(Value::Object(colors)) = section.get_mut("colors") {
                colors.insert("faster".into(), Value::String("#46df7a".into()));
                colors.insert("slower".into(), Value::String("#e23b3b".into()));
                colors.insert("header".into(), Value::String("#8b93a1".into()));
            }
        }
        if *key == "sector_timing" {
            section.insert("sectors".into(), json!(3));
            section.insert("show_sector_delta".into(), Value::Bool(false));
            section.insert("show_predicted_lap".into(), Value::Bool(false));
            section.insert("highlight_active_sector_on_map".into(), Value::Bool(false));
            section.insert("text_scale".into(), json!(1.0));
            section.insert("row_height_px".into(), json!(28));
            section.insert("max_row_height_frac".into(), json!(0.14));
        }
        if *key == "lap_compare" {
            section.insert("reference_mode".into(), Value::String("race_best".into()));
            section.insert("review_top3".into(), Value::String("-1".into()));
            section.insert("show_steer_delta".into(), Value::Bool(true));
            section.insert("show_top3".into(), Value::Bool(true));
            section.insert("show_graph".into(), Value::Bool(true));
            section.insert("show_brake_markers".into(), Value::Bool(true));
            section.insert("show_lift_markers".into(), Value::Bool(true));
            section.insert("max_turns".into(), json!(6));
            section.insert("alt_row_shading".into(), Value::Bool(true));
        }
        if *key == "pit_advisor" {
            section.insert("show_title".into(), Value::Bool(true));
            section.insert("title".into(), Value::String("PIT ENGINEER".into()));
            section.insert("show_only_when_actionable".into(), Value::Bool(true));
            section.insert("pit_loss_seconds".into(), json!(25.0));
            section.insert("caution_pit_loss_factor".into(), json!(0.4));
            section.insert("undercut_gap_max_s".into(), json!(12.0));
            section.insert("cover_gap_max_s".into(), json!(8.0));
            section.insert("low_fuel_laps_threshold".into(), json!(2.0));
            section.insert("race_tire_sets_total".into(), json!(3));
            section.insert("tire_sets_reserve".into(), json!(1));
            section.insert("min_stint_laps".into(), json!(3.0));
            section.insert("legal_fuel_buffer_l".into(), json!(0.5));
            section.insert("caution_fuel_multiplier".into(), json!(0.55));
            section.insert("track_wetness_tire_suppress".into(), json!(40.0));
            section.insert("opponent_stint_due_laps".into(), json!(18));
            section.insert("opponent_splash_pit_max_s".into(), json!(12.0));
            section.insert("final_laps_optional_suppress".into(), Value::Bool(true));
            section.insert("show_field_context".into(), Value::Bool(true));
            section.insert("show_tire_inventory".into(), Value::Bool(false));
            section.insert("fuel_mass_laptime_s_per_l".into(), json!(0.02));
            section.insert("fuel_fill_rate_lps".into(), json!(2.2));
            section.insert("tire_change_4t_s".into(), json!(12.0));
            section.insert("tire_change_2t_s".into(), json!(8.0));
            section.insert("pace_window_laps".into(), json!(6));
            section.insert("fcy_horizon_laps".into(), json!(5.0));
        }
        m.insert((*key).into(), Value::Object(section));
    }
    m.insert("start_overlay_on_launch".into(), Value::Bool(false));
    m.insert("check_updates_on_launch".into(), Value::Bool(true));
    m.insert("start_at_login".into(), Value::Bool(false));
    m.insert("close_settings_to_tray".into(), Value::Bool(true));
    m.insert("lan_telemetry_enabled".into(), Value::Bool(false));
    m.insert(
        "lan_telemetry_port".into(),
        json!(gridglance_ipc::DEFAULT_LAN_TELEMETRY_PORT),
    );
    m.insert("lan_telemetry_hz".into(), json!(15));
    m.insert("upload_race_laps".into(), Value::Bool(false));
    m.insert("driver_groups".into(), json!([]));
    m.insert("units".into(), Value::String("imperial".into()));
    m.insert("text_scale".into(), json!(1.20));
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_removed_keys() {
        let mut cfg = json!({
            "relative": {
                "column_order": ["position", "qual_pos", "gap"]
            },
            "ers_hybrid": { "show_lap_energy": true, "label_lap": "LAP" },
            "inputs": { "show_handbrake": true }
        });
        sanitize_config_sections(&mut cfg);
        let cols = cfg["relative"]["column_order"].as_array().unwrap();
        assert_eq!(cols.len(), 2);
        assert!(cfg["ers_hybrid"].get("show_lap_energy").is_none());
        assert!(cfg["inputs"].get("show_handbrake").is_none());
    }

    #[test]
    fn widget_defaults_do_not_leak_dash_keys() {
        let cfg = default_cfg();
        let standings = cfg["standings"].as_object().unwrap();
        for foreign in [
            "show_shift_bar",
            "center_mode",
            "idle_text",
            "delta_bar_range",
            "show_throttle",
            "start_go_text",
        ] {
            assert!(
                !standings.contains_key(foreign),
                "standings should not default {foreign}"
            );
        }
        assert!(cfg["dash"]["show_shift_bar"].as_bool().unwrap());
        assert_eq!(cfg["flags"]["idle_text"], "TRACK CLEAR");
    }

    #[test]
    fn sanitize_strips_foreign_widget_keys() {
        let mut cfg = json!({
            "standings": {
                "show": true,
                "show_shift_bar": true,
                "center_mode": "ring",
                "idle_text": "TRACK CLEAR",
                "rows_ahead": 4,
                "rows_behind": 5
            }
        });
        sanitize_config_sections(&mut cfg);
        let s = cfg["standings"].as_object().unwrap();
        assert!(s.get("show_shift_bar").is_none());
        assert!(s.get("center_mode").is_none());
        assert!(s.get("idle_text").is_none());
        assert!(s.get("rows_ahead").is_some());
    }

    #[test]
    fn relative_rows_total_includes_player() {
        // Old linked form: rows == ahead + behind (forgot self) → keep total, fix split.
        let mut cfg = json!({
            "relative": {
                "rows": 10,
                "rows_ahead": 5,
                "rows_behind": 5
            }
        });
        sanitize_config_sections(&mut cfg);
        assert_eq!(cfg["relative"]["rows"], 10);
        assert_eq!(cfg["relative"]["rows_ahead"], 5);
        assert_eq!(cfg["relative"]["rows_behind"], 4);

        // Already includes self: leave 5/5 with total 11 alone.
        let mut cfg = json!({
            "relative": {
                "rows": 11,
                "rows_ahead": 5,
                "rows_behind": 5
            }
        });
        sanitize_config_sections(&mut cfg);
        assert_eq!(cfg["relative"]["rows"], 11);
        assert_eq!(cfg["relative"]["rows_ahead"], 5);
        assert_eq!(cfg["relative"]["rows_behind"], 5);
    }

    #[test]
    fn parse_hex8() {
        let c = parse_color_str("#46df7aff");
        assert_eq!(c.r(), 0x46);
        assert_eq!(c.g(), 0xdf);
        assert_eq!(c.b(), 0x7a);
    }

    #[test]
    fn merge_preserves_nested() {
        let mut a = json!({"flags": {"show": true, "colors": {"text": "#fff"}}});
        deep_merge(&mut a, &json!({"flags": {"show": false}}));
        assert_eq!(a["flags"]["show"], false);
        assert_eq!(a["flags"]["colors"]["text"], "#fff");
    }

    #[test]
    fn sparse_preset_merge_matches_python_show_semantics() {
        let mut cfg = default_cfg();
        // Sparse patch: hide dash (diff from DEFAULTS). weather_panel omitted —
        // must stay false like Python DEFAULTS, not flip true.
        deep_merge(
            &mut cfg,
            &json!({
                "dash": { "show": false },
                "map": { "show": true },
            }),
        );
        let oc = OverlayConfig {
            cfg,
            doc: json!({}),
            generation: 0,
            active_preset: "Default".into(),
        };
        assert!(!oc.widget_shown("dash"));
        assert!(oc.widget_shown("map"));
        assert!(!oc.widget_shown("weather_panel"));
        assert!(!oc.widget_shown("pit_advisor"));
        assert!(oc.widget_shown("standings")); // Python default true, not patched
    }

    #[test]
    fn sparse_diff_drops_equal_leaves() {
        let defaults = json!({"a": 1, "b": {"c": true, "d": 2}});
        let current = json!({"a": 1, "b": {"c": false, "d": 2}, "e": 9});
        let diff = sparse_diff(&defaults, &current);
        assert_eq!(diff, json!({"b": {"c": false}, "e": 9}));
    }

    #[test]
    fn garage_context_merges_sparse_over_race() {
        let mut oc = OverlayConfig::default();
        oc.doc["presets"]["Default"]["config"] = json!({
            "units": "metric",
            "garage": { "units": "imperial", "dash": { "show": false } }
        });
        oc.set_active_preset("Default").unwrap();
        assert_eq!(oc.context_cfg(ConfigContext::Race)["units"], "metric");
        let garage = oc.context_cfg(ConfigContext::Garage);
        assert_eq!(garage["units"], "imperial");
        assert_eq!(garage["dash"]["show"], false);
    }

    #[test]
    fn hoist_driver_groups_to_document_root() {
        let mut doc = json!({
            "schema": 2,
            "active_preset": "Default",
            "presets": {
                "Default": {
                    "config": {
                        "garage": {
                            "driver_groups": [{
                                "name": "802",
                                "icon": "league",
                                "color": "#5bb8ff",
                                "members": [{ "name": "Test Driver", "aliases": [] }]
                            }]
                        }
                    },
                    "default": true
                },
                "Racing": {
                    "config": {
                        "driver_groups": [{
                            "name": "Friends",
                            "icon": "flag",
                            "color": "#ff0000",
                            "members": [{ "name": "Other Driver", "aliases": [] }]
                        }]
                    }
                }
            }
        });
        sanitize_loaded_config(&mut doc);
        assert_eq!(doc["driver_groups"][0]["name"], "802");
        assert_eq!(doc["driver_groups"][1]["name"], "Friends");
        assert!(doc["presets"]["Default"]["config"]
            .get("garage")
            .and_then(|g| g.get("driver_groups"))
            .is_none());
        assert!(doc["presets"]["Racing"]["config"]
            .get("driver_groups")
            .is_none());

        let mut oc = OverlayConfig {
            cfg: default_cfg(),
            doc: doc.clone(),
            generation: 0,
            active_preset: "Default".into(),
        };
        oc.apply_context(ConfigContext::Race);
        assert_eq!(oc.cfg["driver_groups"][0]["name"], "802");
        oc.set_active_preset("Racing").unwrap();
        oc.apply_context(ConfigContext::Garage);
        // Same app-wide groups after preset / profile switch.
        assert_eq!(oc.driver_groups_value()[0]["name"], "802");
        assert_eq!(oc.cfg["driver_groups"][1]["name"], "Friends");
    }

    #[test]
    fn sync_preset_does_not_store_driver_groups() {
        let mut oc = OverlayConfig::default();
        oc.set_driver_groups(json!([{
            "name": "802",
            "icon": "league",
            "color": "#5bb8ff",
            "members": []
        }]));
        oc.sync_active_preset_config();
        assert_eq!(oc.doc["driver_groups"][0]["name"], "802");
        assert!(oc.doc["presets"]["Default"]["config"]
            .get("driver_groups")
            .is_none());
    }

    #[test]
    fn lan_keys_survive_garage_and_race_reload() {
        let mut oc = OverlayConfig::default();
        oc.apply_cfg_patch(&json!({
            "lan_telemetry_enabled": true,
            "lan_telemetry_port": 19848,
            "lan_telemetry_hz": 20
        }));
        oc.apply_context(ConfigContext::Garage);
        assert_eq!(oc.cfg["lan_telemetry_enabled"], true);
        oc.apply_context(ConfigContext::Race);
        assert_eq!(oc.cfg["lan_telemetry_enabled"], true);
        assert_eq!(oc.cfg["lan_telemetry_hz"], 20);
        assert_eq!(oc.doc["lan_telemetry_enabled"], true);
        oc.sync_active_preset_config();
        assert!(oc.doc["presets"]["Default"]["config"]
            .get("lan_telemetry_enabled")
            .is_none());
        assert_eq!(oc.doc["lan_telemetry_enabled"], true);
    }

    #[test]
    fn hoist_lan_keys_from_garage_overlay() {
        let mut doc = json!({
            "schema": 2,
            "active_preset": "Default",
            "presets": {
                "Default": {
                    "config": {
                        "garage": {
                            "lan_telemetry_enabled": true,
                            "lan_telemetry_hz": 12
                        }
                    },
                    "default": true
                }
            }
        });
        sanitize_loaded_config(&mut doc);
        assert_eq!(doc["lan_telemetry_enabled"], true);
        assert_eq!(doc["lan_telemetry_hz"], 12);
        assert!(doc["presets"]["Default"]["config"]
            .get("garage")
            .and_then(|g| g.get("lan_telemetry_enabled"))
            .is_none());
    }

    #[test]
    fn promote_garage_only_car_label_onto_race_base() {
        let mut doc = json!({
            "schema": 2,
            "active_preset": "Default",
            "presets": {
                "Default": {
                    "config": {
                        "garage": { "map": { "car_label": "position" } }
                    },
                    "default": true
                }
            }
        });
        sanitize_loaded_config(&mut doc);
        assert_eq!(
            doc["presets"]["Default"]["config"]["map"]["car_label"],
            "position"
        );
        assert!(doc["presets"]["Default"]["config"]
            .get("garage")
            .and_then(|g| g.get("map"))
            .and_then(|m| m.get("car_label"))
            .is_none());
        let race = OverlayConfig::cfg_from_doc(&doc, "Default", ConfigContext::Race);
        assert_eq!(race["map"]["car_label"], "position");
    }

    #[test]
    fn write_shared_car_label_updates_race_base_from_garage() {
        let mut oc = OverlayConfig::default();
        oc.apply_context(ConfigContext::Garage);
        oc.write_shared_section_key("map", "car_label", json!("position"));
        assert_eq!(oc.cfg["map"]["car_label"], "position");
        assert_eq!(
            oc.context_cfg(ConfigContext::Race)["map"]["car_label"],
            "position"
        );
    }

    #[test]
    fn garage_widget_overrides_survive_race_reload() {
        let mut oc = OverlayConfig::default();
        oc.apply_context(ConfigContext::Garage);
        // Live edit while in garage (as Settings apply_cfg_patch would).
        if let Some(dash) = oc.cfg.get_mut("dash").and_then(|v| v.as_object_mut()) {
            dash.insert("show".into(), json!(false));
            dash.insert("show_clutch".into(), json!(true));
        }
        oc.sync_active_preset_for_context(ConfigContext::Garage);
        // Simulate leaving garage: reload race, then come back.
        oc.apply_context(ConfigContext::Race);
        assert_ne!(
            oc.cfg["dash"]["show_clutch"],
            json!(true),
            "race profile should not keep garage-only clutch"
        );
        oc.apply_context(ConfigContext::Garage);
        assert_eq!(oc.cfg["dash"]["show"], false);
        assert_eq!(oc.cfg["dash"]["show_clutch"], true);
    }

    #[test]
    fn default_preset_is_unique() {
        let mut oc = OverlayConfig::default();
        oc.create_preset("Alt").unwrap();
        oc.set_default_preset("Alt").unwrap();
        assert_eq!(oc.default_preset().as_deref(), Some("Alt"));
        assert_eq!(oc.doc["presets"]["Default"]["default"], false);
        assert_eq!(oc.doc["presets"]["Alt"]["default"], true);
    }

    #[test]
    fn import_export_round_trip_forces_import_non_default() {
        let mut oc = OverlayConfig::default();
        oc.doc["presets"]["Default"]["default"] = json!(true);
        let payload = oc.export_preset_value("Default").unwrap();
        let mut next = OverlayConfig::default();
        next.import_preset_value("Imported", &payload, false)
            .unwrap();
        assert!(next.doc["presets"]["Imported"].get("config").is_some());
        assert_eq!(next.doc["presets"]["Imported"]["default"], false);
    }

    #[test]
    fn garage_layout_stores_sparse_delta() {
        let mut oc = OverlayConfig::default();
        let race = json!({"dash": [1, 2, 3, 4], "map": [5, 6, 7, 8]});
        let garage = json!({"dash": [9, 2, 3, 4], "map": [5, 6, 7, 8]});
        oc.store_active_layout_doc(ConfigContext::Race, race);
        oc.store_active_layout_doc(ConfigContext::Garage, garage);
        assert_eq!(
            oc.doc["presets"]["Default"]["layout_garage"],
            json!({"dash": [9, 2, 3, 4]})
        );
        assert_eq!(
            oc.active_layout_doc(ConfigContext::Garage)["dash"],
            json!([9, 2, 3, 4])
        );
    }

    #[test]
    fn garage_layout_promotes_missing_race_keys() {
        let mut oc = OverlayConfig::default();
        oc.store_active_layout_doc(ConfigContext::Race, json!({"dash": [1, 2, 3, 4]}));
        oc.store_active_layout_doc(
            ConfigContext::Garage,
            json!({
                "dash": [1, 2, 3, 4],
                "pace_caution": [10, 20, 400, 90]
            }),
        );
        assert_eq!(
            oc.doc["presets"]["Default"]["layout"]["pace_caution"],
            json!([10, 20, 400, 90])
        );
        // No garage delta for a key that matches the promoted race entry.
        assert!(oc.doc["presets"]["Default"]["layout_garage"]
            .get("pace_caution")
            .is_none());
    }

    fn hide(cfg: &mut OverlayConfig, key: &str) {
        cfg.cfg[key]["show"] = json!(false);
    }

    #[test]
    fn telem_needs_skips_air_temp_when_not_displayed() {
        let mut cfg = OverlayConfig::default();
        hide(&mut cfg, "dash");
        hide(&mut cfg, "standings");
        hide(&mut cfg, "weather_panel");
        cfg.cfg["map"]["show_wind"] = json!(false);
        cfg.cfg["laptime_log"]["column_order"] = json!(["lap", "time", "delta"]);
        let n = cfg.telem_needs();
        assert!(!n.air_temp);
        assert!(!n.track_temp);
        assert!(!n.weather);
    }

    #[test]
    fn telem_needs_default_shows_air_temp() {
        let n = OverlayConfig::default().telem_needs();
        assert!(n.air_temp);
        assert!(n.track_temp);
        assert!(!n.pit_advisor);
        assert!(!n.sys);
        assert!(!n.radio);
        assert!(n.fuel);
        assert!(n.lap_log);
        assert!(n.lap_log_temp);
        assert!(n.lap_compare);
        assert!(n.session_laps);
        assert!(!n.pit_stops);
        assert!(!n.leaderboard);
    }

    #[test]
    fn telem_needs_skips_fuel_when_widget_off() {
        let mut cfg = OverlayConfig::default();
        hide(&mut cfg, "fuel_calc");
        hide(&mut cfg, "pit_advisor");
        let n = cfg.telem_needs();
        assert!(
            !n.fuel,
            "relative strategy hints must not keep fuel calc running"
        );
        assert!(!n.pit_advisor);
        assert!(!n.pit_loss);
    }

    #[test]
    fn telem_needs_skips_lap_save_without_compare_or_upload() {
        let mut cfg = OverlayConfig::default();
        hide(&mut cfg, "lap_compare");
        cfg.cfg["upload_race_laps"] = json!(false);
        let n = cfg.telem_needs();
        assert!(!n.lap_compare);
        assert!(!n.session_laps);
    }

    #[test]
    fn telem_needs_skips_other_widgets_when_off() {
        let mut cfg = OverlayConfig::default();
        hide(&mut cfg, "relative");
        hide(&mut cfg, "standings");
        hide(&mut cfg, "radar");
        hide(&mut cfg, "sector_timing");
        hide(&mut cfg, "lap_compare");
        hide(&mut cfg, "laptime_log");
        hide(&mut cfg, "system_panel");
        hide(&mut cfg, "delta_bar");
        hide(&mut cfg, "flags");
        hide(&mut cfg, "leaderboard_strip");
        cfg.cfg["dash"]["show_delta_bar"] = json!(false);
        cfg.cfg["upload_race_laps"] = json!(false);
        let n = cfg.telem_needs();
        assert!(!n.relative);
        assert!(!n.standings);
        assert!(!n.leaderboard);
        assert!(!n.radar);
        assert!(!n.pit_stops);
        assert!(!n.sector);
        assert!(!n.lap_compare);
        assert!(!n.lap_log);
        assert!(!n.session_laps);
        assert!(!n.sys);
        assert!(!n.delta);
        assert!(!n.flags);
        assert!(n.dash);
        assert!(n.map);
    }

    #[test]
    fn dash_v3_enables_fuel_relative_delta_and_track_temp() {
        let mut cfg = OverlayConfig::default();
        hide(&mut cfg, "dash");
        hide(&mut cfg, "relative");
        hide(&mut cfg, "fuel_calc");
        hide(&mut cfg, "pit_advisor");
        hide(&mut cfg, "delta_bar");
        hide(&mut cfg, "weather_panel");
        hide(&mut cfg, "standings");
        hide(&mut cfg, "laptime_log");
        cfg.cfg["dash_v3"]["show"] = json!(true);
        let n = cfg.telem_needs();
        assert!(n.dash);
        assert!(n.fuel);
        assert!(n.relative);
        assert!(n.delta);
        assert!(n.track_temp);
        assert!(n.standings_order());
    }

    #[test]
    fn dash_v3_air_temp_slot_requests_air_temp() {
        let mut cfg = OverlayConfig::default();
        hide(&mut cfg, "dash");
        hide(&mut cfg, "standings");
        hide(&mut cfg, "weather_panel");
        cfg.cfg["map"]["show_wind"] = json!(false);
        cfg.cfg["laptime_log"]["column_order"] = json!(["lap", "time", "delta"]);
        cfg.cfg["dash_v3"]["show"] = json!(true);
        cfg.cfg["dash_v3"]["header_1"] = json!("air_temp");
        let n = cfg.telem_needs();
        assert!(n.air_temp);
        assert!(cfg.uses_metric("air_temp"));
    }
}
