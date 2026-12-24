//! Skia CPU-raster overlay UI (native layered HWNDs → UpdateLayeredWindow).

mod anim;
mod canvas;
mod chrome;
mod dash;
pub(crate) mod dash_v3;
mod fuel_panel;
mod hwnd;
mod icons;
mod inputs_panel;
mod leaderboard_panel;
mod manager;
mod map;
mod mid_panels;
mod panels;
mod radar_panel;
mod simple_panels;
mod table;
mod tokens;
mod types;

pub use hwnd::{
    panel_click_through, set_table_wheel_rects, take_standings_click_y, take_table_wheel_rows,
};
pub use manager::{is_skia_panel, skia_overlay_enabled, SkiaPanelHost};
pub use simple_panels::system_panel_content_size;
pub use table::{standings_car_number_at, standings_content_size};
