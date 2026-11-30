//! Bot characters, redrawn by eye from the real app's Create New Bot grid and
//! its animated faces (clean room: vector outlines drawn here, nothing copied).
//! 13 shapes (blob, cloud, square, sparkle, clover, heart, flower, teardrop,
//! tablet, wedge, house, star, hex), each filled with the Bot's colour and given
//! two small white pill eyes. Motion is driven by time:
//! idle (a three-quarter pose that breathes, drifts and blinks), working (turning
//! on the spot: the eyes slide across, vanish side-on, come back as dots or
//! pills, and the outline squashes), speaking and listening (voice chats).

use egui::epaint::{Mesh, Vertex};
use egui::{pos2, vec2, Color32, Painter, Pos2, Shape, Stroke, TextureHandle, Vec2};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

pub const SHAPES: [&str; 13] = ["Blob", "Cloud", "Square", "Sparkle", "Clover", "Heart", "Flower", "Teardrop", "Tablet", "Wedge", "House", "Star", "Hex"];

/// How a face moves right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Drawn once in the three-quarter pose (the shape picker grid).
    Still,
    /// Facing you, breathing and blinking (the Create New Bot preview).
    Front,
    Idle,
    Working,
    /// The Bot is talking; 0..1 how loud.
    Speaking(f32),
    Listening,
}

const SAMPLES: usize = 96;
const TABLE: usize = 360;
/// One working turn, as in the real rail face (about 3 s).
const TURN_SECONDS: f32 = 3.0;

fn superellipse(a: f32, n: f32) -> f32 {
    let (c, s) = (a.cos().abs(), a.sin().abs());
    (c.powf(n) + s.powf(n)).powf(-1.0 / n)
}

/// Splits each edge into `k` pieces, then rounds the corners with Chaikin cuts.
fn rounded(vertices: &[Vec2], k: usize, passes: usize) -> Vec<Vec2> {
    let n = vertices.len();
    let mut pts = Vec::with_capacity(n * k);
    for i in 0..n {
        let (a, b) = (vertices[i], vertices[(i + 1) % n]);
        for j in 0..k {
            pts.push(a + (b - a) * (j as f32 / k as f32));
        }
    }
    for _ in 0..passes {
        let m = pts.len();
        let mut next = Vec::with_capacity(m * 2);
        for i in 0..m {
            let (a, b) = (pts[i], pts[(i + 1) % m]);
            next.push(a * 0.75 + b * 0.25);
            next.push(a * 0.25 + b * 0.75);
        }
        pts = next;
    }
    pts
}

/// Turns an outline (around the origin) into radius-by-angle, 1° steps.
fn polar(points: &[Vec2]) -> Vec<f32> {
    let mut table = vec![0.0f32; TABLE];
    let m = points.len();
    for i in 0..m {
        let (a, b) = (points[i], points[(i + 1) % m]);
        for s in 0..8 {
            let q = a + (b - a) * (s as f32 / 8.0);
            let ang = q.y.atan2(q.x).rem_euclid(TAU);
            let bin = ((ang / TAU * TABLE as f32) as usize).min(TABLE - 1);
            table[bin] = table[bin].max(q.length());
        }
    }
    // Fill any empty bins from their neighbours.
    for _ in 0..4 {
        for i in 0..TABLE {
            if table[i] == 0.0 {
                let (p, n) = (table[(i + TABLE - 1) % TABLE], table[(i + 1) % TABLE]);
                table[i] = p.max(n);
            }
        }
    }
    table
}

fn star_points(arms: usize, outer: f32, inner: f32, turn: f32) -> Vec<Vec2> {
    (0..arms * 2)
        .map(|i| {
            let a = turn + i as f32 * PI / arms as f32;
            let r = if i % 2 == 0 { outer } else { inner };
            vec2(a.cos() * r, a.sin() * r)
        })
        .collect()
}

fn regular(k: usize, r: f32, turn: f32) -> Vec<Vec2> {
    (0..k).map(|i| {
        let a = turn + i as f32 * TAU / k as f32;
        vec2(a.cos() * r, a.sin() * r)
    }).collect()
}

/// Shapes drawn from corner points or a curve, as radius tables.
fn table(shape: usize) -> &'static [f32] {
    static TABLES: OnceLock<Vec<Vec<f32>>> = OnceLock::new();
    let all = TABLES.get_or_init(|| {
        let mut t = vec![Vec::new(); SHAPES.len()];
        // Square: a soft square, a little tilted like the real picker's.
        t[2] = polar(&rounded(&[vec2(-0.8, -0.8), vec2(0.8, -0.8), vec2(0.8, 0.8), vec2(-0.8, 0.8)], 6, 3));
        // Sparkle: a four-point star with plump, rounded points.
        t[3] = polar(&rounded(&star_points(4, 1.05, 0.56, -PI / 2.0), 2, 4));
        // Heart: broad, shallow lobes and a big soft point at the bottom
        // (the real one is plump, close to a rounded shield).
        let heart = [
            vec2(0.0, 0.92), vec2(-0.98, -0.02), vec2(-0.95, -0.55), vec2(-0.62, -0.84), vec2(-0.22, -0.78),
            vec2(0.0, -0.6), vec2(0.22, -0.78), vec2(0.62, -0.84), vec2(0.95, -0.55), vec2(0.98, -0.02),
        ];
        t[5] = polar(&rounded(&heart, 2, 4));
        // Wedge: a rounded triangle pointing right.
        // Fuller: the sides bow out a little and the corners are rounder.
        t[9] = polar(&rounded(&[vec2(-0.85, -1.0), vec2(0.25, -0.62), vec2(1.12, 0.12), vec2(0.2, 0.72), vec2(-0.92, 0.98), vec2(-1.02, 0.0)], 2, 5));
        // House: a soft pentagon with a pitched roof.
        t[10] = polar(&rounded(&[vec2(0.0, -1.0), vec2(0.88, -0.32), vec2(0.8, 0.86), vec2(-0.8, 0.86), vec2(-0.88, -0.32)], 4, 3));
        // Star: six chunky, rounded arms.
        t[11] = polar(&rounded(&star_points(6, 1.0, 0.66, -PI / 2.0), 2, 5));
        // Hex: a soft hexagon, point up.
        t[12] = polar(&rounded(&regular(6, 0.98, -PI / 2.0), 5, 3));
        t
    });
    &all[shape % SHAPES.len()]
}

fn lookup(t: &[f32], a: f32) -> f32 {
    let f = a.rem_euclid(TAU) / TAU * TABLE as f32;
    let i = f as usize % TABLE;
    let j = (i + 1) % TABLE;
    let w = f.fract();
    t[i] * (1.0 - w) + t[j] * w
}

/// The outline of `shape` at angle `a` (0 = right, y grows down), about unit size.
fn radius(shape: usize, a: f32) -> f32 {
    match shape % SHAPES.len() {
        // Blob: a round body with a soft bump at the upper right.
        0 => 0.93 + 0.07 * (a + 0.8).cos() + 0.025 * (2.0 * a + 2.4).cos(),
        // Cloud: lumpy all round, bigger bumps on top.
        // Cloud: overlapping round puffs, two big ones on top (like Dottie).
        // A soft, rounded blob: one big puff with smaller ones blended in,
        // as the real Dottie reads at chip size (gentle bumps, no corners).
        1 => circles(a, &[(-0.2, 0.04, 0.72), (0.28, -0.08, 0.64), (-0.1, -0.26, 0.6), (0.1, 0.24, 0.6)]),
        // Clover: four big round leaves (a union of circles, softly joined).
        4 => lobes(a, 4, 0.45, 0.55, PI / 8.0),
        // Flower: six chunky round petals.
        6 => lobes(a, 6, 0.6, 0.4, 0.0),
        // Teardrop: round body, a point to the upper left.
        7 => {
            let towards = ((a - (-PI / 2.0 - 0.45)).cos()).max(0.0);
            0.84 + 0.26 * towards.powf(7.0)
        }
        // Tablet: a wide pill.
        8 => superellipse(a, 2.8) * 0.9,
        s => lookup(table(s), a),
    }
}

/// Distance to the edge of `k` circles (radius `rc`, centres `d` out from
/// the middle) along angle `a`, with the creases between them softened.
fn lobes(a: f32, k: usize, d: f32, rc: f32, turn: f32) -> f32 {
    let mut sum = 0.0f32;
    let sharp = 28.0;
    for i in 0..k {
        let delta = a - (turn + i as f32 * TAU / k as f32);
        let (c, sn) = (delta.cos(), delta.sin());
        let disc = rc * rc - d * d * sn * sn;
        let t = if disc > 0.0 { d * c + disc.sqrt() } else { 0.0 };
        sum += (sharp * t).exp();
    }
    (sum.ln() / sharp).max(0.3)
}

/// Distance to the edge of a union of circles `(x, y, r)` along angle `a`.
fn circles(a: f32, list: &[(f32, f32, f32)]) -> f32 {
    let (ux, uy) = (a.cos(), a.sin());
    let sharp = 28.0;
    let mut sum = 0.0f32;
    for &(x, y, r) in list {
        let along = x * ux + y * uy;
        let disc = r * r - (x * x + y * y) + along * along;
        let t = if disc > 0.0 { along + disc.sqrt() } else { 0.0 };
        sum += (sharp * t).exp();
    }
    (sum.ln() / sharp).max(0.3)
}

/// How far each shape leans in the three-quarter pose (radians), as in the
/// real picker: the square, house and hex tilt left, the sparkle, star and
/// wedge right.
fn tilt(shape: usize) -> f32 {
    match shape % SHAPES.len() {
        2 => -0.36,
        3 => 0.18,
        7 => -0.12,
        8 => -0.08,
        9 => 0.22,
        10 => -0.3,
        11 => 0.22,
        12 => -0.32,
        _ => 0.0,
    }
}

/// Width and height scale per shape (the blob and tablet are wider than tall).
fn aspect(shape: usize) -> (f32, f32) {
    match shape % SHAPES.len() {
        0 => (1.0, 0.92),
        // The real Dottie is a little wider than tall (about 22 × 19 in the chip).
        1 => (1.04, 0.94),
        8 => (1.0, 0.74),
        5 => (1.0, 0.9),
        _ => (0.94, 0.94),
    }
}

/// The pose at time `t` (seconds).
struct Pose {
    sx: f32,
    sy: f32,
    spin: f32,
    bob: f32,
    /// Where the eyes sit, in units of the face radius.
    eye_x: f32,
    eye_y: f32,
    gap: f32,
    slant: f32,
    eye_alpha: f32,
    squeeze: f32,
    round_eyes: bool,
}

const THREE_QUARTER: (f32, f32, f32, f32) = (0.3, -0.24, 0.36, 0.32);

fn blinking(t: f32) -> bool {
    ((t / 4.3).fract() * 4.3 - 4.15).abs() < 0.07
}

fn pose(motion: Motion, t: f32, seed: f32) -> Pose {
    let t = t + seed;
    let (qx, qy, qgap, qslant) = THREE_QUARTER;
    let mut p = Pose { sx: 1.0, sy: 1.0, spin: -0.12, bob: 0.0, eye_x: qx, eye_y: qy, gap: qgap, slant: qslant, eye_alpha: 1.0, squeeze: 1.0, round_eyes: false };
    let breathe = |p: &mut Pose| {
        let b = (t * TAU / 3.4).sin();
        p.sy = 1.0 + 0.025 * b;
        p.sx = 1.0 - 0.012 * b;
        p.bob = -0.035 * b;
    };
    match motion {
        Motion::Still => {}
        Motion::Front => {
            breathe(&mut p);
            p.spin = 0.0;
            p.eye_x = 0.02 * (t * 0.8).sin();
            p.eye_y = 0.1;
            p.gap = 0.46;
            p.slant = 0.0;
            if blinking(t) {
                p.squeeze = 0.15;
            }
        }
        Motion::Idle => {
            breathe(&mut p);
            p.eye_x = qx + 0.04 * (t * 0.9).sin() + 0.02 * (t * 2.3).sin();
            p.eye_y = qy + 0.03 * (t * 0.7).cos();
            if blinking(t) {
                p.squeeze = 0.15;
            }
        }
        Motion::Working => {
            // Start in the three-quarter pose and keep turning.
            let phi = (t / TURN_SECONDS).fract() * TAU + 0.7;
            let (side, facing) = (phi.sin(), phi.cos());
            p.eye_x = 0.46 * side;
            p.eye_y = 0.1 - 0.36 * side.abs();
            p.gap = 0.46 - 0.12 * side.abs();
            p.slant = 0.34 * side;
            p.eye_alpha = ((facing + 0.2) * 3.0).clamp(0.0, 1.0);
            p.squeeze = 0.45 + 0.55 * facing.abs();
            p.sx = 0.88 + 0.12 * facing.abs();
            p.sy = 1.0 + 0.07 * (2.0 * phi).sin().abs();
            p.spin = 0.35 * side;
            p.bob = -0.04 * (2.0 * phi).sin();
            // The real face shows round dot eyes while it works.
            p.round_eyes = true;
        }
        Motion::Speaking(level) => {
            let pulse = (t * 11.0).sin().abs() * (0.4 + 0.6 * level);
            p.sy = 1.0 + 0.06 * pulse;
            p.sx = 1.0 - 0.03 * pulse;
            p.bob = -0.05 * pulse;
            p.spin = 0.0;
            p.eye_x = 0.08;
            p.eye_y = 0.0;
            p.gap = 0.44;
            p.slant = 0.1;
            p.round_eyes = true;
        }
        Motion::Listening => {
            let lean = (t * 1.6).sin();
            p.spin = 0.0;
            p.eye_x = 0.1 + 0.05 * lean;
            p.eye_y = -0.06;
            p.gap = 0.44;
            p.slant = 0.12;
            p.sy = 1.0 + 0.015 * lean;
            p.round_eyes = true;
            if blinking(t) {
                p.squeeze = 0.15;
            }
        }
    }
    p
}

fn outline(shape: usize, center: Pos2, size: f32, p: &Pose) -> Vec<Pos2> {
    let (ax, ay) = aspect(shape);
    let r = size / 2.0;
    let (cs, sn) = (p.spin.cos(), p.spin.sin());
    (0..SAMPLES)
        .map(|i| {
            let a = i as f32 / SAMPLES as f32 * TAU;
            let rr = radius(shape, a) * r;
            // Turn the shape, then squash it for the pose.
            let (x, y) = (a.cos() * rr * ax, a.sin() * rr * ay);
            let (x, y) = (x * cs - y * sn, x * sn + y * cs);
            center + vec2(x * p.sx, y * p.sy + p.bob * r)
        })
        .collect()
}

/// Fills a star-shaped outline as a fan from its centre, with a hairline of the
/// same colour so the edge is smooth. A picture is clipped to the outline.
fn fill(painter: &Painter, center: Pos2, pts: &[Pos2], color: Color32, texture: Option<&TextureHandle>, size: f32) {
    let mut mesh = match texture {
        Some(t) => Mesh::with_texture(t.id()),
        None => Mesh::default(),
    };
    let uv = |q: Pos2| if texture.is_some() { pos2((q.x - center.x) / size + 0.5, (q.y - center.y) / size + 0.5) } else { egui::epaint::WHITE_UV };
    let tint = if texture.is_some() { Color32::WHITE } else { color };
    mesh.vertices.push(Vertex { pos: center, uv: uv(center), color: tint });
    for q in pts {
        mesh.vertices.push(Vertex { pos: *q, uv: uv(*q), color: tint });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
    if texture.is_none() {
        painter.add(Shape::closed_line(pts.to_vec(), Stroke::new(0.8, color)));
    }
}

fn eyes(painter: &Painter, center: Pos2, size: f32, shape: usize, p: &Pose) {
    if p.eye_alpha <= 0.02 {
        return;
    }
    let (ax, ay) = aspect(shape);
    let r = size / 2.0;
    let white = Color32::WHITE.gamma_multiply(p.eye_alpha);
    let base = center + vec2(p.eye_x * r * ax * p.sx, (p.eye_y + p.bob) * r * ay * p.sy);
    let gap = p.gap * r;
    // Small faces (the name chip, the working line) get slightly bigger,
    // more slanted eyes so they still read, as in the real chip.
    let small = size < 30.0;
    let h = 0.38 * r * p.squeeze * if small { 1.5 } else { 1.0 };
    let w = (0.17 * r * if small { 1.35 } else { 1.0 }).max(1.6);
    let gap = gap * if small { 1.1 } else { 1.0 };
    for side in [-0.5f32, 0.5] {
        let c = base + vec2(side * gap, 0.0);
        if p.round_eyes {
            painter.circle_filled(c, (0.14 * r).max(1.4) * p.squeeze.max(0.35), white);
        } else {
            // Short pills, leaning with the pose. The real ones lean like "\"
            // (top towards the back of the head) when the face looks right.
            let half = ((h - w) / 2.0).max(0.0);
            let lean = vec2(p.slant * if small { 1.1 } else { 0.45 } * half, 0.0);
            let a = c + vec2(0.0, -half) - lean;
            let b = c + vec2(0.0, half) + lean;
            painter.line_segment([a, b], Stroke::new(w, white));
            painter.circle_filled(a, w / 2.0, white);
            painter.circle_filled(b, w / 2.0, white);
        }
    }
}

static REDUCE_MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Settings → Reduce motion (set every frame by the app).
pub fn set_reduce_motion(on: bool) {
    REDUCE_MOTION.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Extra movement on top of a pose, in fractions of the face's size:
/// ambient wandering and leaning towards the pointer.
#[derive(Clone, Copy, Default, Debug)]
pub struct Nudge {
    pub dx: f32,
    pub dy: f32,
    pub spin: f32,
    pub eye_dx: f32,
    pub eye_dy: f32,
    /// Taller (+) or squatter (−).
    pub squash: f32,
    /// 0..1: turn to face you (the real rail does this on hover).
    pub front: f32,
}

impl Nudge {
    pub fn scaled(self, k: f32) -> Self {
        Self { dx: self.dx * k, dy: self.dy * k, spin: self.spin * k, eye_dx: self.eye_dx * k, eye_dy: self.eye_dy * k, squash: self.squash * k, front: self.front }
    }
}

fn hash01(seed: u64, k: u64) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k.wrapping_mul(0xC2B2_AE3D_27D4_EB4F).wrapping_add(0x1656_67B1);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x % 10_000) as f32 / 10_000.0
}

/// Ambient life for a calm character: a slow wander and wobble, the eyes
/// drifting, and every few seconds (at a moment picked per Bot, so Bots
/// never move together) a little hop, a look around, a turn or a wiggle.
/// Stays within about a tenth of the face's size, so nothing shifts.
pub fn ambient(seed: u64, time: f64) -> Nudge {
    let s = (seed % 997) as f32 * 0.731 + 1.3;
    let t = time as f32;
    let mut n = Nudge {
        dx: 0.028 * (t * 0.47 + s * 1.7).sin() + 0.014 * (t * 1.13 + s * 0.4).sin(),
        dy: 0.018 * (t * 0.61 + s * 2.3).sin(),
        spin: 0.05 * (t * 0.83 + s).sin(),
        eye_dx: 0.05 * (t * 0.37 + s * 3.1).sin(),
        eye_dy: 0.03 * (t * 0.29 + s * 1.9).cos(),
        ..Nudge::default()
    };
    let slot = 4.5 + 3.5 * hash01(seed, 0);
    let tt = t + s * 2.1;
    let k = (tt / slot).floor().max(0.0) as u64;
    let local = tt - k as f32 * slot;
    let start = hash01(seed, k * 3 + 1) * (slot - 1.6);
    let u = (local - start) / 1.4;
    if (0.0..=1.0).contains(&u) {
        let bump = (u * PI).sin();
        match (hash01(seed, k * 3 + 2) * 4.0) as u32 {
            0 => {
                // A little hop: up and stretched, then back down.
                n.dy -= 0.085 * bump.powf(0.8);
                n.squash += 0.05 * bump - 0.04 * (1.0 - bump) * (u < 0.15 || u > 0.85) as u8 as f32;
            }
            1 => {
                // Look around: the eyes glance one way, then the other.
                n.eye_dx += 0.2 * (u * TAU).sin();
                n.eye_dy -= 0.05 * bump;
            }
            2 => {
                // Turn a little to one side and back.
                let dir = if hash01(seed, k * 3 + 3) > 0.5 { 1.0 } else { -1.0 };
                n.spin += 0.2 * dir * bump;
                n.eye_dx += 0.12 * dir * bump;
                n.dx += 0.02 * dir * bump;
            }
            _ => {
                // A happy wiggle.
                n.spin += 0.1 * (u * 3.0 * TAU).sin() * bump;
            }
        }
    }
    n
}

/// Draws a Bot's character (or its picture clipped to the shape).
#[allow(clippy::too_many_arguments)]
pub fn draw(painter: &Painter, center: Pos2, size: f32, shape: usize, color: Color32, picture: Option<&TextureHandle>, motion: Motion, time: f64, seed: u64) {
    draw_nudged(painter, center, size, shape, color, picture, motion, time, seed, Nudge::default());
}

/// `draw` plus ambient movement or a lean towards the pointer.
#[allow(clippy::too_many_arguments)]
pub fn draw_nudged(painter: &Painter, center: Pos2, size: f32, shape: usize, color: Color32, picture: Option<&TextureHandle>, motion: Motion, time: f64, seed: u64, n: Nudge) {
    let seed = (seed % 97) as f32 * 0.37;
    let mut p = pose(motion, time as f32, seed);
    if motion != Motion::Front {
        p.spin += tilt(shape);
    }
    if n.front > 0.0 {
        let f = pose(Motion::Front, time as f32, seed);
        let k = n.front.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * k;
        p.spin = mix(p.spin, 0.0);
        p.eye_x = mix(p.eye_x, f.eye_x);
        p.eye_y = mix(p.eye_y, f.eye_y);
        p.gap = mix(p.gap, f.gap);
        p.slant = mix(p.slant, f.slant);
    }
    p.spin += n.spin;
    // Keep the eyes well inside the outline whatever the nudge.
    p.eye_x = (p.eye_x + n.eye_dx).clamp(-0.4, 0.4);
    p.eye_y = (p.eye_y + n.eye_dy).clamp(-0.34, 0.26);
    p.sy *= 1.0 + n.squash;
    p.sx *= 1.0 - 0.5 * n.squash;
    let center = center + vec2(n.dx, n.dy) * size;
    let pts = outline(shape, center, size, &p);
    fill(painter, center, &pts, color, picture, size);
    if picture.is_none() {
        eyes(painter, center, size, shape, &p);
    }
}

/// The character as a standalone SVG for the phone page: the same outline and
/// eyes the window draws, facing you (`front`) or in the three-quarter pose.
/// `fill` is a CSS colour such as "#f93498".
pub fn svg(shape: usize, fill: &str, front: bool) -> String {
    let shape = shape.min(SHAPES.len() - 1);
    let mut p = pose(if front { Motion::Front } else { Motion::Still }, 0.0, 0.0);
    if !front {
        p.spin += tilt(shape);
    }
    let (size, c) = (100.0, pos2(0.0, 0.0));
    let pts = outline(shape, c, size, &p);
    let (ax, ay) = aspect(shape);
    let r = size / 2.0;
    let base = c + vec2(p.eye_x * r * ax * p.sx, (p.eye_y + p.bob) * r * ay * p.sy);
    let gap = p.gap * r;
    let h = 0.38 * r * p.squeeze;
    let w = 0.17 * r;
    let half = ((h - w) / 2.0).max(0.0);
    let lean = vec2(p.slant * 0.45 * half, 0.0);
    // Fit the view to the outline, centred on the face.
    let reach = pts.iter().fold(0.0f32, |m, q| m.max(q.x.abs()).max(q.y.abs())) + 1.0;
    let mut d = String::new();
    for (i, q) in pts.iter().enumerate() {
        d.push_str(&format!("{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, q.x, q.y));
    }
    let mut eyes = String::new();
    for side in [-0.5f32, 0.5] {
        let e = base + vec2(side * gap, 0.0);
        let (a, b) = (e + vec2(0.0, -half) - lean, e + vec2(0.0, half) + lean);
        eyes.push_str(&format!("M{:.1} {:.1}L{:.1} {:.1}", a.x, a.y, b.x, b.y));
    }
    let fill: String = fill.chars().filter(|ch| ch.is_ascii_alphanumeric() || *ch == '#').collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{v:.1} {v:.1} {s:.1} {s:.1}\"><path d=\"{d}Z\" fill=\"{fill}\" stroke=\"{fill}\" stroke-width=\"0.8\" stroke-linejoin=\"round\"/><path d=\"{eyes}\" stroke=\"#fff\" stroke-width=\"{w:.1}\" stroke-linecap=\"round\" fill=\"none\"/></svg>",
        v = -reach,
        s = reach * 2.0,
    )
}

/// True while a motion needs the next frame drawn.
pub fn animates(motion: Motion) -> bool {
    motion != Motion::Still
}

/// A random shape and colour for "Surprise me" (and a new Bot's first look).
pub fn surprise(seed: u64, colours: usize) -> (usize, usize) {
    let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    ((x % SHAPES.len() as u64) as usize, ((x / 13) % colours as u64) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_has_a_sane_outline() {
        for s in 0..SHAPES.len() {
            for i in 0..SAMPLES {
                let r = radius(s, i as f32 / SAMPLES as f32 * TAU);
                assert!(r > 0.25 && r < 1.4, "shape {} radius {r}", SHAPES[s]);
            }
        }
    }

    #[test]
    fn working_turn_hides_the_eyes_side_on_and_brings_them_back() {
        let mut hidden = false;
        let mut seen = false;
        for i in 0..60 {
            let p = pose(Motion::Working, i as f32 * TURN_SECONDS / 60.0, 0.0);
            hidden |= p.eye_alpha < 0.05;
            seen |= p.eye_alpha > 0.9;
        }
        assert!(hidden && seen);
    }

    #[test]
    fn ambient_movement_stays_small_and_differs_per_bot() {
        let mut differs = false;
        for i in 0..2000 {
            let t = i as f64 * 0.05;
            let (a, b) = (ambient(1, t), ambient(2, t));
            for n in [a, b] {
                assert!(n.dx.abs() < 0.08 && n.dy.abs() < 0.13 && n.spin.abs() < 0.3, "{n:?}");
            }
            differs |= (a.dy - b.dy).abs() > 0.02;
        }
        assert!(differs);
    }

    #[test]
    fn every_shape_makes_a_clean_svg() {
        for i in 0..SHAPES.len() {
            for front in [false, true] {
                let svg = svg(i, "#f93498", front);
                assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
                assert!(!svg.contains("NaN") && !svg.contains("inf"), "{}", SHAPES[i]);
            }
        }
        // Only colour characters get into the markup.
        assert!(!svg(0, "#fff\"/><script>", true).contains("<script>"));
    }

    #[test]
    fn surprise_stays_in_range() {
        for s in 0..200 {
            let (a, b) = surprise(s, 11);
            assert!(a < 13 && b < 11);
        }
    }
}
