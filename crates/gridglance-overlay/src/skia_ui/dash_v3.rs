//! Skia Dash v3 — replays the shared Dash v3 scene onto the canvas.

use super::canvas::Canvas;
use super::types::{Rect, Rgba};
use crate::config::OverlayConfig;
use crate::telemetry::TelemetryFrame;
use crate::widgets::dash_v3::{
    build_scene, build_view, fit_art, housing_rgba, layout_text, scene_text_scale, Op, Rgb, ART_H,
    ART_W, SECTION,
};

pub fn paint(
    c: &mut Canvas,
    cfg: &OverlayConfig,
    f: &TelemetryFrame,
    mono_secs: f64,
    edit_mode: bool,
) -> bool {
    c.clear_transparent();
    let blink = cfg.bool_key(SECTION, "shift_blink", true);
    let hz = cfg.f64_key(SECTION, "shift_blink_hz", 7.0) as f32;
    let view = build_view(cfg, f, blink, hz, mono_secs);
    paint_scene(c, &build_scene(&view, scene_text_scale(cfg)));
    f.connected || edit_mode
}

fn paint_scene(c: &mut Canvas, ops: &[Op]) {
    let (s, ox, oy) = fit_art(c.width() as f32, c.height() as f32);
    let at = |p: (f32, f32)| (ox + p.0 * s, oy + p.1 * s);
    let area = |r: &[f32; 4]| {
        let (l, t) = at((r[0], r[1]));
        let (r, b) = at((r[2], r[3]));
        Rect::from_ltrb(l, t, r, b)
    };
    let rgb = |c: Rgb| Rgba::rgb(c.0, c.1, c.2);
    for op in ops {
        match op {
            Op::Housing => {
                if let Some(art) = housing_rgba() {
                    c.draw_dash_housing(art, area(&[0.0, 0.0, ART_W, ART_H]));
                }
            }
            Op::Rect {
                ltrb,
                rgb: fill,
                radius,
            } => c.fill_rect(area(ltrb), rgb(*fill), radius * s),
            Op::Gradient { ltrb, left, right } => {
                c.fill_horizontal_gradient(area(ltrb), &[(0.0, rgb(*left)), (1.0, rgb(*right))]);
            }
            Op::Line {
                pts,
                rgb: ink,
                width,
            } => {
                let pts: Vec<_> = pts.iter().map(|p| at(*p)).collect();
                c.polyline(&pts, rgb(*ink), width * s, false);
            }
            Op::Disc {
                c: center,
                r,
                rgb: fill,
            } => {
                let (x, y) = at(*center);
                c.circle(x, y, r * s, rgb(*fill), true);
            }
            Op::Glow {
                c: center,
                r,
                rgb: glow,
                alpha,
            } => {
                let (x, y) = at(*center);
                c.radial_glow(x, y, r * s, rgb(*glow).with_alpha(*alpha));
            }
            Op::Text {
                runs,
                x,
                cy,
                align,
                max_w,
            } => {
                let line = layout_text(runs, *x, *cy, *align, *max_w, |run, scale| {
                    c.measure_roboto(&run.text, run.size * scale * s, run.weight) / s
                });
                for (run, run_x) in runs.iter().zip(&line.xs) {
                    let (px, py) = at((*run_x, line.baseline));
                    let size = run.size * line.scale * s;
                    c.text_roboto(&run.text, px, py, size, run.weight, rgb(run.rgb));
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn render_rgba(ops: &[Op], w: i32, h: i32) -> Vec<u8> {
    let mut canvas = Canvas::new(w, h).expect("canvas");
    canvas.clear_transparent();
    paint_scene(&mut canvas, ops);
    let mut px = canvas.to_bgra();
    for p in px.chunks_mut(4) {
        p.swap(0, 2);
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::demo::DemoFeed;

    #[test]
    fn dash_v3_paints_live_frame() {
        let cfg = OverlayConfig::default();
        let mut frame = DemoFeed::new().tick_at(4.0);
        let mut sticky = crate::telemetry::RelativeOrderHysteresis::default();
        crate::telemetry::finalize_frame(&mut frame, &cfg, &mut sticky, &mut 0, &mut 0);
        let mut canvas = Canvas::new(702, 460).expect("canvas");
        assert!(paint(&mut canvas, &cfg, &frame, 4.0, true));
        let opaque = canvas.to_bgra().chunks(4).filter(|px| px[3] > 200).count();
        assert!(
            opaque > 200_000,
            "housing should cover most of the panel: {opaque}"
        );
    }
}
