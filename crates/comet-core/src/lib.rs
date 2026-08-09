//! comet-core — **the** comet: a Keplerian orbit and the glowing head that
//! streams off it.
//!
//! Two pieces of physics-flavoured math and one rendering idea.
//!
//!   * A **Keplerian orbit** — [`Comet::state`] solves `M = E − e·sin E` every
//!     frame, so the body genuinely SPEEDS UP through perihelion and crawls at
//!     aphelion (Kepler's 2nd law falls out for free) rather than sweeping
//!     uniformly behind a sine.
//!   * An **anti-sunward head** — a straight bluish ion plume dead-radially
//!     outward from the star plus a curved yellow dust plume that lags along the
//!     orbit, both lengthening and brightening as `1/dist` near perihelion, then
//!     a fuzzy coma and a bright nucleus over the top.
//!
//! The rendering idea is that all four of those are the *same primitive*: a
//! soft, additive, Bayer-dithered disc. [`visit_splats`] is the one walk that
//! decides where every disc goes; [`draw_comet`] splats them into a buffer and
//! the GPU path packs the identical list into instance records. Nothing about a
//! comet is evaluated per pixel by the scene — the cost is a bounded number of
//! small discs, which is why a comet is cheap enough to redraw every frame.
//!
//! One renderer, two framings, as elsewhere in the workspace: `comet` frames a
//! lone visitor against its star, `solar` hangs several of them inside a system
//! whose `spacing` and tail-length knobs are live. Both go through
//! [`draw_comet`].

use std::f32::consts::{PI, TAU};

use dither_core::bayer;
use noise_core::{clamp01, fbm, Rgb};
use scene_core::{to_screen, Camera, ORBIT_FLATTEN};

/// Bounded, decorrelated per-body noise offsets — keep them small so f32
/// precision holds and the noise doesn't collapse into bands.
fn seed_offsets(seed: u32) -> [f32; 3] {
    noise_core::seed_offsets(seed, 220.0)
}

// ===========================================================================
// Palette
// ===========================================================================

/// Warm/cool dust-tail tints picked per comet by seed. The ion tail is always a
/// cold electric blue; only the dust plume varies.
pub const DUST_TINTS: &[Rgb] = &[
    [1.00, 0.86, 0.48], // amber
    [1.00, 0.74, 0.42], // orange
    [0.96, 0.92, 0.64], // pale gold
    [1.00, 0.80, 0.60], // peach
];

/// The cold electric-blue ion tail colour (constant across comets).
pub const ION_TINT: Rgb = [0.42, 0.60, 1.0];
/// The whitish-cyan coma colour.
pub const COMA_TINT: Rgb = [0.70, 0.86, 1.0];

// ===========================================================================
// The orbit
// ===========================================================================

/// One comet on a genuine eccentric ellipse with the star at a focus.
///
/// The orbit lives in a plane that is then squashed vertically ([`ORBIT_FLATTEN`])
/// for the tilted look. All lengths are **world units**; angles are radians.
/// Position at a time `t` is *not* uniform in angle — it comes from solving
/// Kepler's equation, so the comet sweeps fast at perihelion and slow at
/// aphelion (Kepler's 2nd law).
#[derive(Clone, Copy)]
pub struct Comet {
    pub a: f32,       // semi-major axis, world units
    pub e: f32,       // eccentricity (0 = circle, →1 = very elongated)
    pub arg: f32,     // argument of periapsis — orientation of the ellipse
    pub period: f32,  // time for one full orbit
    pub phase: f32,   // mean anomaly at t = 0
    pub tilt: f32,    // extra orbit foreshortening (1 = full ORBIT_FLATTEN squash)
    pub nucleus: f32, // nucleus radius, world units
    pub tint: usize,  // index into DUST_TINTS
    pub seed: u32,    // this comet's noise seed
}

/// Solve Kepler's equation `M = E − e·sin E` for the eccentric anomaly `E`.
///
/// This is the heart of the non-uniform motion: `M` (the mean anomaly) advances
/// perfectly uniformly with time, but `E` — and hence the real position — does
/// not, which is precisely why the comet accelerates through perihelion. A few
/// Newton steps converge to well under a pixel for any sane eccentricity.
pub fn solve_kepler(m: f32, e: f32) -> f32 {
    // Wrap M into [−π, π] for fast, stable Newton convergence.
    let m = m - TAU * (m / TAU + 0.5).floor();
    let mut ea = if e < 0.8 { m } else { PI.copysign(m) };
    for _ in 0..6 {
        let f = ea - e * ea.sin() - m;
        let fp = 1.0 - e * ea.cos();
        ea -= f / fp;
    }
    ea
}

impl Comet {
    /// Semi-minor axis.
    pub fn b(&self) -> f32 {
        self.a * (1.0 - self.e * self.e).sqrt()
    }
    /// Closest approach distance (perihelion), world units.
    pub fn perihelion(&self) -> f32 {
        self.a * (1.0 - self.e)
    }
    /// Farthest distance (aphelion), world units.
    pub fn aphelion(&self) -> f32 {
        self.a * (1.0 + self.e)
    }

    /// The squashed world point at eccentric anomaly `ea` — the curve itself,
    /// sampled by geometry rather than by time.
    ///
    /// Drawing a dashed path from this (uniform in `ea`) traces exactly where
    /// the comet travels; sampling uniformly in *time* would instead bunch the
    /// dashes at aphelion, which is a picture of the motion, not the orbit.
    pub fn path_point(&self, ea: f32) -> (f32, f32) {
        let (se, ce) = ea.sin_cos();
        let ox = self.a * (ce - self.e);
        let oy = self.b() * se;
        let (sw, cw) = self.arg.sin_cos();
        (ox * cw - oy * sw, (ox * sw + oy * cw) * ORBIT_FLATTEN * self.tilt)
    }

    /// World position at time `t` **and** the true star-distance there.
    ///
    /// Returns `(wx, wy, dist)`: `wx, wy` are the squashed screen-plane world
    /// coordinates (star at the origin is a focus); `dist` is the *unsquashed*
    /// orbital radius `a(1 − e·cos E)`, used to drive tail length/brightness so
    /// activity tracks true proximity, not the foreshortened on-screen gap.
    pub fn state(&self, t: f32) -> (f32, f32, f32) {
        let m = self.phase + TAU * t / self.period;
        let ea = solve_kepler(m, self.e);
        let (se, ce) = ea.sin_cos();
        // Ellipse in its own plane, focus at origin, perihelion along +x.
        let ox = self.a * (ce - self.e);
        let oy = self.b() * se;
        let dist = self.a * (1.0 - self.e * ce);
        // Rotate by the argument of periapsis, then squash vertically for tilt.
        let (sw, cw) = self.arg.sin_cos();
        let rx = ox * cw - oy * sw;
        let ry = ox * sw + oy * cw;
        (rx, ry * ORBIT_FLATTEN * self.tilt, dist)
    }

    /// World position at time `t` (public convenience; drops the distance).
    pub fn pos(&self, t: f32) -> (f32, f32) {
        let (x, y, _) = self.state(t);
        (x, y)
    }
}

// ===========================================================================
// The primitive: one soft additive disc
// ===========================================================================

/// Additive-blend an RGB glow into one pixel (rgb in 0..1), saturating at 255.
#[inline]
pub fn add_px(out: &mut [u8], w: u32, x: u32, y: u32, col: Rgb) {
    let idx = ((y * w + x) * 4) as usize;
    out[idx] = (out[idx] as u32 + (clamp01(col[0]) * 255.0) as u32).min(255) as u8;
    out[idx + 1] = (out[idx + 1] as u32 + (clamp01(col[1]) * 255.0) as u32).min(255) as u8;
    out[idx + 2] = (out[idx + 2] as u32 + (clamp01(col[2]) * 255.0) as u32).min(255) as u8;
}

/// Splat one soft, additive disc of radius `rad` px centred at `(cx, cy)`, with
/// a smooth quadratic falloff to the rim and Bayer-dithered edges. The building
/// block for both tails and the coma.
pub fn splat(out: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, rad: f32, col: Rgb) {
    if rad < DOT_RADIUS {
        let (px, py) = (cx as i32, cy as i32);
        if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
            add_px(out, w, px as u32, py as u32, col);
        }
        return;
    }
    let x0 = ((cx - rad).floor() as i32).max(0);
    let x1 = ((cx + rad).ceil() as i32).min(w as i32);
    let y0 = ((cy - rad).floor() as i32).max(0);
    let y1 = ((cy + rad).ceil() as i32).min(h as i32);
    let inv_r2 = 1.0 / (rad * rad);
    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dy = py as f32 + 0.5 - cy;
            let q = (dx * dx + dy * dy) * inv_r2;
            if q >= 1.0 {
                continue;
            }
            // Smooth core-bright falloff; dither so faint tiers don't band.
            let fall = (1.0 - q).powf(1.6) + bayer(px as u32, py as u32) * 0.04;
            if fall <= 0.0 {
                continue;
            }
            add_px(out, w, px as u32, py as u32, [col[0] * fall, col[1] * fall, col[2] * fall]);
        }
    }
}

/// Under this radius a splat degenerates to a single full-strength pixel rather
/// than a disc. Shared with the GPU path, whose instance quad has to collapse to
/// the same one pixel — a disc that small covers no pixel centre at all, so
/// rasterizing it faithfully would draw nothing.
pub const DOT_RADIUS: f32 = 0.6;

// ===========================================================================
// The one walk
// ===========================================================================

/// Hand every disc of one comet's head to `emit` as `(cx, cy, rad, colour)` in
/// screen px — the two tails from the head outward, then the coma, then the
/// nucleus, in paint order.
///
/// This is the crate's single traversal. [`draw_comet`] splats what it yields;
/// the GPU path packs the same yields into instance records, so the two
/// renderers cannot drift about how many discs there are, where they sit, or how
/// bright they are. Everything seeded or Keplerian happens here, once, on the
/// CPU — a rasterizer is handed a list of discs and nothing else.
///
/// `spacing` scales the orbit (a scene's live layout knob) without touching
/// `dist`, so the activity curve still tracks the comet's TRUE distance from its
/// star rather than the rescaled on-screen gap. `tail` scales both plumes'
/// length; at 0 they fall under the minimum length and the head is coma and
/// nucleus alone.
#[allow(clippy::too_many_arguments)]
pub fn visit_splats<E>(
    w: u32,
    h: u32,
    cam: &Camera,
    c: &Comet,
    spacing: f32,
    starx: f32,
    stary: f32,
    t: f32,
    tail: f32,
    mut emit: E,
) where
    E: FnMut(f32, f32, f32, Rgb),
{
    let (wx, wy, dist) = c.state(t);
    let (hx, hy) = to_screen(wx * spacing, wy * spacing, cam, w, h);

    // --- anti-sunward direction (exactly solar's star→body screen vector) ---
    let dx = hx - starx;
    let dy = hy - stary;
    let dmag = (dx * dx + dy * dy).sqrt().max(1e-3);
    let out_dir = (dx / dmag, dy / dmag); // unit, points radially AWAY from star

    // --- screen-space velocity, for the dust tail's trailing curve ---
    let dt = c.period * 0.004;
    let (wx2, wy2, _) = c.state(t + dt);
    let (hx2, hy2) = to_screen(wx2 * spacing, wy2 * spacing, cam, w, h);
    let (vx, vy) = (hx2 - hx, hy2 - hy);
    let vmag = (vx * vx + vy * vy).sqrt().max(1e-3);
    let trail = (-vx / vmag, -vy / vmag); // opposite of motion
    // Component of `trail` perpendicular to `out_dir` — the way the dust bends.
    let tdot = trail.0 * out_dir.0 + trail.1 * out_dir.1;
    let mut perp = (trail.0 - out_dir.0 * tdot, trail.1 - out_dir.1 * tdot);
    let pmag = (perp.0 * perp.0 + perp.1 * perp.1).sqrt();
    if pmag > 1e-3 {
        perp = (perp.0 / pmag, perp.1 / pmag);
    }

    // --- activity: everything scales with proximity to the star (~1/dist) ---
    // 1 near perihelion, small at aphelion. This is the whole "brighter and
    // longer near the star" behaviour, in one number.
    let peri = c.perihelion();
    let activity = clamp01((peri / dist).powf(1.3));
    let z = cam.zoom;
    let ofs = seed_offsets(c.seed);

    // ---- ion tail: straight, narrow, blue, longest ----
    let ion_len = (150.0 * z) * (0.25 + 0.9 * activity) * tail;
    let ion_w0 = (2.2 * z).max(1.0);
    stream_tail(
        (hx, hy), out_dir, (0.0, 0.0), 0.0, ion_len, ion_w0, 1.35,
        ION_TINT, 0.9 * activity + 0.08, ofs, t, 11.0, &mut emit,
    );

    // ---- dust tail: shorter, wider, warmer, curved along the orbit ----
    let dust_len = (105.0 * z) * (0.25 + 0.9 * activity) * tail;
    let dust_w0 = (3.4 * z).max(1.2);
    let curve = 0.42; // how far the plume bends toward the trailing direction
    stream_tail(
        (hx, hy), out_dir, perp, curve, dust_len, dust_w0, 2.1,
        DUST_TINTS[c.tint % DUST_TINTS.len()], 0.8 * activity + 0.06, ofs, t, 5.0, &mut emit,
    );

    // ---- coma: a fuzzy glow around the head, brightening near the star ----
    let coma_r = (c.nucleus * z * 3.4) * (0.7 + 0.8 * activity);
    emit(hx, hy, coma_r.max(2.0), [
        COMA_TINT[0] * (0.4 + 0.5 * activity),
        COMA_TINT[1] * (0.4 + 0.5 * activity),
        COMA_TINT[2] * (0.4 + 0.5 * activity),
    ]);

    // ---- nucleus: a small, near-white bright core ----
    let nuc_r = (c.nucleus * z).max(1.0);
    emit(hx, hy, nuc_r, [1.0, 0.98, 0.92]);
}

/// Draw one comet: its two tails (streamed as additive plumes pointing directly
/// away from the star), then the fuzzy coma and bright nucleus over the head.
/// Arguments are [`visit_splats`]'s, verbatim.
#[allow(clippy::too_many_arguments)]
pub fn draw_comet(
    out: &mut [u8],
    w: u32,
    h: u32,
    cam: &Camera,
    c: &Comet,
    spacing: f32,
    starx: f32,
    stary: f32,
    t: f32,
    tail: f32,
) {
    visit_splats(w, h, cam, c, spacing, starx, stary, t, tail, |cx, cy, rad, col| {
        splat(out, w, h, cx, cy, rad, col);
    });
}

/// Stream one tapering, fbm-modulated plume from the head outward.
///
/// The plume is a fixed budget of soft additive discs marched along an axis:
/// `dir` is the (unit) outward axis and `perp` a lateral bend direction whose
/// magnitude grows with `curve · s²` (0 = a dead-straight tail). Width fans from
/// `w0` outward; brightness fades along the length and is roughened by fbm so
/// the plume shimmers. Cost is bounded — a clamped step count of clamped-radius
/// discs — so it is cheap every frame.
#[allow(clippy::too_many_arguments)]
fn stream_tail<E>(
    head: (f32, f32),
    dir: (f32, f32),
    perp: (f32, f32),
    curve: f32,
    len: f32,
    w0: f32,
    width_fan: f32,
    tint: Rgb,
    intensity: f32,
    ofs: [f32; 3],
    t: f32,
    noise_freq: f32,
    emit: &mut E,
) where
    E: FnMut(f32, f32, f32, Rgb),
{
    if len < 2.0 || intensity <= 0.01 {
        return;
    }
    let steps = ((len * 0.7) as u32).clamp(10, 130);
    for k in 0..=steps {
        let s = k as f32 / steps as f32; // 0 at head → 1 at tip
        // Position: straight march plus the curved lateral offset (dust only).
        let along = s * len;
        let bend = curve * len * s * s;
        let cx = head.0 + dir.0 * along + perp.0 * bend;
        let cy = head.1 + dir.1 * along + perp.1 * bend;
        // Width fans out along the tail; brightness fades toward the tip.
        let width = w0 * (0.4 + width_fan * s);
        // fbm makes the plume grainy + alive; slide the field along the tail
        // and drift it in time so the dust appears to stream outward.
        let n = fbm(
            ofs[0] + s * noise_freq - t * 1.2,
            ofs[1] + dir.0 * s * 4.0,
            ofs[2] + dir.1 * s * 4.0,
            3,
        );
        let fade = (1.0 - s).powf(1.5);
        let bright = intensity * fade * (0.45 + 1.1 * n);
        if bright <= 0.01 {
            continue;
        }
        emit(cx, cy, width, [tint[0] * bright, tint[1] * bright, tint[2] * bright]);
    }
}

/// Most discs one comet's head can produce, so a caller can size a buffer
/// without guessing: the two plumes at their 130-step cap (inclusive of both
/// ends), plus the coma and the nucleus.
pub const MAX_SPLATS_PER_COMET: usize = 2 * 131 + 2;

// ---------------------------------------------------------------------------

/// The GPU instance records + GLSL for the additive disc.
///
/// **Browser-only, and gated so that it is** — see the same note on
/// `planet_core`'s `mod gl`. Another caller of the seeded helpers in this
/// crate's LTO unit is enough to re-price their inlining and move `out/`.
#[cfg(any(feature = "gl", test))]
mod gl;
#[cfg(any(feature = "gl", test))]
pub use gl::{gl_splat_instances, GL_SHADER, GL_SPLAT_STRIDE};

#[cfg(test)]
mod tests {
    use super::*;

    const C: Comet = Comet {
        a: 220.0, e: 0.72, arg: 0.9, period: 12.0, phase: 0.3, tilt: 0.9,
        nucleus: 3.1, tint: 1, seed: 4242,
    };

    /// Kepler's 2nd law is the whole reason for the Newton solve: the comet must
    /// cover far more of its orbit per unit time near perihelion than at
    /// aphelion. A uniform sweep would make these two equal.
    #[test]
    fn the_comet_speeds_up_through_perihelion() {
        // `phase + TAU*t/period`: mean anomaly 0 is perihelion, PI is aphelion.
        let step = C.period * 0.01;
        let at = |m: f32| {
            let c = Comet { phase: m, ..C };
            let (x0, y0, _) = c.state(0.0);
            let (x1, y1, _) = c.state(step);
            ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt()
        };
        let peri = at(0.0);
        let apo = at(PI);
        assert!(peri > apo * 3.0, "perihelion speed {peri} vs aphelion {apo}");
        // ...and the distances bracket the way the ellipse says they should.
        let at_peri = Comet { phase: 0.0, ..C };
        assert!((at_peri.perihelion() - at_peri.state(0.0).2).abs() < 1.0);
    }

    /// The dashed path must trace where the comet actually goes, or the orbit
    /// line and the body drift apart over a lap.
    #[test]
    fn the_drawn_path_is_the_travelled_one() {
        for k in 0..32 {
            let ea = TAU * k as f32 / 32.0;
            let (px, py) = C.path_point(ea);
            // Invert `state`: the time at which the comet reaches this `ea`.
            let m = ea - C.e * ea.sin();
            let t = (m - C.phase) * C.period / TAU;
            let (sx, sy, _) = C.state(t);
            assert!((px - sx).hypot(py - sy) < 0.05, "ea {ea}: path ({px}, {py}) vs body ({sx}, {sy})");
        }
    }

    /// Activity is the single number the whole head scales with, so a comet must
    /// be visibly busier near the star than far from it.
    #[test]
    fn the_head_grows_toward_perihelion() {
        let cam = Camera { x: 0.0, y: 0.0, zoom: 1.0 };
        let count = |phase: f32| {
            let c = Comet { phase, ..C };
            let mut discs = Vec::new();
            visit_splats(600, 400, &cam, &c, 1.0, 300.0, 200.0, 0.0, 1.0, |cx, cy, _, _| {
                discs.push((cx, cy))
            });
            // The nucleus is emitted last and sits on the head, so the tail's
            // reach is measured from there — measuring from the STAR instead
            // would just be reporting how far away the comet is.
            let head = *discs.last().unwrap();
            let reach = discs
                .iter()
                .fold(0.0f32, |m, &(x, y)| m.max((x - head.0).hypot(y - head.1)));
            (discs.len(), reach)
        };
        let (n_peri, reach_peri) = count(0.0);
        let (n_apo, reach_apo) = count(PI);
        assert!(n_peri > n_apo, "perihelion {n_peri} discs vs aphelion {n_apo}");
        assert!(reach_peri > reach_apo, "tail reaches {reach_peri} vs {reach_apo}");
        // The coma and nucleus are unconditional, so even a dead comet has two.
        assert!(n_apo >= 2);
    }

    /// The tail knob has to bracket cleanly: 0 leaves head and nucleus only,
    /// and the plumes never exceed the budget a caller sizes its buffer for.
    #[test]
    fn the_tail_knob_brackets() {
        let cam = Camera::centered();
        let count = |tail: f32, zoom: f32| {
            let mut n = 0;
            visit_splats(600, 400, &Camera { zoom, ..cam }, &C, 1.0, 300.0, 200.0, 0.0, tail, |_, _, _, _| n += 1);
            n
        };
        assert_eq!(count(0.0, 1.0), 2, "tails off must leave coma + nucleus");
        assert!(count(1.0, 1.0) > 20);
        assert!(count(2.0, 40.0) <= MAX_SPLATS_PER_COMET, "the disc budget is not a bound");
    }
}
