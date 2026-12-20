//! The welcome's picture: Penjing's bonsai, drawn from plain shapes on a canvas (CUI has no paths: a trunk is a
//! tapering line, foliage is soft overlapping circles). It grows in on the first step, its foliage takes the accent
//! the person chooses, and a sun (a moon in the dark) rises behind it on the last step. Gentle on purpose: a slow
//! sway, about 20 frames a second, and only while the welcome is open. With reduced motion it is a still picture.

use crate::cui::{Color, Painter, Rect, alpha_of, mix, rgb};

/// Everything the picture needs for one frame. Colours are concrete (a token is only resolved when CUI draws it,
/// and the foliage mixes them).
#[derive(Clone, Copy)]
pub struct Scene {
    /// Seconds since the welcome opened, for the sway; 0 for a still picture.
    pub t: f32,
    /// 0..1: how far the trunk and branches have grown.
    pub grow: f32,
    /// 0..1: how far the foliage has come in (each cloud springs in a little after the last).
    pub leaves: f32,
    /// 0..1: how far the sun (or moon) has risen.
    pub sun: f32,
    pub accent: Color,
    pub strong: Color,
    pub subtle: Color,
    pub dark: bool,
}

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn ease_out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - clamp01(x)).powi(3)
}

/// Overshoots a little, then settles: the foliage "springs" in.
fn ease_out_back(x: f32) -> f32 {
    let x = clamp01(x);
    let (c1, c3) = (1.4, 2.4);
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

/// A point on a cubic Bezier curve.
fn bezier(p: [(f32, f32); 4], u: f32) -> (f32, f32) {
    let v = 1.0 - u;
    let (a, b, c, d) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
    (a * p[0].0 + b * p[1].0 + c * p[2].0 + d * p[3].0, a * p[0].1 + b * p[1].1 + c * p[2].1 + d * p[3].1)
}

/// A tapering stroke along a curve, drawn up to `upto` (0..1) of its length.
fn stroke(p: &Painter, pts: [(f32, f32); 4], upto: f32, from_w: f32, to_w: f32, c: Color) {
    const N: usize = 22;
    let last = (upto * N as f32).ceil() as usize;
    for i in 0..last.min(N) {
        let (u0, u1) = (i as f32 / N as f32, ((i + 1) as f32 / N as f32).min(upto));
        let w = from_w + (to_w - from_w) * u0;
        p.line(bezier(pts, u0), bezier(pts, u1), w, c);
        p.circle(bezier(pts, u1).0, bezier(pts, u1).1, w * 0.5, c); // round joints
    }
}

/// The foliage clouds: centre (from the pot's middle, at scale 1) and radius.
const CLOUDS: [(f32, f32, f32); 5] =
    [(-4.0, -186.0, 40.0), (-64.0, -132.0, 31.0), (62.0, -160.0, 33.0), (-32.0, -166.0, 27.0), (30.0, -132.0, 23.0)];
/// Each cloud is a few circles: offset (in radii) and size.
const PUFFS: [(f32, f32, f32); 5] =
    [(0.0, 0.0, 1.0), (-0.55, 0.18, 0.72), (0.55, 0.12, 0.74), (-0.2, -0.45, 0.68), (0.32, -0.36, 0.6)];

pub fn paint(p: &Painter, r: Rect, s: &Scene) {
    let k = (r.w / 300.0).min(r.h / 316.0);
    let cx = r.x + r.w * 0.5;
    let base = r.y + r.h * 0.84;
    let at = |dx: f32, dy: f32| (cx + dx * k, base + dy * k);

    // The panel: a soft wash of the accent.
    p.rect_gradient(r, 18.0, alpha_of(s.subtle, if s.dark { 0.9 } else { 0.95 }), alpha_of(s.subtle, 0.25));

    // The sun (light) or the moon (dark), behind the tree, rising on the last step.
    if s.sun > 0.01 {
        let e = ease_out_cubic(s.sun);
        let (sx, sy) = at(70.0, -150.0 - 50.0 * e);
        let core = if s.dark { rgb(0xE8ECF4) } else { mix(rgb(0xFFD27A), s.accent, 0.12) };
        for (rad, a) in [(58.0, 0.08), (44.0, 0.14), (34.0, 0.22)] {
            p.circle(sx, sy, rad * k, alpha_of(core, a * e));
        }
        p.circle(sx, sy, 24.0 * k, alpha_of(core, e));
    }

    // Floating specks: pollen by day, fireflies at night. Slow, looping.
    if s.t > 0.0 {
        for i in 0..5 {
            let f = i as f32;
            let ph = s.t * (0.11 + 0.03 * f) + f * 1.7;
            let x = cx + ((ph * 0.9).sin() * 110.0 + (f - 2.0) * 22.0) * k;
            let y = r.y + r.h * (0.75 - (ph * 0.37).rem_euclid(1.0) * 0.6);
            let c = if s.dark { mix(rgb(0xFFF3B0), s.accent, 0.3) } else { s.strong };
            p.circle(x, y, 2.2 * k, alpha_of(c, 0.35 * clamp01(s.leaves)));
        }
    }

    // The shadow on the table, then the pot: a rim over a body that narrows to its foot.
    let clay = if s.dark { rgb(0xB24A12) } else { rgb(0xC64600) };
    let clay_dark = mix(clay, rgb(0x000000), 0.22);
    let (x0, y0) = at(-82.0, 34.0);
    p.rect(rect(x0, y0, 164.0 * k, 8.0 * k), 4.0 * k, alpha_of(rgb(0x000000), if s.dark { 0.35 } else { 0.12 }));
    // Thin slices, so the sides read as a smooth taper, darkening towards the foot.
    const SLICES: usize = 26;
    for i in 0..SLICES {
        let f = i as f32 / (SLICES - 1) as f32;
        let w = (112.0 - 34.0 * f) * k;
        let (_, y) = at(0.0, 6.0 + 26.0 * f);
        p.rect(rect(cx - w * 0.5, y, w, 1.6 * k), 0.0, mix(clay, clay_dark, f));
    }
    let (rx, ry) = at(-64.0, -6.0);
    p.rect(rect(rx, ry, 128.0 * k, 13.0 * k), 4.0 * k, clay);
    let (sx, sy) = at(-56.0, -10.0);
    p.rect(rect(sx, sy, 112.0 * k, 5.0 * k), 2.0 * k, rgb(0x4A3426));

    // The trunk and two branches, swaying a little more towards the top.
    let sway = |u: f32, ph: f32| (s.t * 0.7 + ph).sin() * 2.0 * k * u * u;
    let bark = if s.dark { rgb(0x9A7350) } else { rgb(0x6B4A2F) };
    let trunk = [at(0.0, -8.0), at(-20.0, -54.0), at(16.0, -100.0), at(-4.0, -150.0)];
    let trunk = [
        trunk[0],
        (trunk[1].0 + sway(0.33, 0.0), trunk[1].1),
        (trunk[2].0 + sway(0.66, 0.0), trunk[2].1),
        (trunk[3].0 + sway(1.0, 0.0), trunk[3].1),
    ];
    let g = ease_out_cubic(s.grow);
    stroke(p, trunk, clamp01(g * 1.35), 17.0 * k, 7.0 * k, bark);
    let bg = clamp01((g - 0.45) / 0.55);
    if bg > 0.0 {
        let a = bezier(trunk, 0.55);
        let b = bezier(trunk, 0.78);
        let left = [a, (a.0 - 18.0 * k, a.1 - 6.0 * k), (a.0 - 40.0 * k, a.1 - 12.0 * k), at(-62.0 + 0.0, -126.0)];
        let right = [b, (b.0 + 18.0 * k, b.1 - 4.0 * k), (b.0 + 40.0 * k, b.1 - 14.0 * k), at(60.0, -156.0)];
        stroke(p, left, bg, 7.0 * k, 3.5 * k, bark);
        stroke(p, right, bg, 7.0 * k, 3.5 * k, bark);
    }

    // The foliage: each cloud springs in after the one before, and sways on its own rhythm.
    let deep = mix(s.strong, rgb(0x000000), if s.dark { 0.25 } else { 0.1 });
    let light = mix(s.accent, rgb(0xFFFFFF), if s.dark { 0.15 } else { 0.35 });
    for (n, &(dx, dy, rad)) in CLOUDS.iter().enumerate() {
        let grow = ease_out_back(s.leaves * 1.3 - n as f32 * 0.07);
        if grow <= 0.01 {
            continue;
        }
        let ph = n as f32 * 1.3;
        let (ox, oy) = ((s.t * 0.9 + ph).sin() * 2.5 * k, (s.t * 0.7 + ph).cos() * 1.0 * k);
        let (x, y) = at(dx, dy);
        let (x, y) = (x + ox, y + oy);
        let rr = rad * k * grow;
        // A darker underside first, then the accent, then a light top.
        p.circle(x, y + rr * 0.18, rr * 1.02, deep);
        for (i, &(px, py, pr)) in PUFFS.iter().enumerate() {
            let c = if i == 0 { s.accent } else { mix(s.accent, s.strong, 0.25 + 0.1 * i as f32) };
            p.circle(x + px * rr, y + py * rr, pr * rr, c);
        }
        // A soft light where the sun falls: low and small, so it reads as light, not as a spot.
        p.circle(x - rr * 0.28, y - rr * 0.42, rr * 0.3, alpha_of(light, 0.32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_easings_start_at_0_and_end_at_1() {
        for f in [ease_out_cubic, ease_out_back] {
            assert!(f(0.0).abs() < 1e-5 && (f(1.0) - 1.0).abs() < 1e-5);
            assert_eq!(f(-3.0), f(0.0));
            assert_eq!(f(9.0), f(1.0));
        }
        // The spring overshoots a little and no more.
        let peak = (0..=100).map(|i| ease_out_back(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!(peak > 1.0 && peak < 1.15, "{peak}");
    }

    #[test]
    fn a_curve_runs_from_its_first_point_to_its_last() {
        let p = [(0.0, 0.0), (1.0, 2.0), (3.0, 2.0), (4.0, 0.0)];
        assert_eq!(bezier(p, 0.0), (0.0, 0.0));
        assert_eq!(bezier(p, 1.0), (4.0, 0.0));
    }
}
