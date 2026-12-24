//! Dash v3 — wheel-housing dash with shift LEDs, flag LEDs, and SDK readouts.

use super::WidgetCtx;
use crate::chrome::full_rect;
use crate::config::OverlayConfig;
use crate::telemetry::TelemetryFrame;
use egui::{Color32, FontFamily, FontId, Pos2, Rect, Stroke, Ui, Vec2};

pub const SECTION: &str = "dash_v3";
pub const TOP_LED_COUNT: usize = 10;
const SHIFT_PAIR_COUNT: usize = TOP_LED_COUNT / 2;

/// Lit green lens, also used for the green flag.
pub const LED_GREEN: (u8, u8, u8) = (84, 222, 80);

/// Top-row LED colors, left to right: green, yellow, red, then mirrored.
pub const TOP_LED_RGB: [(u8, u8, u8); TOP_LED_COUNT] = [
    LED_GREEN,
    LED_GREEN,
    (255, 210, 58),
    (255, 210, 58),
    (226, 59, 59),
    (226, 59, 59),
    (255, 210, 58),
    (255, 210, 58),
    LED_GREEN,
    LED_GREEN,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShiftLights {
    pub lit: [bool; TOP_LED_COUNT],
    pub blink: bool,
}

#[derive(Clone, Debug)]
pub struct TireReadout {
    pub label: &'static str,
    pub wear: String,
    pub temp: String,
    pub temp_c: Option<f32>,
    pub pressure: String,
    pub pressure_unit: String,
    pub wear_frac: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotTone {
    Default,
    Yellow,
    Cyan,
    Delta,
}

#[derive(Clone, Debug)]
pub struct SlotReadout {
    pub metric: String,
    pub label: String,
    pub value: String,
    pub unit: Option<String>,
    pub tone: SlotTone,
}

impl SlotReadout {
    fn none() -> Self {
        Self {
            metric: "none".into(),
            label: String::new(),
            value: String::new(),
            unit: None,
            tone: SlotTone::Default,
        }
    }

    fn is_none(&self) -> bool {
        self.metric.is_empty() || self.metric == "none"
    }

    fn new(metric: &str, label: &str, value: impl Into<String>) -> Self {
        Self {
            metric: metric.into(),
            label: label.into(),
            value: value.into(),
            unit: None,
            tone: SlotTone::Default,
        }
    }

    fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    fn with_tone(mut self, tone: SlotTone) -> Self {
        self.tone = tone;
        self
    }
}

#[derive(Clone, Debug)]
pub struct DashV3Slots {
    pub header: [SlotReadout; 6],
    pub center_speed: SlotReadout,
    pub center_rpm: SlotReadout,
    pub fuel: [SlotReadout; 6],
    pub footer: [SlotReadout; 5],
    pub track: SlotReadout,
}

#[derive(Clone, Debug)]
pub struct DashV3View {
    pub flag_title: String,
    pub tires: [TireReadout; 4],
    pub throttle: f32,
    pub brake: f32,
    pub gear: String,
    pub delta_faster: Option<bool>,
    pub shift: ShiftLights,
    pub side_led: Option<(u8, u8, u8)>,
    pub slots: DashV3Slots,
}

pub fn kpa_to_psi(kpa: f32) -> f32 {
    kpa * 0.145_037_74
}

pub fn shift_lights(
    rpm: f32,
    redline: f32,
    first: Option<f32>,
    last: Option<f32>,
    shift_rpm: Option<f32>,
    blink_rpm: Option<f32>,
    blink_enabled: bool,
    time_s: f64,
    blink_hz: f32,
) -> ShiftLights {
    let pairs = if let (Some(first), Some(last)) = (first, last) {
        if last > first + 1.0 {
            range_pairs(rpm, first, last)
        } else {
            redline_pairs(rpm, redline)
        }
    } else {
        redline_pairs(rpm, redline)
    };
    let blink_at = shift_rpm
        .filter(|v| *v > 100.0)
        .or_else(|| blink_rpm.filter(|v| *v > 100.0))
        .unwrap_or_else(|| redline.max(1.0) * 0.99);
    let should_blink = blink_enabled && rpm > 0.0 && rpm >= blink_at;
    let lit = if should_blink {
        [true; TOP_LED_COUNT]
    } else {
        pair_lights(pairs)
    };
    let blink = if should_blink {
        let hz = blink_hz.max(1.0) as f64;
        ((time_s * hz).floor() as i64) % 2 == 0
    } else {
        true
    };
    ShiftLights { lit, blink }
}

fn range_pairs(rpm: f32, first: f32, last: f32) -> usize {
    if rpm < first {
        0
    } else {
        let t = ((rpm - first) / (last - first)).clamp(0.0, 1.0);
        (((t * SHIFT_PAIR_COUNT as f32).floor() as usize) + 1).min(SHIFT_PAIR_COUNT)
    }
}

fn redline_pairs(rpm: f32, redline: f32) -> usize {
    if rpm <= 0.0 {
        0
    } else {
        let t = (rpm / redline.max(1.0)).clamp(0.0, 1.0);
        (t * SHIFT_PAIR_COUNT as f32).ceil() as usize
    }
}

fn pair_lights(pairs: usize) -> [bool; TOP_LED_COUNT] {
    let mut lit = [false; TOP_LED_COUNT];
    for pair in 0..pairs.min(SHIFT_PAIR_COUNT) {
        lit[pair] = true;
        lit[TOP_LED_COUNT - 1 - pair] = true;
    }
    lit
}

pub fn flag_led_rgb(flag: Option<&str>) -> Option<(u8, u8, u8)> {
    Some(match flag? {
        "green" | "start_go" => LED_GREEN,
        "yellow" | "debris" | "crossed" | "caution" => (255, 210, 58),
        "blue" => (80, 168, 255),
        "white" | "checkered" => (236, 240, 244),
        "red" | "dq" | "start_ready" => (226, 59, 59),
        "black" | "furled" => (168, 176, 186),
        "meatball" => (255, 148, 22),
        "start_set" => (255, 210, 58),
        _ => return None,
    })
}

pub fn flag_title(flag: Option<&str>) -> &'static str {
    match flag {
        Some("yellow") | Some("caution") => "CAUTION",
        Some("black") => "BLACK",
        Some("green") => "GREEN",
        Some("white") => "WHITE",
        Some("red") => "RED",
        Some("blue") => "BLUE",
        Some("checkered") => "FINISH",
        Some("meatball") => "MEATBALL",
        Some("furled") => "WARNING",
        Some("dq") => "DQ",
        Some("debris") => "DEBRIS",
        Some("crossed") => "HALFWAY",
        Some("start_go") => "GO",
        Some("start_set") => "SET",
        Some("start_ready") => "READY",
        _ => "—",
    }
}

pub fn build_view(
    cfg: &OverlayConfig,
    f: &TelemetryFrame,
    blink_enabled: bool,
    blink_hz: f32,
    time_s: f64,
) -> DashV3View {
    DashV3View {
        flag_title: flag_title(f.flag.as_deref()).into(),
        tires: tire_readouts(cfg, f, cfg.imperial_units()),
        throttle: f.throttle.clamp(0.0, 1.0),
        brake: f.brake.clamp(0.0, 1.0),
        gear: gear_str(f.gear),
        delta_faster: f.delta.map(|d| d < 0.0),
        shift: shift_lights(
            f.rpm,
            f.redline,
            f.sl_first_rpm,
            f.sl_last_rpm,
            f.sl_shift_rpm,
            f.sl_blink_rpm,
            blink_enabled,
            time_s,
            blink_hz,
        ),
        side_led: flag_led_rgb(f.flag.as_deref()),
        slots: resolve_slots(cfg, f),
    }
}

fn slot_metric(cfg: &OverlayConfig, key: &str) -> String {
    let default = crate::config::dash_v3_slot_default(key);
    let value = cfg.str_key(SECTION, key, default);
    if value.is_empty() {
        "none".into()
    } else {
        value
    }
}

fn resolve_slots(cfg: &OverlayConfig, f: &TelemetryFrame) -> DashV3Slots {
    let slot = |key: &str| metric_readout(cfg, f, &slot_metric(cfg, key));
    DashV3Slots {
        header: [
            slot("header_1"),
            slot("header_2"),
            slot("header_3"),
            slot("header_4"),
            slot("header_5"),
            slot("header_6"),
        ],
        center_speed: slot("center_speed"),
        center_rpm: slot("center_rpm"),
        fuel: [
            slot("fuel_1"),
            slot("fuel_2"),
            slot("fuel_3"),
            slot("fuel_4"),
            slot("fuel_5"),
            slot("fuel_6"),
        ],
        footer: [
            slot("footer_1"),
            slot("footer_2"),
            slot("footer_3"),
            slot("footer_4"),
            slot("footer_5"),
        ],
        track: slot("track"),
    }
}

fn metric_readout(cfg: &OverlayConfig, f: &TelemetryFrame, metric: &str) -> SlotReadout {
    let imperial = cfg.imperial_units();
    match metric {
        "none" | "" => SlotReadout::none(),
        "lap" => {
            let lap_total = f
                .display_laps_total()
                .map(|n| n.to_string())
                .unwrap_or_else(|| "—".into());
            SlotReadout::new("lap", "LAP", format!("{} / {}", f.lap.max(0), lap_total))
        }
        "position" => SlotReadout::new(
            "position",
            "POS",
            if f.position > 0 {
                format!("P{}", f.position)
            } else {
                "P—".into()
            },
        ),
        "cautions" => SlotReadout::new("cautions", "CAUTIONS", f.cautions.to_string())
            .with_tone(SlotTone::Yellow),
        "incidents" => SlotReadout::new(
            "incidents",
            "INC",
            if f.incidents_limit > 0 {
                format!("{}/{}", f.incidents, f.incidents_limit)
            } else {
                format!("{}", f.incidents)
            },
        ),
        "brake_bias" => SlotReadout::new(
            "brake_bias",
            "BIAS",
            f.brake_bias
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "—".into()),
        ),
        "wedge" => SlotReadout::new(
            "wedge",
            "WEDGE",
            f.wedge
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "—".into()),
        ),
        "speed" => SlotReadout::new(
            "speed",
            "SPEED",
            format!("{:.0}", cfg.conv_speed(f.speed_mps)),
        )
        .with_unit(if imperial { "MPH" } else { "KPH" }),
        "rpm" => SlotReadout::new("rpm", "RPM", format!("{:.0}", f.rpm.max(0.0))),
        "gear" => SlotReadout::new("gear", "GEAR", gear_str(f.gear)),
        "fuel" => SlotReadout::new(
            "fuel",
            "FUEL",
            format!("{:.1}", cfg.conv_fuel(f.fuel_l.max(0.0))),
        )
        .with_unit(if imperial { "GAL" } else { "L" })
        .with_tone(SlotTone::Cyan),
        "est_laps" => {
            let est_laps = f
                .fuel
                .avg
                .laps
                .or(f.fuel.laps_empty)
                .filter(|v| *v > 0.0)
                .unwrap_or(f.laps_fuel);
            SlotReadout::new(
                "est_laps",
                "EST LAPS",
                if est_laps > 0.0 {
                    format!("{est_laps:.1}")
                } else {
                    "—".into()
                },
            )
        }
        "fuel_per_lap" => SlotReadout::new(
            "fuel_per_lap",
            "FUEL/LAP",
            f.fuel
                .avg
                .usage
                .or(f.fuel.ema_usage)
                .or(f.fuel_ema_l)
                .map(|l| format!("{:.3}", cfg.conv_fuel(l)))
                .unwrap_or_else(|| "—".into()),
        ),
        "refuel" => SlotReadout::new(
            "refuel",
            "REFUEL",
            f.fuel
                .add
                .or(f.fuel.avg.refuel)
                .map(|l| format!("{:.1}", cfg.conv_fuel(l)))
                .unwrap_or_else(|| "—".into()),
        ),
        "pit" => SlotReadout::new(
            "pit",
            "PIT",
            match f.fuel.window {
                Some((a, b)) if a > 0 && b > 0 => format!("L{a}-{b}"),
                _ => "—".into(),
            },
        ),
        "tire_sets" => {
            let mut slot = SlotReadout::new(
                "tire_sets",
                "TIRES",
                match f.tire_sets.available {
                    Some(255) => "UNL".into(),
                    Some(n) if n >= 0 => n.to_string(),
                    _ => "—".into(),
                },
            );
            if matches!(f.tire_sets.available, Some(0..=254)) {
                slot = slot.with_unit("SETS");
            }
            slot
        }
        "ahead" => SlotReadout::new(
            "ahead",
            "AHEAD",
            nearest_gaps(f)
                .0
                .map(|g| format!("{g:+.2}"))
                .unwrap_or_else(|| "—".into()),
        ),
        "behind" => SlotReadout::new(
            "behind",
            "BEHIND",
            nearest_gaps(f)
                .1
                .map(|g| format!("{g:+.2}"))
                .unwrap_or_else(|| "—".into()),
        ),
        "delta" => SlotReadout::new(
            "delta",
            "DELTA",
            f.delta
                .map(|d| format!("{d:+.3}"))
                .unwrap_or_else(|| "—".into()),
        )
        .with_tone(SlotTone::Delta),
        "last_lap" => SlotReadout::new("last_lap", "LAST", fmt_lap(f.last_lap_s)),
        "best_lap" => SlotReadout::new("best_lap", "BEST", fmt_lap(f.best_lap_s)),
        "cur_lap" => SlotReadout::new("cur_lap", "CUR", fmt_lap(f.cur_lap_s)),
        "track_temp" => SlotReadout::new(
            "track_temp",
            "TRACK",
            f.track_temp
                .map(|c| {
                    let v = cfg.conv_temp(c);
                    if imperial {
                        format!("{v:.0}°F")
                    } else {
                        format!("{v:.0}°C")
                    }
                })
                .unwrap_or_else(|| "—".into()),
        ),
        "air_temp" => SlotReadout::new(
            "air_temp",
            "AIR",
            f.air_temp
                .map(|c| {
                    let v = cfg.conv_temp(c);
                    if imperial {
                        format!("{v:.0}°F")
                    } else {
                        format!("{v:.0}°C")
                    }
                })
                .unwrap_or_else(|| "—".into()),
        ),
        "laps_left" => SlotReadout::new("laps_left", "LEFT", laps_left(f)),
        "car_number" => SlotReadout::new(
            "car_number",
            "CAR",
            if f.car_number.is_empty() {
                "—".into()
            } else {
                crate::telemetry::format_car_number(&f.car_number)
            },
        ),
        "irating" => SlotReadout::new(
            "irating",
            "IR",
            if f.irating >= 1000 {
                format!("{:.1}k", f.irating as f32 / 1000.0)
            } else {
                format!("{}", f.irating)
            },
        ),
        "license" => SlotReadout::new(
            "license",
            "SR",
            if !f.license.is_empty() {
                f.license.clone()
            } else {
                f.cars
                    .iter()
                    .find(|c| c.is_player)
                    .map(|c| c.license.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "—".into())
            },
        ),
        other => SlotReadout::new(other, other, "—"),
    }
}

fn laps_left(f: &TelemetryFrame) -> String {
    if let Some(total) = crate::telemetry::finite_laps_total(f.laps_total) {
        let lead = if f.lead_lap > 0 { f.lead_lap } else { f.lap };
        format!("{}", (total - lead).max(0))
    } else if let Some(rem) = f
        .session_laps_remain
        .filter(|v| v.is_finite() && *v < 32_000.0)
    {
        format!("{:.0}", rem)
    } else {
        "—".into()
    }
}

fn tire_readouts(cfg: &OverlayConfig, f: &TelemetryFrame, imperial: bool) -> [TireReadout; 4] {
    const LABELS: [&str; 4] = ["LF", "RF", "LR", "RR"];
    std::array::from_fn(|i| {
        let c = &f.tire_corners[i];
        let wear_frac = c.wear.map(|w| w.clamp(0.0, 1.0));
        TireReadout {
            label: LABELS[i],
            wear: wear_frac
                .map(|w| format!("{:.0}", w * 100.0))
                .unwrap_or_else(|| "—".into()),
            temp: c
                .temp
                .map(|t| {
                    let unit = if imperial { "°F" } else { "°C" };
                    format!("{:.0}{unit}", cfg.conv_temp(t))
                })
                .unwrap_or_else(|| "—".into()),
            temp_c: c.temp,
            pressure: c
                .pressure
                .map(|kpa| {
                    if imperial {
                        format!("{:.1}", kpa_to_psi(kpa))
                    } else {
                        format!("{kpa:.0}")
                    }
                })
                .unwrap_or_else(|| "—".into()),
            pressure_unit: if imperial { "PSI" } else { "kPa" }.into(),
            wear_frac,
        }
    })
}

fn nearest_gaps(f: &TelemetryFrame) -> (Option<f32>, Option<f32>) {
    let mut ahead: Option<f32> = None;
    let mut behind: Option<f32> = None;
    for row in &f.relative_cars {
        if row.empty || row.is_player {
            continue;
        }
        let Some(gap) = row.gap_secs else {
            continue;
        };
        if gap > 0.02 {
            ahead = Some(ahead.map(|a| a.min(gap)).unwrap_or(gap));
        } else if gap < -0.02 {
            behind = Some(behind.map(|b| b.max(gap)).unwrap_or(gap));
        }
    }
    (ahead, behind)
}

fn gear_str(g: i32) -> String {
    if g < 0 {
        "R".into()
    } else if g == 0 {
        "N".into()
    } else {
        g.to_string()
    }
}

fn fmt_lap(s: Option<f64>) -> String {
    match s {
        Some(v) if v > 0.0 && v.is_finite() => format!("{v:.2}"),
        _ => "—".into(),
    }
}
/// Mockup artwork size. Every coordinate in the scene below is in these pixels.
pub const ART_W: f32 = 856.0;
pub const ART_H: f32 = 561.0;
pub const SIDE_LED_COUNT: usize = 5;

const HOUSING_PNG: &[u8] = include_bytes!("../../../../assets/dash_v3/housing.png");

/// Lens centers measured from the mockup; the top row follows the visor curve.
pub const TOP_LED_POS: [(f32, f32); TOP_LED_COUNT] = [
    (243.4, 58.4),
    (284.4, 53.3),
    (325.5, 49.3),
    (366.2, 46.3),
    (407.2, 44.7),
    (448.4, 44.8),
    (489.0, 46.4),
    (530.0, 49.3),
    (571.0, 53.4),
    (612.0, 58.5),
];
/// Left column then right; the columns lean slightly, as in the artwork.
pub const SIDE_LED_POS: [[(f32, f32); SIDE_LED_COUNT]; 2] = [
    [
        (41.3, 145.5),
        (41.4, 185.6),
        (41.9, 226.0),
        (42.4, 266.5),
        (42.6, 306.6),
    ],
    [
        (814.4, 145.4),
        (814.3, 185.7),
        (813.7, 226.3),
        (813.4, 266.5),
        (812.7, 306.6),
    ],
];

const CARD: Rgb = (24, 27, 33);
const RULE: Rgb = (54, 56, 60);
const LABEL: Rgb = (158, 162, 167);
const VALUE: Rgb = (245, 247, 250);
const YELLOW: Rgb = (240, 214, 96);
const CYAN: Rgb = (98, 214, 230);
const PANEL_GREEN: Rgb = (32, 160, 31);
const DARK_TEXT: Rgb = (16, 18, 20);
const THROTTLE: Rgb = (77, 221, 91);
const THROTTLE_OFF: Rgb = (19, 58, 27);
const BRAKE: Rgb = (232, 50, 50);
const BRAKE_OFF: Rgb = (93, 21, 21);

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One styled piece of a text line. `gap` is the space before it.
#[derive(Clone, Debug)]
pub struct Run {
    pub text: String,
    pub size: f32,
    pub weight: Weight,
    pub rgb: Rgb,
    pub gap: f32,
}

/// Paint operation in artwork pixels. Skia and egui both replay this list, so
/// the two painters cannot drift apart.
#[derive(Clone, Debug)]
pub enum Op {
    Housing,
    Rect {
        ltrb: [f32; 4],
        rgb: Rgb,
        radius: f32,
    },
    /// Left-to-right gradient.
    Gradient {
        ltrb: [f32; 4],
        left: Rgb,
        right: Rgb,
    },
    /// Open polyline with round ends.
    Line {
        pts: Vec<(f32, f32)>,
        rgb: Rgb,
        width: f32,
    },
    Disc {
        c: (f32, f32),
        r: f32,
        rgb: Rgb,
    },
    /// Radial falloff from `alpha` at the center to transparent at `r`.
    Glow {
        c: (f32, f32),
        r: f32,
        rgb: Rgb,
        alpha: u8,
    },
    /// Baseline-aligned runs; `cy` is the cap-height center of the tallest run.
    /// The line shrinks to fit `max_w`.
    Text {
        runs: Vec<Run>,
        x: f32,
        cy: f32,
        align: Align,
        max_w: f32,
    },
}

/// Roboto cap height as a fraction of the font size.
const CAP: f32 = 0.711;

/// Resolved placement of a text line in artwork pixels.
pub struct TextLayout {
    pub scale: f32,
    pub baseline: f32,
    pub xs: Vec<f32>,
}

pub fn layout_text(
    runs: &[Run],
    x: f32,
    cy: f32,
    align: Align,
    max_w: f32,
    mut measure: impl FnMut(&Run, f32) -> f32,
) -> TextLayout {
    let mut fit = |scale: f32| {
        let widths: Vec<f32> = runs.iter().map(|r| measure(r, scale)).collect();
        let gaps: f32 = runs.iter().map(|r| r.gap * scale).sum();
        let total = widths.iter().sum::<f32>() + gaps;
        (widths, total)
    };
    let mut scale = 1.0;
    let (mut widths, mut total) = fit(scale);
    // Glyph advances are rounded per size, so re-measure at the shrunk size.
    for _ in 0..3 {
        if total <= max_w {
            break;
        }
        scale *= max_w / total;
        (widths, total) = fit(scale);
    }
    let mut pen = match align {
        Align::Left => x,
        Align::Center => x - total * 0.5,
        Align::Right => x - total,
    };
    let xs = widths
        .iter()
        .zip(runs)
        .map(|(w, r)| {
            let at = pen + r.gap * scale;
            pen = at + w;
            at
        })
        .collect();
    let tallest = runs.iter().map(|r| r.size).fold(0.0, f32::max);
    TextLayout {
        scale,
        baseline: cy + tallest * scale * CAP * 0.5,
        xs,
    }
}

/// Contain-fit the artwork: `(scale, x offset, y offset)`. Never stretches.
pub fn fit_art(w: f32, h: f32) -> (f32, f32, f32) {
    let s = (w / ART_W).min(h / ART_H);
    (s, (w - ART_W * s) * 0.5, (h - ART_H * s) * 0.5)
}

/// Decoded housing art: width, height, unpremultiplied RGBA8.
pub fn housing_rgba() -> Option<&'static (u32, u32, Vec<u8>)> {
    static CACHE: std::sync::OnceLock<Option<(u32, u32, Vec<u8>)>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            let img = image::load_from_memory(HOUSING_PNG).ok()?.into_rgba8();
            Some((img.width(), img.height(), img.into_raw()))
        })
        .as_ref()
}

struct Scene {
    ops: Vec<Op>,
    text_scale: f32,
}

impl Scene {
    fn rect(&mut self, ltrb: [f32; 4], rgb: Rgb, radius: f32) {
        self.ops.push(Op::Rect { ltrb, rgb, radius });
    }

    fn run(&self, text: &str, size: f32, weight: Weight, rgb: Rgb) -> Run {
        Run {
            text: text.to_owned(),
            size: size * self.text_scale,
            weight,
            rgb,
            gap: 0.0,
        }
    }

    fn text(&mut self, runs: Vec<Run>, x: f32, cy: f32, align: Align, max_w: f32) {
        self.ops.push(Op::Text {
            runs,
            x,
            cy,
            align,
            max_w,
        });
    }

    fn label(&mut self, text: &str, x: f32, cy: f32, align: Align) {
        let run = self.run(text, 12.0, Weight::Regular, LABEL);
        self.text(vec![run], x, cy, align, 100.0);
    }

    /// Value with an optional smaller unit after it.
    #[allow(clippy::too_many_arguments)]
    fn value(
        &mut self,
        value: &str,
        unit: Option<(&str, f32, Weight, Rgb, f32)>,
        size: f32,
        rgb: Rgb,
        x: f32,
        cy: f32,
        align: Align,
        max_w: f32,
    ) {
        let mut runs = vec![self.run(value, size, Weight::Bold, rgb)];
        if let Some((text, size, weight, rgb, gap)) = unit {
            runs.push(Run {
                gap,
                ..self.run(text, size, weight, rgb)
            });
        }
        self.text(runs, x, cy, align, max_w);
    }

    #[allow(clippy::too_many_arguments)]
    fn slot_value(
        &mut self,
        slot: &SlotReadout,
        size: f32,
        rgb: Rgb,
        x: f32,
        cy: f32,
        align: Align,
        max_w: f32,
        unit_size: f32,
    ) {
        let unit = slot.unit.as_deref().map(|text| {
            let (weight, unit_rgb, gap) = if slot.metric == "tire_sets" {
                (Weight::Bold, VALUE, 5.5)
            } else if slot.tone == SlotTone::Cyan {
                (Weight::Medium, CYAN, 6.0)
            } else {
                (Weight::Regular, LABEL, 4.5)
            };
            (text, unit_size, weight, unit_rgb, gap)
        });
        self.value(&slot.value, unit, size, rgb, x, cy, align, max_w);
    }

    fn led(&mut self, c: (f32, f32), rgb: Rgb) {
        self.ops.push(Op::Glow {
            c,
            r: 23.0,
            rgb,
            alpha: 85,
        });
        self.ops.push(Op::Disc { c, r: 10.6, rgb });
        self.ops.push(Op::Glow {
            c: (c.0 - 1.0, c.1 - 1.5),
            r: 10.0,
            rgb: (255, 255, 235),
            alpha: 215,
        });
    }

    fn header(&mut self, v: &DashV3View) {
        for (l, r) in [
            (130.5, 240.5),
            (247.0, 301.0),
            (308.5, 384.0),
            (391.0, 608.5),
        ] {
            self.rect([l, 141.5, r, 188.5], CARD, 5.0);
        }
        for (i, (x, max_w)) in [
            (185.2, 102.0),
            (274.0, 48.0),
            (346.0, 68.0),
            (425.0, 62.0),
            (498.0, 62.0),
            (568.5, 62.0),
        ]
        .into_iter()
        .enumerate()
        {
            let slot = &v.slots.header[i];
            if slot.is_none() {
                continue;
            }
            let rgb = slot_value_rgb(slot, v.delta_faster);
            let label_rgb = if slot.tone == SlotTone::Yellow {
                YELLOW
            } else {
                LABEL
            };
            let run = self.run(&slot.label, 12.1, Weight::Regular, label_rgb);
            self.text(vec![run], x, 152.5, Align::Center, max_w);
            self.slot_value(slot, 22.3, rgb, x, 172.5, Align::Center, max_w, 11.0);
        }
        let (fill, ink) = match v.side_led {
            None => (CARD, LABEL),
            Some(LED_GREEN) => (PANEL_GREEN, (240, 250, 240)),
            Some(c) if luminance(c) > 0.55 => (c, DARK_TEXT),
            Some(c) => (c, VALUE),
        };
        self.rect([615.0, 142.0, 725.5, 188.5], fill, 5.0);
        self.value(
            &v.flag_title,
            None,
            26.0,
            ink,
            670.2,
            165.5,
            Align::Center,
            98.0,
        );
        self.rect([130.5, 194.0, 725.5, 195.8], RULE, 0.0);
    }

    fn tires(&mut self, v: &DashV3View) {
        self.rect([131.0, 230.0, 294.0, 402.0], CARD, 5.0);
        for (i, tire) in v.tires.iter().enumerate() {
            let right = i % 2 == 1;
            let dy = if i >= 2 { 88.4 } else { 0.0 };
            // Right-hand corners mirror the bars so they sit at the outer edge.
            let (label_x, label_align, text_x, psi_x, block, bar) = if right {
                (
                    287.2,
                    Align::Right,
                    228.0,
                    228.3,
                    [271.8, 287.5],
                    [267.8, 270.6],
                )
            } else {
                (
                    137.0,
                    Align::Left,
                    162.2,
                    138.3,
                    [137.3, 153.2],
                    [154.4, 157.3],
                )
            };
            let run = self.run(tire.label, 10.4, Weight::Regular, LABEL);
            self.text(vec![run], label_x, 241.0 + dy, label_align, 20.0);
            let pct = tire
                .wear_frac
                .map(|_| ("%", 13.6, Weight::Bold, VALUE, 0.0));
            self.value(
                &tire.wear,
                pct,
                19.4,
                VALUE,
                text_x,
                246.5 + dy,
                Align::Left,
                44.0,
            );
            let run = self.run(&tire.temp, 12.6, Weight::Regular, (184, 188, 192));
            self.text(vec![run], text_x, 273.0 + dy, Align::Left, 37.0);
            self.value(
                &tire.pressure,
                Some((&tire.pressure_unit, 11.3, Weight::Regular, LABEL, 3.6)),
                17.2,
                VALUE,
                psi_x,
                298.5 + dy,
                Align::Left,
                60.0,
            );

            let (top, bottom) = (254.6 + dy, 284.7 + dy);
            self.rect([block[0], top, block[1], bottom], (62, 64, 70), 1.0);
            let Some(frac) = tire.wear_frac else { continue };
            let level = bottom - (bottom - top) * frac;
            // One temperature per corner: the shoulder-to-shoulder blend is
            // styling around that value, not separate readings.
            if let Some(t) = tire.temp_c {
                let (outer, inner) = (heat_rgb(t + 8.0), heat_rgb(t - 10.0));
                let (l, r) = if right {
                    (inner, outer)
                } else {
                    (outer, inner)
                };
                self.ops.push(Op::Gradient {
                    ltrb: [block[0], level, block[1], bottom],
                    left: l,
                    right: r,
                });
            }
            self.rect([bar[0], level, bar[1], bottom], wear_rgb(frac), 0.0);
        }
        for y in [239.0, 327.0] {
            self.rect([211.8, y, 213.2, y + 66.5], RULE, 0.0);
        }
        for x in [140.0, 224.5] {
            self.rect([x, 315.3, x + 61.0, 316.7], RULE, 0.0);
        }
        if !v.slots.track.is_none() {
            let rgb = slot_value_rgb(&v.slots.track, v.delta_faster);
            let mut runs = vec![
                self.run(&v.slots.track.label, 12.0, Weight::Regular, LABEL),
                Run {
                    gap: 11.5,
                    ..self.run(&v.slots.track.value, 15.2, Weight::Medium, rgb)
                },
            ];
            if let Some(unit) = &v.slots.track.unit {
                runs.push(Run {
                    gap: 4.5,
                    ..self.run(unit, 11.9, Weight::Regular, LABEL)
                });
            }
            self.text(runs, 212.8, 415.0, Align::Center, 150.0);
        }
    }

    fn pedals(&mut self, v: &DashV3View) {
        for (brake, frac, lit, unlit) in [
            (false, v.throttle, THROTTLE, THROTTLE_OFF),
            (true, v.brake, BRAKE, BRAKE_OFF),
        ] {
            // Wide outer arc plus the thin inner rail, both filling upward.
            for (mid_x, radius, top, bottom, width) in [
                (316.4, 378.7, 220.8, 411.6, 13.4),
                (329.2, 308.0, 232.5, 400.5, 2.9),
            ] {
                self.ops.push(Op::Line {
                    pts: pedal_arc(mid_x, radius, top, bottom, 1.0, brake),
                    rgb: unlit,
                    width,
                });
                if frac > 0.005 {
                    self.ops.push(Op::Line {
                        pts: pedal_arc(mid_x, radius, top, bottom, frac, brake),
                        rgb: lit,
                        width,
                    });
                }
            }
            let (x, align, rgb) = if brake {
                (511.4, Align::Right, (205, 62, 62))
            } else {
                (343.0, Align::Left, (92, 214, 104))
            };
            let pct = (frac * 100.0).round() as i32;
            if pct > 0 {
                let run = self.run(&format!("{pct}%"), 12.3, Weight::Regular, rgb);
                self.text(vec![run], x, 221.5, align, 34.0);
            }
            let run = self.run("0%", 12.3, Weight::Regular, rgb);
            self.text(vec![run], x, 412.5, align, 34.0);
        }
    }

    fn center(&mut self, v: &DashV3View) {
        if !v.slots.center_speed.is_none() {
            let rgb = slot_value_rgb(&v.slots.center_speed, v.delta_faster);
            let mut runs = vec![self.run(&v.slots.center_speed.value, 23.6, Weight::Medium, rgb)];
            if let Some(unit) = &v.slots.center_speed.unit {
                runs.push(Run {
                    gap: 4.5,
                    ..self.run(unit, 11.9, Weight::Regular, LABEL)
                });
            }
            self.text(runs, 443.5, 223.5, Align::Center, 100.0);
        }
        let run = self.run(&v.gear, 160.0, Weight::Medium, (244, 244, 244));
        self.text(vec![run], 427.0, 317.0, Align::Center, 150.0);
        if !v.slots.center_rpm.is_none() {
            let rgb = slot_value_rgb(&v.slots.center_rpm, v.delta_faster);
            let mut runs = vec![self.run(&v.slots.center_rpm.value, 24.2, Weight::Medium, rgb)];
            if let Some(unit) = &v.slots.center_rpm.unit {
                runs.push(Run {
                    gap: 4.5,
                    ..self.run(unit, 11.9, Weight::Regular, LABEL)
                });
            }
            self.text(runs, 427.7, 408.0, Align::Center, 90.0);
        }
    }

    fn fuel(&mut self, v: &DashV3View) {
        for i in 0..3 {
            let dy = i as f32 * 59.6;
            self.rect([561.5, 230.0 + dy, 725.0, 283.0 + dy], CARD, 5.0);
            let left = &v.slots.fuel[i * 2];
            let right = &v.slots.fuel[i * 2 + 1];
            if !left.is_none() {
                let rgb = slot_value_rgb(left, v.delta_faster);
                self.label(&left.label, 569.8, 241.3 + dy, Align::Left);
                self.slot_value(left, 23.7, rgb, 570.2, 261.4 + dy, Align::Left, 86.0, 12.7);
            }
            if !right.is_none() {
                let rgb = slot_value_rgb(right, v.delta_faster);
                self.label(&right.label, 716.0, 241.3 + dy, Align::Right);
                self.slot_value(
                    right,
                    23.7,
                    rgb,
                    716.2,
                    261.4 + dy,
                    Align::Right,
                    52.0,
                    12.2,
                );
            }
        }
    }

    fn footer(&mut self, v: &DashV3View) {
        for (i, slot) in v.slots.footer.iter().enumerate() {
            let l = 134.0 + i as f32 * 118.9;
            let cx = l + 56.2;
            let (fill, label_rgb, rgb) = footer_colors(slot, v.delta_faster);
            self.rect([l, 435.5, l + 112.5, 488.7], fill, 5.0);
            if slot.is_none() {
                continue;
            }
            let run = self.run(&slot.label, 12.0, Weight::Regular, label_rgb);
            self.text(vec![run], cx, 446.6, Align::Center, 100.0);
            self.slot_value(slot, 25.2, rgb, cx, 468.5, Align::Center, 100.0, 12.0);
        }
    }
}

/// Points along a pedal arc from the bottom up to `frac` of its height.
fn pedal_arc(
    mid_x: f32,
    radius: f32,
    top: f32,
    bottom: f32,
    frac: f32,
    mirror: bool,
) -> Vec<(f32, f32)> {
    const STEPS: usize = 40;
    let mid_y = 316.2;
    (0..=STEPS)
        .map(|i| {
            let y = bottom - (bottom - top) * frac.clamp(0.0, 1.0) * i as f32 / STEPS as f32;
            let dy = y - mid_y;
            let x = mid_x + radius - (radius * radius - dy * dy).sqrt();
            (if mirror { 854.0 - x } else { x }, y)
        })
        .collect()
}

fn luminance(c: Rgb) -> f32 {
    (0.299 * c.0 as f32 + 0.587 * c.1 as f32 + 0.114 * c.2 as f32) / 255.0
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

/// Tire temperature (Celsius) to block color: cool blue, green, yellow, red.
fn heat_rgb(c: f32) -> Rgb {
    const STOPS: [(f32, Rgb); 6] = [
        (45.0, (72, 160, 214)),
        (75.0, (92, 196, 100)),
        (90.0, (118, 200, 92)),
        (104.0, (200, 214, 66)),
        (120.0, (236, 148, 72)),
        (140.0, (226, 59, 59)),
    ];
    if c <= STOPS[0].0 {
        return STOPS[0].1;
    }
    for pair in STOPS.windows(2) {
        if c <= pair[1].0 {
            return mix(
                pair[0].1,
                pair[1].1,
                (c - pair[0].0) / (pair[1].0 - pair[0].0),
            );
        }
    }
    STOPS[STOPS.len() - 1].1
}

fn wear_rgb(frac: f32) -> Rgb {
    if frac > 0.5 {
        (76, 206, 92)
    } else if frac > 0.25 {
        YELLOW
    } else {
        BRAKE
    }
}

fn slot_value_rgb(slot: &SlotReadout, delta_faster: Option<bool>) -> Rgb {
    match slot.tone {
        SlotTone::Yellow => YELLOW,
        SlotTone::Cyan => CYAN,
        SlotTone::Delta => match delta_faster {
            Some(true) => LED_GREEN,
            Some(false) => YELLOW,
            None => VALUE,
        },
        SlotTone::Default => VALUE,
    }
}

fn footer_colors(slot: &SlotReadout, delta_faster: Option<bool>) -> (Rgb, Rgb, Rgb) {
    if slot.tone == SlotTone::Delta {
        match delta_faster {
            Some(true) => (PANEL_GREEN, (214, 246, 212), (240, 252, 240)),
            Some(false) => (CARD, LABEL, YELLOW),
            None => (CARD, LABEL, VALUE),
        }
    } else {
        (CARD, LABEL, slot_value_rgb(slot, delta_faster))
    }
}

/// Full dash as paint operations in artwork pixels.
pub fn build_scene(view: &DashV3View, text_scale: f32) -> Vec<Op> {
    let mut s = Scene {
        ops: vec![Op::Housing],
        text_scale: text_scale.clamp(0.5, 2.0),
    };
    for (i, pos) in TOP_LED_POS.iter().enumerate() {
        if view.shift.lit[i] && view.shift.blink {
            s.led(*pos, TOP_LED_RGB[i]);
        }
    }
    if let Some(rgb) = view.side_led {
        for pos in SIDE_LED_POS.iter().flatten() {
            s.led(*pos, rgb);
        }
    }
    s.header(view);
    s.tires(view);
    s.pedals(view);
    s.center(view);
    s.fuel(view);
    s.footer(view);
    s.ops
}

/// Panel text scale only: the layout is sized to the artwork, so the global
/// HUD scale (which defaults above 1) must not push it off the mockup.
pub fn scene_text_scale(cfg: &OverlayConfig) -> f32 {
    cfg.f64_key(SECTION, "text_scale", 1.0) as f32
}

pub fn paint(ui: &mut Ui, ctx: &mut WidgetCtx<'_>) {
    let rect = full_rect(ui);
    let blink = ctx.cfg.bool_key(SECTION, "shift_blink", true);
    let hz = ctx.cfg.f64_key(SECTION, "shift_blink_hz", 7.0) as f32;
    let view = build_view(ctx.cfg, ctx.frame, blink, hz, ctx.mono_secs);
    if ctx.frame.connected || ctx.edit_mode {
        *ctx.panel_animating = true;
    }
    paint_scene(
        ui.painter(),
        rect,
        &build_scene(&view, scene_text_scale(ctx.cfg)),
    );
}

fn housing_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::new("dash_v3_housing_tex");
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(tex);
    }
    let (w, h, rgba) = housing_rgba()?;
    // egui's unmultiplied constructor blends in linear light, which brightens
    // the soft silhouette edge compared with Skia.
    let image = egui::ColorImage {
        size: [*w as usize, *h as usize],
        pixels: rgba
            .chunks_exact(4)
            .map(|p| Color32::from_rgb(p[0], p[1], p[2]).gamma_multiply(f32::from(p[3]) / 255.0))
            .collect(),
    };
    let tex = ctx.load_texture("dash_v3_housing", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

fn paint_scene(painter: &egui::Painter, rect: Rect, ops: &[Op]) {
    let (s, ox, oy) = fit_art(rect.width(), rect.height());
    let at = |x: f32, y: f32| Pos2::new(rect.left() + ox + x * s, rect.top() + oy + y * s);
    let area = |r: &[f32; 4]| Rect::from_min_max(at(r[0], r[1]), at(r[2], r[3]));
    let rgb = |c: Rgb| Color32::from_rgb(c.0, c.1, c.2);
    for op in ops {
        match op {
            Op::Housing => {
                if let Some(tex) = housing_texture(painter.ctx()) {
                    painter.image(
                        tex.id(),
                        area(&[0.0, 0.0, ART_W, ART_H]),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
            Op::Rect {
                ltrb,
                rgb: c,
                radius,
            } => {
                painter.rect_filled(area(ltrb), radius * s, rgb(*c));
            }
            Op::Gradient { ltrb, left, right } => {
                let r = area(ltrb);
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(r.left_top(), rgb(*left));
                mesh.colored_vertex(r.right_top(), rgb(*right));
                mesh.colored_vertex(r.right_bottom(), rgb(*right));
                mesh.colored_vertex(r.left_bottom(), rgb(*left));
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                painter.add(egui::Shape::mesh(mesh));
            }
            Op::Line { pts, rgb: c, width } => {
                let pts: Vec<Pos2> = pts.iter().map(|p| at(p.0, p.1)).collect();
                // egui strokes have flat ends.
                for end in [pts.first(), pts.last()].into_iter().flatten() {
                    painter.circle_filled(*end, width * s * 0.5, rgb(*c));
                }
                painter.add(egui::Shape::line(pts, Stroke::new(width * s, rgb(*c))));
            }
            Op::Disc { c, r, rgb: fill } => {
                painter.circle_filled(at(c.0, c.1), r * s, rgb(*fill));
            }
            Op::Glow {
                c,
                r,
                rgb: g,
                alpha,
            } => {
                const STEPS: u32 = 36;
                let center = at(c.0, c.1);
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(center, rgb(*g).gamma_multiply(f32::from(*alpha) / 255.0));
                for i in 0..STEPS {
                    let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
                    mesh.colored_vertex(center + r * s * Vec2::angled(a), Color32::TRANSPARENT);
                    mesh.add_triangle(0, i + 1, (i + 1) % STEPS + 1);
                }
                painter.add(egui::Shape::mesh(mesh));
            }
            Op::Text {
                runs,
                x,
                cy,
                align,
                max_w,
            } => {
                let galley = |run: &Run, scale: f32| {
                    let family = FontFamily::Name(crate::icons::roboto_family(run.weight).into());
                    painter.layout_no_wrap(
                        run.text.clone(),
                        FontId::new((run.size * scale * s).max(1.0), family),
                        rgb(run.rgb),
                    )
                };
                let line = layout_text(runs, *x, *cy, *align, *max_w, |run, scale| {
                    galley(run, scale).size().x / s
                });
                for (run, run_x) in runs.iter().zip(&line.xs) {
                    let g = galley(run, line.scale);
                    let ascent = g
                        .rows
                        .first()
                        .and_then(|r| r.glyphs.first())
                        .map_or(0.0, |glyph| glyph.pos.y);
                    let origin = at(*run_x, line.baseline) - Vec2::new(0.0, ascent);
                    painter.galley(origin, g, rgb(run.rgb));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_lights_fill_outside_in_between_first_and_last() {
        let off = shift_lights(
            6000.0,
            8000.0,
            Some(6200.0),
            Some(7800.0),
            Some(7600.0),
            Some(8000.0),
            true,
            0.0,
            7.0,
        );
        assert!(off.lit.iter().all(|v| !*v));
        let first = shift_lights(
            6200.0,
            8000.0,
            Some(6200.0),
            Some(7800.0),
            Some(7600.0),
            Some(8000.0),
            true,
            0.0,
            7.0,
        );
        assert_eq!(
            first.lit,
            [true, false, false, false, false, false, false, false, false, true]
        );
        let mid = shift_lights(
            7000.0,
            8000.0,
            Some(6200.0),
            Some(7800.0),
            Some(7600.0),
            Some(8000.0),
            true,
            0.0,
            7.0,
        );
        assert!(mid.lit[0] && mid.lit[9]);
        assert!(!mid.lit[4] && !mid.lit[5]);
        for i in 0..5 {
            assert_eq!(mid.lit[i], mid.lit[9 - i]);
        }
        let full = shift_lights(
            7800.0,
            8000.0,
            Some(6200.0),
            Some(7800.0),
            Some(7900.0),
            Some(8000.0),
            true,
            0.0,
            7.0,
        );
        assert!(full.lit.iter().all(|v| *v));
        assert!(full.blink);
    }

    #[test]
    fn shift_lights_blink_whole_row_at_shift_rpm() {
        let at_shift = shift_lights(
            7600.0,
            8000.0,
            Some(6200.0),
            Some(7800.0),
            Some(7600.0),
            Some(8000.0),
            true,
            0.0,
            7.0,
        );
        assert!(at_shift.lit.iter().all(|v| *v));
        assert!(at_shift.blink);
        let dark_phase = shift_lights(
            7600.0,
            8000.0,
            Some(6200.0),
            Some(7800.0),
            Some(7600.0),
            Some(8000.0),
            true,
            0.2,
            7.0,
        );
        assert!(!dark_phase.blink);
    }

    #[test]
    fn shift_lights_use_green_yellow_red_palette() {
        assert_eq!(
            TOP_LED_RGB,
            [
                LED_GREEN,
                LED_GREEN,
                (255, 210, 58),
                (255, 210, 58),
                (226, 59, 59),
                (226, 59, 59),
                (255, 210, 58),
                (255, 210, 58),
                LED_GREEN,
                LED_GREEN,
            ]
        );
    }

    #[test]
    fn shift_lights_fallback_to_redline() {
        let half = shift_lights(4000.0, 8000.0, None, None, None, None, false, 0.0, 7.0);
        let lit = half.lit.iter().filter(|v| **v).count();
        assert_eq!(lit, 6);
        assert!(half.lit[0] && half.lit[9]);
        assert!(!half.lit[4] && !half.lit[5]);
    }

    #[test]
    fn flag_side_leds_match_session_flag() {
        assert_eq!(flag_led_rgb(Some("green")), Some(LED_GREEN));
        assert_eq!(flag_led_rgb(Some("yellow")), Some((255, 210, 58)));
        assert_eq!(flag_led_rgb(Some("blue")), Some((80, 168, 255)));
        assert_eq!(flag_led_rgb(Some("white")), Some((236, 240, 244)));
        assert_eq!(flag_led_rgb(Some("red")), Some((226, 59, 59)));
        assert_eq!(flag_led_rgb(None), None);
    }

    fn mockup_view() -> DashV3View {
        let tire = |label, wear: f32, f: f32, psi: &str| TireReadout {
            label,
            wear: format!("{:.0}", wear * 100.0),
            temp: format!("{f:.0}°F"),
            temp_c: Some((f - 32.0) / 1.8),
            pressure: psi.into(),
            pressure_unit: "PSI".into(),
            wear_frac: Some(wear),
        };
        DashV3View {
            flag_title: "GREEN".into(),
            tires: [
                tire("LF", 0.94, 205.0, "26.5"),
                tire("RF", 0.86, 238.0, "34.8"),
                tire("LR", 0.95, 198.0, "25.2"),
                tire("RR", 0.89, 224.0, "32.4"),
            ],
            throttle: 1.0,
            brake: 0.0,
            gear: "4".into(),
            delta_faster: Some(true),
            shift: ShiftLights {
                lit: [true; TOP_LED_COUNT],
                blink: true,
            },
            side_led: Some(LED_GREEN),
            slots: DashV3Slots {
                header: [
                    SlotReadout::new("lap", "LAP", "42 / 200"),
                    SlotReadout::new("position", "POS", "P4"),
                    SlotReadout::new("cautions", "CAUTIONS", "2").with_tone(SlotTone::Yellow),
                    SlotReadout::new("incidents", "INC", "0/17"),
                    SlotReadout::new("brake_bias", "BIAS", "66.5"),
                    SlotReadout::new("wedge", "WEDGE", "0.0"),
                ],
                center_speed: SlotReadout::new("speed", "SPEED", "184").with_unit("MPH"),
                center_rpm: SlotReadout::new("rpm", "RPM", "8420"),
                fuel: [
                    SlotReadout::new("fuel", "FUEL", "12.4")
                        .with_unit("GAL")
                        .with_tone(SlotTone::Cyan),
                    SlotReadout::new("est_laps", "EST LAPS", "38.2"),
                    SlotReadout::new("fuel_per_lap", "FUEL/LAP", "0.324"),
                    SlotReadout::new("refuel", "REFUEL", "51.2"),
                    SlotReadout::new("pit", "PIT", "L76-80"),
                    SlotReadout::new("tire_sets", "TIRES", "5").with_unit("SETS"),
                ],
                footer: [
                    SlotReadout::new("ahead", "AHEAD", "+0.42"),
                    SlotReadout::new("behind", "BEHIND", "-0.28"),
                    SlotReadout::new("delta", "DELTA", "-0.142").with_tone(SlotTone::Delta),
                    SlotReadout::new("last_lap", "LAST", "29.84"),
                    SlotReadout::new("best_lap", "BEST", "29.41"),
                ],
                track: SlotReadout::new("track_temp", "TRACK", "108°F"),
            },
        }
    }

    /// Longest values each field can realistically show.
    fn long_view() -> DashV3View {
        let mut v = mockup_view();
        v.slots.header[0].value = "142 / 200".into();
        v.slots.header[1].value = "P43".into();
        v.slots.header[2].value = "12".into();
        v.slots.header[3].value = "117/125".into();
        v.slots.header[5].value = "-10.5".into();
        v.flag_title = "MEATBALL".into();
        v.side_led = flag_led_rgb(Some("meatball"));
        for t in &mut v.tires {
            t.wear = "100".into();
            t.wear_frac = Some(1.0);
            t.pressure = "102.4".into();
        }
        v.brake = 0.6;
        v.throttle = 0.35;
        v.gear = "R".into();
        v.slots.center_rpm.value = "12850".into();
        v.slots.fuel[0].value = "102.4".into();
        v.slots.fuel[1].value = "138.2".into();
        v.slots.fuel[3].value = "101.2".into();
        v.slots.fuel[4].value = "L176-180".into();
        v.slots.footer[0].value = "+102.42".into();
        v.slots.footer[2].value = "+12.142".into();
        v.delta_faster = Some(false);
        v.slots.footer[3].value = "129.84".into();
        v
    }

    /// Rasterize what the egui painter submits, so tests see the same shapes
    /// and glyphs as the Mac demo instead of trusting the Skia output.
    fn render_egui(ops: &[Op], w: usize, h: usize) -> Vec<u8> {
        let ctx = egui::Context::default();
        crate::icons::install_fonts(&ctx);
        let size = Vec2::new(w as f32, h as f32);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut textures: std::collections::HashMap<egui::TextureId, (usize, usize, Vec<Color32>)> =
            Default::default();
        let mut shapes = Vec::new();
        // Fonts installed by set_fonts apply from the following pass.
        for pass in 0..3 {
            let out = ctx.run(input(), |ctx| {
                if pass > 0 {
                    let painter = ctx.layer_painter(egui::LayerId::background());
                    paint_scene(&painter, Rect::from_min_size(Pos2::ZERO, size), ops);
                }
            });
            for (id, delta) in out.textures_delta.set {
                let [dw, dh] = delta.image.size();
                let px: Vec<Color32> = match &delta.image {
                    egui::ImageData::Color(img) => img.pixels.clone(),
                    egui::ImageData::Font(img) => img.srgba_pixels(None).collect(),
                };
                match delta.pos {
                    None => {
                        textures.insert(id, (dw, dh, px));
                    }
                    Some([x, y]) => {
                        let (tw, _, dst) = textures.get_mut(&id).expect("texture");
                        for row in 0..dh {
                            let at = (y + row) * *tw + x;
                            dst[at..at + dw].copy_from_slice(&px[row * dw..(row + 1) * dw]);
                        }
                    }
                }
            }
            shapes = out.shapes;
        }
        let mut frame = vec![[0.0_f32; 4]; w * h];
        for prim in ctx.tessellate(shapes, 1.0) {
            let egui::epaint::Primitive::Mesh(mesh) = prim.primitive else {
                continue;
            };
            let (tw, th, tex) = &textures[&mesh.texture_id];
            let texel = |x: i32, y: i32| {
                let x = x.clamp(0, *tw as i32 - 1) as usize;
                let y = y.clamp(0, *th as i32 - 1) as usize;
                tex[y * tw + x].to_array().map(f32::from)
            };
            for tri in mesh.indices.chunks(3) {
                let v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
                let edge = |a: Pos2, b: Pos2, p: Pos2| {
                    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
                };
                let det = edge(v[0].pos, v[1].pos, v[2].pos);
                if det.abs() < 1e-6 {
                    continue;
                }
                let bounds = Rect::from_points(&[v[0].pos, v[1].pos, v[2].pos]);
                for y in bounds.top().max(0.0) as usize..(bounds.bottom().ceil() as usize).min(h) {
                    for x in
                        bounds.left().max(0.0) as usize..(bounds.right().ceil() as usize).min(w)
                    {
                        let p = Pos2::new(x as f32 + 0.5013, y as f32 + 0.5007);
                        let k = [
                            edge(v[1].pos, v[2].pos, p) / det,
                            edge(v[2].pos, v[0].pos, p) / det,
                            edge(v[0].pos, v[1].pos, p) / det,
                        ];
                        // Samples sit just off center so shared edges draw once.
                        if k.iter().any(|k| *k < 0.0) {
                            continue;
                        }
                        let lerp =
                            |f: &dyn Fn(usize) -> f32| (0..3).map(|i| k[i] * f(i)).sum::<f32>();
                        let u = lerp(&|i| v[i].uv.x) * *tw as f32 - 0.5;
                        let t = lerp(&|i| v[i].uv.y) * *th as f32 - 0.5;
                        let (fu, ft) = (u - u.floor(), t - t.floor());
                        let (iu, it) = (u.floor() as i32, t.floor() as i32);
                        let (a, b) = (texel(iu, it), texel(iu + 1, it));
                        let (c, d) = (texel(iu, it + 1), texel(iu + 1, it + 1));
                        let src: [f32; 4] = std::array::from_fn(|ch| {
                            let top = a[ch] + (b[ch] - a[ch]) * fu;
                            let low = c[ch] + (d[ch] - c[ch]) * fu;
                            let tex = top + (low - top) * ft;
                            tex * lerp(&|i| f32::from(v[i].color.to_array()[ch])) / 255.0
                        });
                        let dst = &mut frame[y * w + x];
                        let keep = 1.0 - src[3] / 255.0;
                        *dst = std::array::from_fn(|ch| src[ch] + dst[ch] * keep);
                    }
                }
            }
        }
        frame
            .iter()
            .flat_map(|p| p.map(|c| c.round().clamp(0.0, 255.0) as u8))
            .collect()
    }

    fn dump(name: &str, px: &[u8], w: usize, h: usize) {
        if let Ok(dir) = std::env::var("DASH_V3_DUMP") {
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            image::save_buffer(path, px, w as u32, h as u32, image::ColorType::Rgba8)
                .expect("dump png");
        }
    }

    #[test]
    fn both_painters_match_the_housing_art_and_each_other() {
        let (_, _, art) = housing_rgba().expect("housing art");
        for (name, view) in [("mockup", mockup_view()), ("long", long_view())] {
            let ops = build_scene(&view, 1.0);
            let (w, h) = (ART_W as usize, ART_H as usize);
            let skia = crate::skia_ui::dash_v3::render_rgba(&ops, w as i32, h as i32);
            let egui = render_egui(&ops, w, h);
            dump(&format!("skia_{name}"), &skia, w, h);
            dump(&format!("egui_{name}"), &egui, w, h);
            for (painter, px) in [("skia", &skia), ("egui", &egui)] {
                // LED glow may tint past the edge, so compare solid coverage.
                let wrong = px
                    .chunks(4)
                    .zip(art.chunks(4))
                    .filter(|(p, a)| (p[3] > 160) != (a[3] > 160))
                    .count();
                assert!(
                    wrong < 60,
                    "{painter} {name} silhouette differs by {wrong}px"
                );
            }
            let diff: u64 = skia
                .iter()
                .zip(&egui)
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum();
            let mean = diff as f64 / skia.len() as f64;
            assert!(
                mean < 2.0,
                "{name}: painters differ by {mean:.2} per channel"
            );
        }
        let ops = build_scene(&mockup_view(), 1.0);
        dump("egui_default", &render_egui(&ops, 702, 460), 702, 460);
    }

    #[test]
    fn leds_sit_on_the_housing_sockets() {
        assert!(TOP_LED_POS[0].1 > TOP_LED_POS[4].1, "row follows the visor");
        let mut view = mockup_view();
        view.side_led = None;
        view.shift.lit = [false; TOP_LED_COUNT];
        let discs = |v: &DashV3View| {
            build_scene(v, 1.0)
                .iter()
                .filter(|op| matches!(op, Op::Disc { .. }))
                .count()
        };
        assert_eq!(discs(&view), 0);
        view.side_led = Some(LED_GREEN);
        assert_eq!(discs(&view), 2 * SIDE_LED_COUNT);
        view.shift.lit = [true; TOP_LED_COUNT];
        assert_eq!(discs(&view), 2 * SIDE_LED_COUNT + TOP_LED_COUNT);
    }

    #[test]
    fn artwork_aspect_is_locked() {
        for (w, h) in [(702.0, 460.0), (900.0, 300.0), (300.0, 900.0)] {
            let (s, ox, oy) = fit_art(w, h);
            assert!(ox >= 0.0 && oy >= 0.0);
            assert!(ART_W * s <= w + 0.01 && ART_H * s <= h + 0.01);
        }
        let (w, h) = crate::config::snap_panel_size("dash_v3", 900, 300);
        assert!((w as f32 / h as f32 - ART_W / ART_H).abs() < 0.01);
        assert_eq!(crate::config::snap_panel_size("dash", 900, 300), (900, 300));
    }

    #[test]
    fn long_text_shrinks_to_its_field() {
        let run = Run {
            text: "MEATBALL".into(),
            size: 26.0,
            weight: Weight::Bold,
            rgb: VALUE,
            gap: 0.0,
        };
        let line = layout_text(&[run], 100.0, 50.0, Align::Center, 80.0, |_, k| 160.0 * k);
        assert_eq!(line.scale, 0.5);
        assert_eq!(line.xs, vec![60.0]);
    }

    #[test]
    fn kpa_converts_to_psi() {
        let psi = kpa_to_psi(183.0);
        assert!((psi - 26.54).abs() < 0.05, "psi={psi}");
    }

    fn scene_texts(ops: &[Op]) -> Vec<String> {
        ops.iter()
            .flat_map(|op| match op {
                Op::Text { runs, .. } => {
                    runs.iter().map(|run| run.text.clone()).collect::<Vec<_>>()
                }
                _ => Vec::new(),
            })
            .collect()
    }

    fn live_view(cfg: &OverlayConfig) -> DashV3View {
        build_view(cfg, &TelemetryFrame::default(), true, 7.0, 0.0)
    }

    #[test]
    fn default_slots_keep_mockup_labels() {
        let texts = scene_texts(&build_scene(&live_view(&OverlayConfig::default()), 1.0));
        for label in [
            "LAP", "POS", "CAUTIONS", "INC", "BIAS", "WEDGE", "FUEL", "EST LAPS", "FUEL/LAP",
            "REFUEL", "PIT", "TIRES", "AHEAD", "BEHIND", "DELTA", "LAST", "BEST", "TRACK",
        ] {
            assert!(
                texts.iter().any(|text| text == label),
                "missing default label {label} in {texts:?}"
            );
        }
    }

    #[test]
    fn header_slot_can_show_fuel() {
        let mut cfg = OverlayConfig::default();
        cfg.cfg["dash_v3"]["header_1"] = serde_json::json!("fuel");
        let view = live_view(&cfg);
        assert_eq!(view.slots.header[0].metric, "fuel");
        assert_eq!(view.slots.header[0].label, "FUEL");
        let texts = scene_texts(&build_scene(&view, 1.0));
        assert!(
            texts.iter().any(|text| text == "FUEL"),
            "header remap should paint FUEL: {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "LAP"),
            "default LAP label should leave header 1: {texts:?}"
        );
    }

    #[test]
    fn none_slot_hides_card_text() {
        let mut cfg = OverlayConfig::default();
        cfg.cfg["dash_v3"]["header_1"] = serde_json::json!("none");
        let texts = scene_texts(&build_scene(&live_view(&cfg), 1.0));
        assert!(
            !texts.iter().any(|text| text == "LAP"),
            "None should hide the LAP card: {texts:?}"
        );
        assert!(texts.iter().any(|text| text == "POS"));
    }
}
