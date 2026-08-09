//! comet — a procedural, seed-driven **comet** sweeping a real eccentric orbit.
//!
//! Pure math over the dependency-free `*-core` rlibs. Where `solar` lays out a
//! whole system of near-circular worlds, `comet` zooms in on the drama of a
//! single icy visitor: one star at a focus and a comet on a genuinely *eccentric*
//! ellipse, streaming a glowing tail that always points directly away from the
//! star. Same seed => the same comet on the same orbit, forever.
//!
//! This crate leans on the workspace's shared, dependency-free `*-core` rlibs:
//! `noise-core`/`dither-core` for the compact noise/color/dither primitives,
//! `scene-core` for compositor helpers, and `sun-core` for the tile renderer of
//! the small emissive star. The new work here is the physics-flavoured layer on
//! top:
//!
//!   * a **Keplerian orbit** — the comet's position comes from solving Kepler's
//!     equation (`M = E − e·sin E`) each frame, so it genuinely SPEEDS UP through
//!     perihelion and crawls at aphelion (Kepler's 2nd law falls out for free),
//!     not a uniform sweep faked with a sine;
//!   * an **anti-sunward tail** — exactly the screen-space star→body direction
//!     `solar` uses to light its planets, here reused to aim the tail: a straight
//!     bluish ion plume dead-radially-outward plus a curved yellow dust plume
//!     that lags along the orbit, both lengthening and brightening as `1/dist`
//!     near perihelion.
//!
//! Both of those are `comet-core`'s, shared verbatim with the comets `solar`
//! hangs inside a whole system. What this crate adds is the *framing*: one star
//! at the focus filling the picture, a quiet two-layer sky, and a camera that
//! can follow a head through perihelion.
//!
//! Pipeline per frame (see [`CometScene::render`]):
//!   1. paint the space backdrop (navy + a faint hashed starfield),
//!   2. dot in each comet's dashed elliptical orbit path,
//!   3. blit the central star (emissive disc + soft corona),
//!   4. stream each comet's tails as additive, fbm-modulated plumes, then cap the
//!      head with a fuzzy coma and a bright nucleus.
//!
//! The heavy cost is the tail splatting, and it is bounded (a fixed number of
//! soft discs, each a small clamped radius), so the whole scene stays cheap
//! enough to render live every frame — the "bake-or-stay-small" guidance in the
//! workspace README.

use std::f32::consts::TAU;

// ===========================================================================
// Noise + math primitives — now imported from the shared, dependency-free
// crates (`noise-core`, `dither-core`). These were previously copy-pasted here
// byte-for-byte; the shared versions are numerically identical, so output is
// unchanged.
// ===========================================================================

use noise_core::hash3;

// The shared deep-space backdrop, common to every scene crate.
use background_core::{paint_backdrop, paint_stars, Backdrop, StarLayer, StarTints, Starfield};

// Shared scene-compositor primitives (were previously copy-pasted here
// byte-for-byte). Camera is part of this crate's public API, so re-export it.
use scene_core::{blit, to_screen, visible_tile_rect, Rng, Tile};
use std::cell::RefCell;
pub use scene_core::Camera;

// THE comet renderer — the orbit and the head — shared with `solar`.
use comet_core::{add_px, draw_comet, DUST_TINTS};
pub use comet_core::Comet;

// The compact star renderer is shared with `solar` via `sun-core`; comet keeps
// only its own `STARS` table of `StarKind` archetypes.
use sun_core::StarKind;

// ===========================================================================
// The star at the focus
// ===========================================================================

// The star archetype (`StarKind`) and its renderer now live in `sun-core`; this
// crate keeps only its own table of archetypes below.
const STARS: &[StarKind] = &[
    StarKind { name: "yellow star", cool: [0.55, 0.20, 0.02], mid: [0.99, 0.74, 0.20], hot: [1.0, 0.97, 0.82], corona: [1.0, 0.82, 0.42], gran: 5.5 },
    StarKind { name: "white star",  cool: [0.48, 0.56, 0.85], mid: [0.87, 0.91, 1.0],  hot: [1.0, 1.0, 1.0],   corona: [0.82, 0.90, 1.0], gran: 6.5 },
];

/// Number of star archetypes.
pub fn star_kind_count() -> usize {
    STARS.len()
}
/// Name of a star archetype (wraps out of range).
pub fn star_kind_name(i: usize) -> &'static str {
    STARS[i % STARS.len()].name
}

/// Radius of the corona halo past the disc, in disc radii.
const CORONA_REACH: f32 = 0.85;

/// Render the star to a tile of diameter ~`2*rad_px` (+corona margin).
///
/// Thin wrapper over the shared `sun_core::render_star_tile_into`: comet always
/// renders full detail (no LOD) and uses its own `CORONA_REACH`.
fn render_star_tile(tile: &mut Tile, sk: &StarKind, seed: u32, t: f32, rad_px: f32, clip: [u32; 4]) {
    sun_core::render_star_tile_into(tile, sk, seed, t, rad_px, CORONA_REACH, false, clip);
}

// ===========================================================================
// Scene
// ===========================================================================

/// A whole generated comet scene: one star at the focus and 1–3 comets on
/// eccentric orbits around it. Deterministic in `seed`.
pub struct CometScene {
    pub seed: u32,
    /// Reused star-tile buffer — the star is baked fresh every frame, and at
    /// the 120 px cap that is a ~800 KB allocation each time. Interior-mutable
    /// because `render` takes `&self`.
    star_tile: RefCell<Tile>,
    pub star_kind: usize,
    pub star_radius: f32, // world units
    pub comets: Vec<Comet>,
    /// Stroke width (px) of the dashed orbit ellipse; 1.0 = the original look.
    pub orbit_width: f32,
}

impl CometScene {
    /// Build the scene for `seed` with the seed-derived comet count (1..=3).
    pub fn generate(seed: u32) -> CometScene {
        CometScene::generate_n(seed, 0)
    }

    /// Build the scene for `seed`, forcing the comet count when `count > 0`
    /// (0 keeps the seed-derived 1..=3, clamped to 1..=3). The auto count is
    /// still drawn from the RNG either way, so the shared comets are identical
    /// whether or not the count is forced.
    pub fn generate_n(seed: u32, count_override: u32) -> CometScene {
        let mut rng = Rng::new(seed ^ 0x0000_c0e7);
        let star_kind = (rng.f() * STARS.len() as f32) as usize % STARS.len();
        let star_radius = rng.range(22.0, 30.0);

        let auto = 1 + (rng.f() * 3.0) as usize; // 1..=3
        let count = if count_override > 0 {
            (count_override as usize).clamp(1, 3)
        } else {
            auto.clamp(1, 3)
        };

        let mut comets = Vec::with_capacity(count);
        for i in 0..count {
            // Eccentric by design: e well away from 0 so the speed-up reads.
            let e = rng.range(0.58, 0.86);
            // Semi-major axis grows a little per comet so multiple orbits nest.
            let mut a = rng.range(150.0, 230.0) + i as f32 * 46.0;
            // Guarantee the perihelion clears the star + corona with margin.
            let peri_min = star_radius * (1.6 + CORONA_REACH) + 14.0;
            if a * (1.0 - e) < peri_min {
                a = peri_min / (1.0 - e);
            }
            let arg = rng.range(0.0, TAU);
            // Kepler's 3rd law flavour: bigger orbits take longer.
            let period = 8.0 * (a / 150.0).powf(1.5) * rng.range(0.9, 1.1);
            let phase = rng.range(0.0, TAU);
            let tilt = rng.range(0.82, 1.0);
            let nucleus = rng.range(2.4, 4.2);
            let tint = (rng.f() * DUST_TINTS.len() as f32) as usize % DUST_TINTS.len();
            let cseed = seed.wrapping_mul(2_654_435_761).wrapping_add(i as u32 * 40_503 + 1);
            comets.push(Comet { a, e, arg, period, phase, tilt, nucleus, tint, seed: cseed });
        }

        CometScene { seed, star_kind, star_radius, comets, orbit_width: 1.0, star_tile: RefCell::default() }
    }

    /// Set the orbit-ellipse stroke width in pixels, clamped to 1..=6.
    pub fn set_orbit_width(&mut self, px: f32) {
        self.orbit_width = px.clamp(1.0, 6.0);
    }

    /// Outermost extent (world units) — the largest aphelion — for zoom-to-fit.
    pub fn extent(&self) -> f32 {
        self.comets
            .iter()
            .map(|c| c.aphelion())
            .fold(self.star_radius, f32::max)
            + 30.0
    }

    /// Render the whole scene into `out` (RGBA, `w*h*4` bytes) at time `t`.
    ///
    /// Draw order: backdrop → orbit paths → star → each comet's tails (additive)
    /// → coma + nucleus. Tails are drawn over the star's corona intentionally:
    /// they glow, and they point away from the star anyway, so overlap is minimal.
    pub fn render(&self, w: u32, h: u32, cam: &Camera, t: f32, out: &mut [u8]) {
        assert!(out.len() >= (w * h * 4) as usize);
        paint_background(out, w, h, cam, self.seed);
        for c in &self.comets {
            paint_orbit(out, w, h, cam, c, self.orbit_width);
        }

        // Star tile at the world origin (the focus).
        let sk = &STARS[self.star_kind];
        let (starx, stary) = to_screen(0.0, 0.0, cam, w, h);
        let rad_px = self.star_radius * cam.zoom;
        if rad_px >= 0.5 {
            let rad_render = rad_px.clamp(2.0, 120.0);
            let scale = rad_px / rad_render;
            // Shade only what the compositor reads back.
            let tsize = sun_core::star_tile_size(rad_render, CORONA_REACH);
            let clip = visible_tile_rect(tsize, w, h, starx, stary, scale);
            if clip[2] != clip[0] {
                let mut tile = self.star_tile.borrow_mut();
                render_star_tile(&mut tile, sk, self.seed, t, rad_render, clip);
                blit(out, w, h, &tile, starx, stary, scale);
            }
        }

        for c in &self.comets {
            // `spacing` and `tail` are 1.0: this crate frames the comets exactly
            // as generated. `solar` is the caller that turns those two.
            draw_comet(out, w, h, cam, c, 1.0, starx, stary, t, 1.0);
        }
    }
}

// ===========================================================================
// Backdrop + orbit path
// ===========================================================================

/// This scene's sky: mostly pale/blue-white, a few warm.
const STAR_TINTS: StarTints = &[
    (0.50, [0.92, 0.95, 1.00]),
    (0.72, [0.72, 0.83, 1.00]),
    (0.88, [1.00, 0.96, 0.78]),
    (1.01, [1.00, 0.82, 0.60]),
];

/// Two layers on a slow pan-parallax. Deliberately quieter than `solar`'s three
/// plus a nebula: the comet is the subject, so the background stays out of the way.
const STAR_LAYERS: &[StarLayer] = &[
    StarLayer { parallax: 0.12, spacing: 7.0, threshold: 0.86, brightness: 0.55, faint: 0.5, salt: 0 },
    StarLayer { parallax: 0.30, spacing: 10.0, threshold: 0.88, brightness: 0.90, faint: 0.5, salt: 1 },
];

/// Dithered navy, no nebula — see above.
const BACKDROP: Backdrop = Backdrop {
    base: [0.028, 0.026, 0.060],
    dither: 0.012,
    nebula: None,
};

/// Paint the space backdrop: the navy ground plus a faint hashed starfield
/// anchored in screen space, scrolling at a slow pan-parallax tied to the camera.
fn paint_background(out: &mut [u8], w: u32, h: u32, cam: &Camera, seed: u32) {
    let (bgx, bgy) = (cam.x * cam.zoom, cam.y * cam.zoom);
    paint_backdrop(out, w, h, &BACKDROP, seed, bgx, bgy, 1.0, 0.0, None);
    let sky = Starfield::new(STAR_LAYERS, STAR_TINTS);
    // Salt the grid with the seed so each scene gets its own sky.
    let si = seed as i32;
    paint_stars(out, w, h, &sky, bgx, bgy, |cx, cy, salt| {
        hash3(cx.wrapping_add(si), cy, 17 + salt)
    });
}

/// Dot in a comet's orbit as a faint dashed ellipse around the star. Samples the
/// true Keplerian ellipse (uniform in eccentric anomaly), so the drawn path
/// exactly matches where the comet travels — `Comet::path_point` is the same
/// expression `Comet::state` positions the body with.
fn paint_orbit(out: &mut [u8], w: u32, h: u32, cam: &Camera, c: &Comet, width: f32) {
    let steps = 260;
    for k in 0..steps {
        // Dashed: skip every few samples.
        if (k / 3) % 2 == 0 {
            continue;
        }
        let ea = TAU * k as f32 / steps as f32;
        let (rx, ry) = c.path_point(ea);
        let (sx, sy) = to_screen(rx, ry, cam, w, h);
        let (px, py) = (sx as i32, sy as i32);
        // Stamp a filled square of half-extent `r` centred on the point; each
        // pixel is bounds-checked here, so the centre needs no separate check.
        // `width == 1.0` → `r == 0` → a single pixel, identical to before.
        let r = (((width - 1.0) * 0.5).round()) as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let (sx2, sy2) = (px + dx, py + dy);
                if sx2 < 0 || sy2 < 0 || sx2 >= w as i32 || sy2 >= h as i32 {
                    continue;
                }
                add_px(out, w, sx2 as u32, sy2 as u32, [0.10, 0.12, 0.18]);
            }
        }
    }
}

/// World position of comet `i` at time `t` (for a camera that follows the head).
/// Returns `(0, 0)` — the star — for an out-of-range index.
pub fn comet_world_pos(scene: &CometScene, i: usize, t: f32) -> (f32, f32) {
    match scene.comets.get(i) {
        Some(c) => c.pos(t),
        None => (0.0, 0.0),
    }
}

// Browser (wasm) C-ABI glue — excluded from native builds. See wasm.rs.
#[cfg(target_arch = "wasm32")]
mod wasm;
