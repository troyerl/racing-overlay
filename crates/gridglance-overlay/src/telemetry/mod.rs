//! Telemetry frame shared by widgets + demo feed.

use serde::{Deserialize, Serialize};

mod format;
mod fuel;
mod irsdk;
mod lap_compare;
mod lap_log;
mod pit_advice;
mod pit_loss;
mod pit_service;
mod pit_track;
mod sector_timer;
pub mod session_line;
mod strategy;
mod strategy_hints;
mod tables;

pub use format::{finite_laps_total, format_car_number};
pub use fuel::{
    build_fuel_snapshot, FuelBurnTracker, FuelCalcState, FuelInputs, FuelLapContext, FuelScenario,
};
pub use irsdk::IrsdkReader;
pub use lap_compare::{CompareMarker, LapCompareState, LapCompareView, MarkerKind};
pub use lap_log::{signed_delta_1, LapExtras, LapLogAccum};
pub use pit_advice::{strategy_context_line, strategy_loss_line, strategy_meta_line, PitAdvice};
pub use pit_loss::{effective_loss_s, PitLossTracker};
pub use pit_service::{decode_flags as decode_pit_flags, PitService};
pub use pit_track::PitStopTracker;
pub use sector_timer::{SectorCell, SectorSnapshot, SectorTimer};
pub use session_line::{RaceDoc, SessionLineState, StoredLap, TrackPbDoc};
pub use strategy::{
    best_service_plan, project_lap_down, FcyModel, LiftCoastTracker, PaceModel, StrategySnapshot,
    TireEnergyTracker,
};
pub use tables::{
    finalize_frame, slot_label, RadarState, RelativeOrderHysteresis, TableRow, TableSlotItem,
    TableSlots,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CarRow {
    pub car_idx: i32,
    pub position: i32,
    pub class_position: i32,
    pub car_number: String,
    pub name: String,
    pub gap: String,
    pub last_lap: String,
    pub best_lap: String,
    /// Numeric last lap time (seconds) from CarIdxLastLapTime.
    #[serde(default)]
    pub last_lap_time_s: Option<f32>,
    /// Numeric best lap time (seconds) from CarIdxBestLapTime.
    #[serde(default)]
    pub best_lap_time_s: Option<f32>,
    pub irating: i32,
    pub irating_delta: Option<i32>,
    /// CarClassID from DriverInfo (0 when unknown).
    pub class_id: i32,
    pub license: String,
    pub class_color: String,
    pub on_pit: bool,
    pub in_pit: bool,
    pub on_track: bool,
    /// CarIdxTrackSurface == ApproachingPits (entry blend / commit).
    #[serde(default)]
    pub approaching_pits: bool,
    pub is_player: bool,
    pub is_speaking: bool,
    pub is_pace_car: bool,
    pub lapping: bool,
    pub lap_ahead: bool,
    pub inactive: bool,
    pub lap_dist_pct: f32,
    /// CarIdxEstTime (estimated time to current location; Relative gap fallback).
    pub est_time: f32,
    /// CarIdxF2Time (gap-to-leader style clock).
    pub f2_time: f32,
    pub lap: i32,
    /// CarIdxLapCompleted (or Results LapsComplete when available).
    #[serde(default)]
    pub laps_completed: i32,
    /// CarIdxSpeed (m/s); 0 when unknown.
    #[serde(default)]
    pub speed_mps: f32,
    /// Map status badge: pit / off / garage / black / meatball / dq / furled.
    pub status_kind: Option<String>,
    /// Per-car session flag label for the table `car_flag` column (blue/meatball/…).
    #[serde(default)]
    pub car_flag: Option<String>,
    /// ISO2 country code from iRacing ClubName (e.g. `"us"`, `"br"`).
    #[serde(default)]
    pub country_code: Option<String>,
    /// `CarIdxSteer` (rad); 0 when unknown.
    #[serde(default)]
    pub steer_rad: f32,
    /// `CarIdxGear` (-1..n); 0 when unknown.
    #[serde(default)]
    pub gear: i32,
}

impl CarRow {
    /// Still an active race/qual entry (not pace car, retired, or spectator ghost).
    pub fn is_live_competitor(&self) -> bool {
        !self.is_pace_car && !self.inactive && self.position > 0 && self.lap_dist_pct >= 0.0
    }
}

/// Presentation / table focus while racing or spectating.
///
/// Live seated racer keeps focus even if the camera wanders; pure spectators
/// follow the camera car, else the seated player.
pub fn presentation_focus_car_idx(cars: &[CarRow], camera_car_idx: Option<i32>) -> Option<i32> {
    let seated = cars.iter().find(|c| c.is_player);
    if seated.map(|c| c.is_live_competitor()).unwrap_or(false) {
        return seated.map(|c| c.car_idx);
    }
    if let Some(cam) = camera_car_idx {
        if cars.iter().any(|c| c.car_idx == cam && !c.is_pace_car) {
            return Some(cam);
        }
    }
    seated.map(|c| c.car_idx)
}

/// Seated-car motion state. iRacing withholds `Lat`/`Lon` in live telemetry, so
/// this is what `--log-track-path` integrates to reconstruct the driven path.
/// Velocities are car-local (x forward, y left) in m/s; angles are radians.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PlayerMotion {
    pub vx: f32,
    pub vy: f32,
    pub yaw: f32,
    pub yaw_north: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelemetryFrame {
    pub connected: bool,
    /// Car currently shown by the iRacing camera. Pure spectators center
    /// Relative/Standings on this car; live racers watching another car keep
    /// table focus on themselves. Does not change player telemetry semantics.
    #[serde(default)]
    pub camera_car_idx: Option<i32>,
    /// Player is seated in their car with physics (`IsOnTrack`). False while
    /// spectating, in menus, garage, or replay — drives On track / In garage.
    #[serde(default)]
    pub in_car: bool,
    /// Player in garage or garage UI visible (`IsInGarage` / `IsGarageVisible`).
    #[serde(default)]
    pub in_garage: bool,
    pub session_time: f64,
    /// iRacing SessionState (4=racing, 5=checkered, 6=cooldown).
    pub session_state: i32,
    pub flag: Option<String>,
    pub flag_context: Option<String>,
    pub incident_warn: bool,
    pub secondary: Option<String>,
    /// Resolved delta for the configured `delta_bar.mode`.
    pub delta: Option<f64>,
    /// Raw SDK deltas (filled by IRSDK / demo); `finalize_frame` picks `delta`.
    #[serde(default)]
    pub delta_session_best: Option<f64>,
    #[serde(default)]
    pub delta_best_lap: Option<f64>,
    #[serde(default)]
    pub delta_optimal: Option<f64>,
    /// Weekend IncidentLimit (0 = unknown / unlimited).
    #[serde(default)]
    pub incidents_limit: i32,
    /// Engine pit-limiter bit active.
    #[serde(default)]
    pub pit_limiter: bool,
    pub speed_mps: f32,
    pub rpm: f32,
    pub redline: f32,
    pub gear: i32,
    pub throttle: f32,
    pub brake: f32,
    pub clutch: f32,
    pub steering: f32,
    #[serde(default)]
    pub lat_accel: f32,
    #[serde(default)]
    pub long_accel: f32,
    #[serde(default)]
    pub vert_accel: f32,
    #[serde(default)]
    pub yaw_rate: f32,
    pub abs_active: bool,
    pub fuel_l: f32,
    pub fuel_pct: f32,
    pub laps_fuel: f32,
    pub position: i32,
    pub car_number: String,
    pub lap: i32,
    /// Official session lap total from iRacing (`SessionLapsTotal`).
    /// Dash / table lap count uses [`TelemetryFrame::display_laps_total`].
    pub laps_total: i32,
    /// Highest competitor lap in the field (lead lap).
    #[serde(default)]
    pub lead_lap: i32,
    pub incidents: i32,
    pub last_lap_s: Option<f64>,
    pub best_lap_s: Option<f64>,
    pub cur_lap_s: Option<f64>,
    pub irating: i32,
    pub irating_delta: Option<i32>,
    /// Projected Safety Rating change for this session (hundredths, e.g. 16 = +0.16).
    #[serde(default)]
    pub sr_delta: Option<i32>,
    /// Player license string from DriverInfo (`"A 3.42"`).
    #[serde(default)]
    pub license: String,
    /// WeekendInfo `TrackNumTurns` (SR corner multiplier); 0 when unknown.
    #[serde(default)]
    pub track_num_turns: i32,
    pub tire_wear_l: f32,
    pub tire_wear_r: f32,
    pub track_temp: Option<f32>,
    pub air_temp: Option<f32>,
    pub skies: Option<String>,
    pub humidity: Option<f32>,
    pub fog: Option<f32>,
    pub track_wetness: Option<f32>,
    pub rain_intensity: Option<f32>,
    pub wind_dir: Option<f32>,
    pub wind_vel: Option<f32>,
    pub cpu: Option<String>,
    pub mem: Option<String>,
    pub gpu: Option<String>,
    /// Per-process breakdown for the system panel (display strings).
    #[serde(default)]
    pub cpu_iracing: Option<String>,
    #[serde(default)]
    pub cpu_overlay: Option<String>,
    #[serde(default)]
    pub cpu_racelab: Option<String>,
    #[serde(default)]
    pub cpu_ioverlay: Option<String>,
    #[serde(default)]
    pub cpu_spotify: Option<String>,
    #[serde(default)]
    pub cpu_apple_music: Option<String>,
    #[serde(default)]
    pub cpu_youtube_music: Option<String>,
    #[serde(default)]
    pub mem_iracing: Option<String>,
    #[serde(default)]
    pub mem_overlay: Option<String>,
    #[serde(default)]
    pub mem_racelab: Option<String>,
    #[serde(default)]
    pub mem_ioverlay: Option<String>,
    #[serde(default)]
    pub mem_spotify: Option<String>,
    #[serde(default)]
    pub mem_apple_music: Option<String>,
    #[serde(default)]
    pub mem_youtube_music: Option<String>,
    #[serde(default)]
    pub gpu_iracing: Option<String>,
    #[serde(default)]
    pub gpu_overlay: Option<String>,
    #[serde(default)]
    pub gpu_racelab: Option<String>,
    #[serde(default)]
    pub gpu_ioverlay: Option<String>,
    #[serde(default)]
    pub gpu_spotify: Option<String>,
    #[serde(default)]
    pub gpu_apple_music: Option<String>,
    #[serde(default)]
    pub gpu_youtube_music: Option<String>,
    pub fps: Option<i32>,
    pub chan_quality: Option<f32>,
    /// Steering wheel FFB torque as % of max (`SteeringWheelPctTorque`); may exceed 100.
    #[serde(default)]
    pub ffb_pct: Option<f32>,
    /// `PaceMode` from SDK (`0..3` pacing start/restart, `4` = not pacing).
    #[serde(default)]
    pub pace_mode: i32,
    /// Track pit-road speed limit (m/s) from `TrackPitSpeedLimit`.
    #[serde(default)]
    pub pit_speed_limit_mps: Option<f32>,
    /// Live pace-car ground speed (m/s) for the pace/caution panel.
    #[serde(default)]
    pub pace_car_speed_mps: Option<f32>,
    pub ers_pct: Option<f32>,
    pub ers_mode: Option<String>,
    pub have_hybrid: bool,
    pub ers_battery_pct: Option<f32>,
    pub ers_boost_active: bool,
    pub ers_p2p_active: bool,
    pub cars: Vec<CarRow>,
    /// Pre-built relative / standings views (Python `set_data` rows).
    pub relative_cars: Vec<TableRow>,
    pub relative_slots: TableSlots,
    pub standings_cars: Vec<TableRow>,
    pub standings_slots: TableSlots,
    pub player_lap_dist_pct: f32,
    /// Player car world position (`Lat`/`Lon`, degrees). Absent in live iRacing
    /// telemetry, so `player_motion` is the usable path source in practice.
    #[serde(default)]
    pub player_lat: Option<f64>,
    #[serde(default)]
    pub player_lon: Option<f64>,
    /// `None` when the sim exposes no motion vars at all (not merely a car at
    /// rest), which is what tells the recorder there is nothing to wait for.
    #[serde(default)]
    pub player_motion: Option<PlayerMotion>,
    /// Estimated lap duration for EstTime wrap (LapEstTime).
    pub lap_est_time: f32,
    pub track_id: Option<i32>,
    /// iRacing LeagueID when in a league session.
    #[serde(default)]
    pub league_id: Option<i32>,
    /// Player car path for preset auto-switch.
    #[serde(default)]
    pub car_path: Option<String>,
    pub track_name: Option<String>,
    pub radar: RadarState,
    /// Legacy mirrors of `radar.left` / `radar.right`.
    pub radar_left: bool,
    pub radar_right: bool,
    pub sector_times: Vec<Option<f64>>,
    /// Live sector timing snapshot for the sector_timing widget.
    #[serde(default)]
    pub sectors_ui: SectorSnapshot,
    /// Lap-compare delta / spark / turn losses.
    #[serde(default)]
    pub lap_compare: LapCompareView,
    pub lap_log: Vec<LapLogRow>,
    pub tire_temps: [f32; 4],
    pub tire_pressures: [f32; 4],
    /// Per-corner wear / temp / pressure for tire_panel (lf, rf, lr, rr).
    #[serde(default)]
    pub tire_corners: [TireCorner; 4],
    pub pit_laps_to_go: Option<i32>,
    pub pit_fuel_to_add: Option<f32>,
    /// Requested pit services (from PitSvFlags).
    #[serde(default)]
    pub pit_services: Vec<PitService>,
    /// True when any service is requested / board should show.
    #[serde(default)]
    pub pit_active: bool,
    #[serde(default)]
    pub pit_compound: Option<i32>,
    /// Fuel to add (litres); preferred by pit_board over `pit_fuel_to_add`.
    #[serde(default)]
    pub pit_fuel_add_l: Option<f32>,
    #[serde(default)]
    pub pit_repairs: Option<i32>,
    pub radio_name: Option<String>,
    /// Active radio transmitter row (Python radio_tower `rows[0]`).
    pub radio: Option<RadioSpeaker>,
    /// Fuel calculator snapshot (Python fuel_calc `set_data`).
    pub fuel: FuelCalcState,
    /// Per-lap burn history (litres, newest first).
    #[serde(default)]
    pub fuel_use_history: Vec<f32>,
    /// Live green-flag burn EMA (L/lap) from FuelBurnTracker.
    #[serde(default)]
    pub fuel_ema_l: Option<f32>,
    /// Low-throttle economy burn EMA (L/lap).
    #[serde(default)]
    pub fuel_economy_l: Option<f32>,
    /// DriverCarFuelMaxLtr when known.
    pub fuel_max_l: f32,
    pub fuel_use_per_hour: f32,
    pub session_laps_remain: Option<f32>,
    pub session_time_remain: Option<f32>,
    /// Pit engineer recommendation (filled in finalize_frame).
    #[serde(default)]
    pub pit_advice: Option<PitAdvice>,
    /// Measured player pit-lane loss EMA (seconds), when known.
    #[serde(default)]
    pub measured_pit_loss_s: Option<f32>,
    /// Aggregated predictive strategy signals for pit engineer.
    #[serde(default)]
    pub strategy: StrategySnapshot,
    /// Sim clock seconds since midnight (`SessionTimeOfDay`).
    #[serde(default)]
    pub session_time_of_day: Option<f32>,
    /// Active session type label (Practice / Qualifying / Race).
    #[serde(default)]
    pub session_type: Option<String>,
    /// iRacing SubSessionID when known.
    #[serde(default)]
    pub subsession_id: Option<i32>,
    /// Registration split number when known (1-based).
    #[serde(default)]
    pub race_split: Option<i32>,
    /// Number of registration splits for this event.
    #[serde(default)]
    pub race_split_total: Option<i32>,
    /// Fast repairs already used this session.
    #[serde(default)]
    pub pit_repairs_used: Option<i32>,
    /// Player tire-set inventory from iRacing (`255` = unlimited).
    #[serde(default)]
    pub tire_sets: TireSets,
    /// `PlayerCarSLFirstRPM` — first shift-light RPM, when the car publishes it.
    #[serde(default)]
    pub sl_first_rpm: Option<f32>,
    /// `PlayerCarSLLastRPM` — last shift-light RPM.
    #[serde(default)]
    pub sl_last_rpm: Option<f32>,
    /// `PlayerCarSLShiftRPM` — suggested shift RPM.
    #[serde(default)]
    pub sl_shift_rpm: Option<f32>,
    /// `PlayerCarSLBlinkRPM` — blink-all shift-light RPM.
    #[serde(default)]
    pub sl_blink_rpm: Option<f32>,
    /// Live `dcBrakeBias` as a percent (e.g. 66.5).
    #[serde(default)]
    pub brake_bias: Option<f32>,
    /// Live weight-jacker or CarSetup wedge, when the car exposes one.
    #[serde(default)]
    pub wedge: Option<f32>,
    /// Caution rising-edge count for the current session.
    #[serde(default)]
    pub cautions: i32,
}

/// Count session cautions from flag rising edges. Resets when the session changes.
#[derive(Debug, Clone, Default)]
pub struct CautionTracker {
    count: i32,
    prev_caution: bool,
    session_key: Option<(Option<i32>, Option<String>)>,
}

impl CautionTracker {
    pub fn observe(&mut self, frame: &mut TelemetryFrame) {
        let key = (frame.subsession_id, frame.session_type.clone());
        if self.session_key.as_ref() != Some(&key) {
            self.count = 0;
            self.prev_caution = false;
            self.session_key = Some(key);
        }
        if !frame.connected {
            frame.cautions = self.count;
            return;
        }
        let caution = is_caution_flag(frame.flag.as_deref());
        if caution && !self.prev_caution {
            self.count = self.count.saturating_add(1);
        }
        self.prev_caution = caution;
        frame.cautions = self.count;
    }
}

pub fn is_caution_flag(flag: Option<&str>) -> bool {
    matches!(
        flag,
        Some("yellow") | Some("caution") | Some("yellow_waving") | Some("caution_waving")
    )
}

impl TelemetryFrame {
    /// Live competitor furthest around the circuit (lap, then track %).
    fn leader_progress(&self) -> (i32, f32) {
        let leader = self
            .cars
            .iter()
            .filter(|c| !c.is_pace_car && c.lap > 0 && c.lap_dist_pct >= 0.0)
            .max_by(|a, b| {
                a.lap.cmp(&b.lap).then_with(|| {
                    a.lap_dist_pct
                        .partial_cmp(&b.lap_dist_pct)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            });
        match leader {
            Some(c) => (c.lap.max(0), c.lap_dist_pct),
            // No field snapshot — do not treat the player as lapped.
            None => (self.lap.max(0), self.player_lap_dist_pct),
        }
    }

    /// Session lap total minus whole laps the leader has put on this car.
    pub fn display_laps_total(&self) -> Option<i32> {
        self.display_laps_total_for(self.lap, self.player_lap_dist_pct)
    }

    /// Like [`Self::display_laps_total`] for a specific car (table focus).
    pub fn display_laps_total_for(&self, lap: i32, pct: f32) -> Option<i32> {
        let (lead_lap, leader_pct) = self.leader_progress();
        format::display_laps_total(self.laps_total, lap, pct, lead_lap, leader_pct)
    }
}

/// Player remaining / used tire sets. `255` means unlimited; `None` if the
/// session does not publish that var.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TireSets {
    #[serde(default)]
    pub available: Option<i32>,
    #[serde(default)]
    pub used: Option<i32>,
    #[serde(default)]
    pub dry_limit: Option<i32>,
    #[serde(default)]
    pub left_available: Option<i32>,
    #[serde(default)]
    pub left_used: Option<i32>,
    #[serde(default)]
    pub right_available: Option<i32>,
    #[serde(default)]
    pub right_used: Option<i32>,
    #[serde(default)]
    pub front_available: Option<i32>,
    #[serde(default)]
    pub front_used: Option<i32>,
    #[serde(default)]
    pub rear_available: Option<i32>,
    #[serde(default)]
    pub rear_used: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TireCorner {
    pub wear: Option<f32>,
    pub temp: Option<f32>,
    pub pressure: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RadioSpeaker {
    pub position: i32,
    pub car_number: String,
    pub name: String,
    pub active: bool,
    pub is_player: bool,
    pub is_pro: bool,
    pub group_icon: String,
    pub group_color: String,
    /// ISO2 country code from iRacing ClubName (e.g. `"us"`), when known.
    #[serde(default)]
    pub country_code: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LapLogRow {
    pub lap: i32,
    pub time: String,
    /// Display delta (e.g. `"+0.2"`); kept for IPC / legacy consumers.
    pub delta: String,
    /// Signed seconds vs baseline; preferred for color (neg = faster).
    #[serde(default)]
    pub delta_s: Option<f32>,
    #[serde(default)]
    pub temp: String,
    #[serde(default)]
    pub fuel: Option<String>,
    #[serde(default)]
    pub tires: Option<String>,
    #[serde(default)]
    pub incidents: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
}

impl LapLogRow {
    pub fn from_parts(
        lap: i32,
        time: String,
        delta_s: Option<f32>,
        temp: String,
        fuel: Option<String>,
        tires: Option<String>,
        incidents: Option<String>,
        tag: Option<String>,
    ) -> Self {
        let delta = delta_s
            .map(lap_log::signed_delta_1)
            .unwrap_or_else(|| "—".into());
        Self {
            lap,
            time,
            delta,
            delta_s,
            temp,
            fuel,
            tires,
            incidents,
            tag,
        }
    }

    /// Numeric delta: prefer `delta_s`, else parse `delta` string.
    pub fn delta_seconds(&self) -> Option<f32> {
        self.delta_s
            .or_else(|| lap_log::parse_delta_str(&self.delta))
    }
}

pub mod demo {
    use super::*;

    /// Deterministic standings order for demo churn (car_idx at each rank, P1 first).
    /// Reorders about every 2s so relative/standings row animation can be tested offline.
    fn demo_field_order(t: f64, field_size: usize, player_idx: usize) -> Vec<usize> {
        let n = field_size.max(1);
        let phase = (t / 2.0).floor() as i64;
        let mut order: Vec<usize> = (0..n).collect();
        order.rotate_left((phase.rem_euclid(n as i64)) as usize);
        if n >= 2 {
            let a = ((phase as usize).wrapping_mul(3)) % (n - 1);
            order.swap(a, a + 1);
            let b = ((phase as usize).wrapping_mul(5).wrapping_add(1)) % (n - 1);
            if b != a {
                order.swap(b, b + 1);
            }
        }
        // Keep the player near midfield, nudging ±1 so centered tables still animate.
        let mid = n / 2;
        let nudge = (phase.rem_euclid(3) - 1) as isize;
        let player_slot = (mid as isize + nudge).clamp(0, (n as isize) - 1) as usize;
        if let Some(cur) = order.iter().position(|&c| c == player_idx) {
            order.swap(cur, player_slot);
        }
        order
    }

    /// 1-based race position for a demo car at time `t`.
    fn demo_position(car_idx: i32, t: f64, field_size: i32, player_idx: i32) -> i32 {
        let n = field_size.max(1) as usize;
        let order = demo_field_order(t, n, player_idx.max(0) as usize);
        let idx = (car_idx.max(0) as usize).min(n.saturating_sub(1));
        order.iter().position(|&c| c == idx).unwrap_or(idx) as i32 + 1
    }

    fn demo_flag(t: f64) -> (Option<String>, Option<String>, bool) {
        // (flag, context, incident_warn). Dense cycle ~48s matching Python demo.
        let cyc = t % 48.0;
        if cyc < 3.0 {
            (
                Some("yellow".into()),
                Some("Caution — pace car out".into()),
                false,
            )
        } else if cyc < 5.0 {
            (Some("yellow".into()), Some("1 lap to green".into()), false)
        } else if cyc < 8.0 {
            (
                Some("green".into()),
                Some("Track clear — race on".into()),
                false,
            )
        } else if cyc < 11.0 {
            (
                Some("red".into()),
                Some("Session stopped — stand by".into()),
                false,
            )
        } else if cyc < 14.0 {
            (Some("blue".into()), Some("Car #19 +1.2s".into()), false)
        } else if cyc < 17.0 {
            (
                Some("debris".into()),
                Some("Debris on track — reduce speed".into()),
                false,
            )
        } else if cyc < 20.0 {
            (
                Some("white".into()),
                Some("Lap 49 of 50 — last lap next".into()),
                false,
            )
        } else if cyc < 23.0 {
            (
                Some("black".into()),
                Some("Report to the pits — penalty".into()),
                false,
            )
        } else if cyc < 26.0 {
            (
                Some("meatball".into()),
                Some("Mandatory pit — repairs required".into()),
                false,
            )
        } else if cyc < 29.0 {
            (
                Some("furled".into()),
                Some("Warning — next infraction is a penalty".into()),
                false,
            )
        } else if cyc < 32.0 {
            (
                Some("dq".into()),
                Some("Disqualified — exit the track".into()),
                false,
            )
        } else if cyc < 35.0 {
            (
                Some("crossed".into()),
                Some("Halfway — 25 laps to go".into()),
                false,
            )
        } else if cyc < 38.0 {
            (
                Some("checkered".into()),
                Some("Session complete — P4".into()),
                false,
            )
        } else if cyc < 41.0 {
            (
                Some("yellow".into()),
                Some("Caution — pace car out".into()),
                false,
            )
        } else if cyc < 44.0 {
            (None, None, true)
        } else {
            (
                Some("green".into()),
                Some("Track clear — race on".into()),
                false,
            )
        }
    }

    pub struct DemoFeed;

    impl DemoFeed {
        pub fn new() -> Self {
            Self
        }

        /// Tick using the shared host monotonic clock (keeps map prediction aligned).
        pub fn tick_at(&self, t: f64) -> TelemetryFrame {
            let lap_est = 90.0_f32;
            let player_i = 3i32;
            let field_size = 12i32;
            // Field order packs cars on track (Relative neighbors) and still
            // nudges continuously with time so map dots don't stutter in-phase.
            let order = demo_field_order(t, field_size as usize, player_i as usize);
            let player_rank = order
                .iter()
                .position(|&c| c == player_i as usize)
                .unwrap_or(0);
            const PLAYER_EST: f32 = 40.0;
            let mut cars = Vec::new();
            for i in 0..field_size {
                let rank = order
                    .iter()
                    .position(|&c| c == i as usize)
                    .unwrap_or(i as usize);
                // Positive EstTime delta vs player ⇒ ahead (legacy / gap fallback).
                let est = PLAYER_EST + (player_rank as f32 - rank as f32) * 1.5;
                // Track % from the same pack + slow cruise (Relative uses LapDistPct).
                let pct = ((est / lap_est) as f64 + t * 0.03).rem_euclid(1.0) as f32;
                let pos = demo_position(i, t, field_size, player_i);
                let f2 = (pos - 1) as f32 * 0.85;
                let licenses = ["A 4.12", "B 3.80", "A 2.99", "A 3.50", "C 2.10", "B 4.00"];
                let last_s = 88.0 + (i as f64) * 0.11;
                // Car 8 visits the demo pit once per lap: OnPitRoad only on the
                // lane span (not entry/exit blends), matching Python demo.
                let visit_pit =
                    i == 8 && ((est / lap_est) as f64 + t * 0.03).rem_euclid(1.0) as i32 % 3 == 0;
                let on_pit_lane = visit_pit && crate::track_path::pct_in_demo_pit_lane(pct);
                cars.push(CarRow {
                    car_idx: i,
                    position: pos,
                    class_position: pos,
                    car_number: format!("{}", 10 + i),
                    name: format!("Driver {}", i + 1),
                    gap: if pos == 1 {
                        "LEADER".into()
                    } else {
                        format!("+{f2:.1}")
                    },
                    last_lap: format!("1:{:05.2}", last_s - 60.0),
                    best_lap: format!("1:{:05.2}", last_s - 60.2),
                    last_lap_time_s: Some(last_s as f32),
                    best_lap_time_s: Some((last_s - 0.2) as f32),
                    irating: 1800 + i * 80,
                    irating_delta: None,
                    class_id: 0,
                    license: licenses[i as usize % licenses.len()].into(),
                    class_color: "#3aa0ff".into(),
                    on_pit: on_pit_lane,
                    in_pit: false,
                    on_track: true,
                    approaching_pits: false,
                    is_player: i == player_i,
                    is_speaking: (t as i32 / 3) % 12 == i,
                    is_pace_car: false,
                    lapping: false,
                    lap_ahead: false,
                    inactive: false,
                    lap_dist_pct: pct,
                    est_time: est,
                    f2_time: f2,
                    // Spread laps so demo shows blue (lapped) and red (lapper)
                    // traffic once finalize_frame applies proximity tints.
                    lap: match i {
                        0..=1 => 13, // lappers (ahead of player lap 12)
                        2..=3 => 12, // same lap as player (i=3)
                        4..=7 => 11,
                        _ => 10,
                    },
                    laps_completed: match i {
                        0..=1 => 12,
                        2..=3 => 11,
                        4..=7 => 10,
                        _ => 9,
                    },
                    speed_mps: 55.0 + (i as f32) * 1.5 + 3.0 * (t as f32 * 0.4).sin(),
                    status_kind: if on_pit_lane {
                        Some("pit".into())
                    } else {
                        None
                    },
                    car_flag: if i == 2 {
                        Some("blue".into())
                    } else if i == 5 {
                        Some("meatball".into())
                    } else {
                        None
                    },
                    country_code: Some(
                        [
                            "us", "gb", "de", "br", "au", "jp", "fr", "it", "ca", "es", "nl", "mx",
                        ][(i as usize) % 12]
                            .into(),
                    ),
                    steer_rad: 0.15 * ((t as f32 * 0.7) + i as f32).sin(),
                    gear: 3 + (i % 3),
                });
            }
            let player_pos = cars
                .iter()
                .find(|c| c.is_player)
                .map(|c| c.position)
                .unwrap_or(4);
            if let Some(p) = cars.iter_mut().find(|c| c.is_player) {
                p.car_number = "48".into();
                p.name = "L Troyer".into();
            }

            let player_pct = cars
                .iter()
                .find(|c| c.is_player)
                .map(|c| c.lap_dist_pct)
                .unwrap_or(0.0);

            let left_pos = (t * 0.45).sin() as f32;
            let right_pos = (t * 0.33 + 1.8).sin() as f32;
            let ahead_c = (0.5 + 0.5 * (t * 0.55).sin() as f32).clamp(0.0, 1.0);
            let behind_c = (0.5 + 0.5 * (t * 0.48 + 1.1).cos() as f32).clamp(0.0, 1.0);
            let radar = RadarState {
                left: true,
                right: true,
                left2: left_pos.abs() < 0.28,
                right2: right_pos.abs() < 0.22,
                left_pos,
                right_pos,
                left_label: "#19".into(),
                right_label: "#5".into(),
                ahead: Some(ahead_c),
                behind: Some(behind_c),
                clear_secs: None,
            };

            let speed_mps = 55.0 + 8.0 * (t * 0.7).sin() as f32;
            // Sweep through the shift-light band so Dash v3 LEDs light in demo.
            let rpm_phase = ((t * 0.35).sin() as f32 + 1.0) * 0.5;
            let rpm = 4500.0 + rpm_phase * 3800.0;
            let last_lap_s = Some(88.11);
            let best_lap_s = Some(87.90);
            let cur_lap_s = Some((t % lap_est as f64).max(1.0));
            let fuel_l = (18.0 - t as f32 * 0.12).max(1.5);
            let tire_temps = [85.0f32, 87.0, 82.0, 84.0];
            let tire_pressures = [179.0f32, 181.0, 175.0, 177.0];
            let tire_wear = [0.90f32, 0.86, 0.88, 0.84];
            let tire_corners = [
                TireCorner {
                    wear: Some(tire_wear[0]),
                    temp: Some(tire_temps[0]),
                    pressure: Some(tire_pressures[0]),
                },
                TireCorner {
                    wear: Some(tire_wear[1]),
                    temp: Some(tire_temps[1]),
                    pressure: Some(tire_pressures[1]),
                },
                TireCorner {
                    wear: Some(tire_wear[2]),
                    temp: Some(tire_temps[2]),
                    pressure: Some(tire_pressures[2]),
                },
                TireCorner {
                    wear: Some(tire_wear[3]),
                    temp: Some(tire_temps[3]),
                    pressure: Some(tire_pressures[3]),
                },
            ];
            let ers_pct = 55.0 + 25.0 * (t * 0.25).sin() as f32;
            let pit_flags = pit_service::LF_TIRE
                | pit_service::FUEL_FILL
                | pit_service::TEAROFF
                | pit_service::RF_TIRE;
            let mut pit_services = decode_pit_flags(pit_flags);
            if let Some(svc) = pit_services.iter_mut().find(|s| s.key == "rf_tire") {
                svc.checked = false;
            }

            let (flag, flag_context, incident_warn) = demo_flag(t);
            let pace_mode = if matches!(flag.as_deref(), Some("yellow") | Some("caution")) {
                2 // single-file restart while under demo yellow
            } else {
                4 // irsdk_PaceModeNotPacing
            };
            if pace_mode != 4 {
                cars.push(CarRow {
                    car_idx: 63,
                    position: 0,
                    class_position: 0,
                    car_number: "0".into(),
                    name: "Pace Car".into(),
                    gap: String::new(),
                    last_lap: String::new(),
                    best_lap: String::new(),
                    last_lap_time_s: None,
                    best_lap_time_s: None,
                    irating: 0,
                    irating_delta: None,
                    class_id: 0,
                    license: String::new(),
                    class_color: "#ffd23a".into(),
                    on_pit: false,
                    in_pit: false,
                    on_track: true,
                    approaching_pits: false,
                    is_player: false,
                    is_speaking: false,
                    is_pace_car: true,
                    lapping: false,
                    lap_ahead: false,
                    inactive: false,
                    lap_dist_pct: (player_pct + 0.08) % 1.0,
                    est_time: 0.0,
                    f2_time: 0.0,
                    lap: 0,
                    laps_completed: 0,
                    speed_mps: 24.5 + 1.2 * (t as f32 * 0.5).sin(),
                    status_kind: None,
                    car_flag: None,
                    country_code: None,
                    steer_rad: 0.0,
                    gear: 0,
                });
            }
            let secondary = if incident_warn {
                Some("Incidents 13/17".into())
            } else if (t as i32 % 14) < 2 {
                Some("Pit limiter active".into())
            } else {
                None
            };
            let d_sess = Some((t * 0.6).sin() * 0.45);
            let d_best = Some((t * 0.5).sin() * 0.35);
            let d_opt = Some((t * 0.5 + 0.5).sin() * 0.28);

            let radio_idx = ((t / 3.0) as i32).rem_euclid(12);
            let radio = cars
                .iter()
                .find(|c| c.car_idx == radio_idx)
                .map(|c| RadioSpeaker {
                    position: c.position,
                    car_number: c.car_number.clone(),
                    name: c.name.clone(),
                    active: true,
                    is_player: c.is_player,
                    is_pro: c.irating >= 4000,
                    group_icon: String::new(),
                    group_color: String::new(),
                    country_code: c.country_code.clone(),
                });

            let lead_lap = cars
                .iter()
                .filter(|c| !c.is_pace_car && c.lap > 0)
                .map(|c| c.lap)
                .max()
                .unwrap_or(12);
            let laps_total = 50;
            let session_laps_remain = Some((laps_total - lead_lap).max(0) as f32);

            let demo_cars = [
                "dallara f3",
                "porsche 963 gtp",
                "ferrari 296 gt3",
                "mx5 cup",
                "stockcars fordmustang2022",
                "nascar truck",
                "dirt sprint car",
            ];
            let car_path = demo_cars[(t / 6.0).floor() as usize % demo_cars.len()];

            TelemetryFrame {
                connected: true,
                in_car: true,
                session_time: t,
                session_state: 4,
                flag,
                flag_context,
                incident_warn,
                secondary,
                delta: d_sess,
                delta_session_best: d_sess,
                delta_best_lap: d_best,
                delta_optimal: d_opt,
                incidents_limit: 17,
                pit_limiter: (t as i32 % 14) < 2,
                speed_mps,
                rpm,
                redline: 8000.0,
                gear: 6,
                throttle: 0.72 + 0.18 * (t * 1.1).sin() as f32,
                brake: ((t * 0.7).sin() as f32).max(0.0) * 0.15,
                clutch: 0.0,
                steering: 0.1,
                abs_active: false,
                fuel_l,
                fuel_pct: (fuel_l / 60.0).clamp(0.02, 1.0),
                laps_fuel: (fuel_l / 0.48).max(0.0),
                position: player_pos,
                car_number: "48".into(),
                lap: 12,
                laps_total,
                lead_lap,
                incidents: 13,
                last_lap_s,
                best_lap_s,
                cur_lap_s,
                irating: 2500,
                irating_delta: None,
                sr_delta: None,
                license: "A 3.42".into(),
                track_num_turns: 11,
                tire_wear_l: 0.90,
                tire_wear_r: 0.86,
                track_temp: Some(32.0 + (t * 0.05).sin() as f32),
                air_temp: Some(24.0),
                skies: Some("Partly Cloudy".into()),
                humidity: Some(48.0),
                fog: Some(0.0),
                track_wetness: Some(5.0 + (t as f32 * 0.02).min(25.0)),
                rain_intensity: Some((5.0 + 10.0 * (t * 0.02).sin() as f32).max(0.0)),
                wind_dir: Some(((t * 0.05) % std::f64::consts::TAU) as f32),
                wind_vel: Some(3.2),
                cpu: Some("34%".into()),
                mem: Some("42%".into()),
                gpu: Some("41%".into()),
                fps: Some(144),
                chan_quality: Some(92.0),
                ffb_pct: Some(55.0 + 60.0 * (t * 1.7).sin().abs() as f32),
                pace_mode,
                pit_speed_limit_mps: Some(22.0),
                pace_car_speed_mps: cars
                    .iter()
                    .find(|c| c.is_pace_car)
                    .map(|c| c.speed_mps)
                    .filter(|v| *v > 0.5),
                ers_pct: Some(ers_pct),
                ers_mode: Some("Balanced".into()),
                have_hybrid: true,
                ers_battery_pct: Some(ers_pct),
                ers_boost_active: (t as i32 % 5) < 2,
                ers_p2p_active: (t as i32 % 7) < 2,
                player_lap_dist_pct: player_pct,
                lap_est_time: lap_est,
                track_id: Some(1),
                track_name: Some("Demo Speedpark".into()),
                car_path: Some(car_path.into()),
                session_time_of_day: Some(14.0 * 3600.0 + (t as f32 * 2.0) % 3600.0),
                session_type: Some("Race".into()),
                subsession_id: Some(9_001_001),
                race_split: Some(2),
                race_split_total: Some(5),
                pit_repairs_used: Some(0),
                sl_first_rpm: Some(6200.0),
                sl_last_rpm: Some(7800.0),
                sl_shift_rpm: Some(7600.0),
                sl_blink_rpm: Some(8000.0),
                brake_bias: Some(66.5),
                wedge: Some(0.0),
                tire_sets: super::TireSets {
                    available: Some(5),
                    used: Some(1),
                    dry_limit: Some(8),
                    left_available: Some(2),
                    left_used: Some(1),
                    right_available: Some(2),
                    right_used: Some(1),
                    ..Default::default()
                },
                radar: radar.clone(),
                radar_left: radar.left,
                radar_right: radar.right,
                sector_times: vec![Some(28.1), Some(31.4), None],
                lap_log: vec![],
                tire_temps,
                tire_pressures,
                tire_corners,
                pit_services,
                pit_active: (t as i32 % 12) < 3,
                pit_fuel_add_l: Some(18.5),
                pit_compound: Some(1),
                pit_repairs: Some(2),
                pit_laps_to_go: Some(6),
                pit_fuel_to_add: Some(18.5),
                radio_name: radio.as_ref().map(|r| r.name.clone()),
                radio,
                cars,
                fuel_max_l: 60.0,
                fuel_use_per_hour: 48.0,
                session_laps_remain,
                session_time_remain: Some(3300.0 - t as f32 * 0.5),
                ..Default::default()
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{demo_field_order, demo_position, DemoFeed};
        use crate::config::OverlayConfig;
        use crate::telemetry::tables::build_relative;

        #[test]
        fn demo_positions_are_unique_and_churn() {
            let field = 12i32;
            let player = 3i32;
            let phase0: Vec<i32> = (0..field)
                .map(|i| demo_position(i, 0.0, field, player))
                .collect();
            let phase1: Vec<i32> = (0..field)
                .map(|i| demo_position(i, 2.1, field, player))
                .collect();

            let mut sorted0 = phase0.clone();
            sorted0.sort_unstable();
            assert_eq!(sorted0, (1..=field).collect::<Vec<_>>());

            let mut sorted1 = phase1.clone();
            sorted1.sort_unstable();
            assert_eq!(sorted1, (1..=field).collect::<Vec<_>>());

            assert_ne!(phase0, phase1, "positions should change across phases");

            let order = demo_field_order(0.0, field as usize, player as usize);
            let player_slot = order.iter().position(|&c| c == player as usize).unwrap();
            let mid = (field as usize) / 2;
            assert!((player_slot as i32 - mid as i32).abs() <= 1);
        }

        #[test]
        fn demo_relative_key_order_churns_across_phases() {
            let feed = DemoFeed::new();
            let cfg = OverlayConfig::default();
            let f0 = feed.tick_at(0.0);
            let f1 = feed.tick_at(2.1);
            let keys = |cars: &[super::super::CarRow]| -> Vec<String> {
                build_relative(
                    cars,
                    &cfg,
                    90.0,
                    None,
                    4,
                    Some("Race"),
                    &serde_json::json!({}),
                    &serde_json::json!([]),
                )
                .into_iter()
                .filter(|r| !r.empty)
                .map(|r| r.key)
                .collect()
            };
            let k0 = keys(&f0.cars);
            let k1 = keys(&f1.cars);
            assert!(
                k0.iter().any(|k| k == "3"),
                "player key present in relative at t=0"
            );
            assert_ne!(
                k0, k1,
                "Relative key order should change when demo field order churns"
            );
        }

        #[test]
        fn demo_lap_dist_pct_moves_continuously() {
            let feed = DemoFeed::new();
            let a = feed.tick_at(1.0);
            let b = feed.tick_at(1.05);
            let car = 5usize;
            let pct_a = a.cars[car].lap_dist_pct;
            let pct_b = b.cars[car].lap_dist_pct;
            let delta = (pct_b - pct_a).abs();
            // Continuous formula advances ~0.03 * 0.05 = 0.0015 per 50ms.
            // Rank jumps used to be ~0.02 — reject anything near that scale.
            assert!(
                delta > 0.0 && delta < 0.01,
                "lap_dist_pct should nudge continuously, got delta={delta} ({pct_a} -> {pct_b})"
            );
        }

        #[test]
        fn demo_car_path_cycles_radar_designs() {
            let feed = DemoFeed::new();
            let a = feed.tick_at(0.0).car_path;
            let b = feed.tick_at(6.0).car_path;
            let c = feed.tick_at(12.0).car_path;
            assert!(a.as_ref().is_some_and(|s| !s.is_empty()));
            assert_ne!(a, b);
            assert_ne!(b, c);
            assert_eq!(a, feed.tick_at(42.0).car_path); // 7 slots × 6s
        }
    }
}

#[cfg(test)]
mod caution_tests {
    use super::{CautionTracker, TelemetryFrame};

    fn frame(flag: Option<&str>, sid: i32) -> TelemetryFrame {
        TelemetryFrame {
            connected: true,
            flag: flag.map(str::to_string),
            session_type: Some("Race".into()),
            subsession_id: Some(sid),
            ..Default::default()
        }
    }

    #[test]
    fn caution_tracker_counts_rising_edges_and_resets_on_session() {
        let mut tracker = CautionTracker::default();
        let mut green = frame(Some("green"), 1);
        tracker.observe(&mut green);
        assert_eq!(green.cautions, 0);

        let mut yellow = frame(Some("yellow"), 1);
        tracker.observe(&mut yellow);
        assert_eq!(yellow.cautions, 1);

        let mut still_yellow = frame(Some("yellow"), 1);
        tracker.observe(&mut still_yellow);
        assert_eq!(still_yellow.cautions, 1);

        let mut green2 = frame(Some("green"), 1);
        tracker.observe(&mut green2);
        let mut yellow2 = frame(Some("caution"), 1);
        tracker.observe(&mut yellow2);
        assert_eq!(yellow2.cautions, 2);

        let mut next = frame(Some("yellow"), 2);
        tracker.observe(&mut next);
        assert_eq!(next.cautions, 1);
    }
}
