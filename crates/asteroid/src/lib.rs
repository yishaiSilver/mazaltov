//! asteroid — a procedural, seed-driven **asteroid belt** that slowly revolves.
//!
//! Pure math over the dependency-free `*-core` rlibs. Where `solar` renders a
//! whole system (a star with planets you can drag around), `asteroid` renders one
//! *ring of rubble*: a drifting annular field of hundreds of small rocks orbiting
//! an empty focus, squashed vertically for a tilted, near-top-down read (the same
//! `ORBIT_FLATTEN` trick `solar` uses for its orbits). Same seed => the same belt,
//! forever.
//!
//! The rocks themselves — the seeded annulus scatter with its Kirkwood-style
//! density gaps, the depth-lit specks and the lumpy Lambert-lit sprites — are
//! `belt-core`'s, shared verbatim with the belt `solar` hangs between two
//! planetary orbits. What this crate adds is the *framing*: an empty focus with
//! a faint marker on it, a quiet two-layer sky, and a sun that is off the edge of
//! the picture rather than in the middle of it ([`belt_core::FIXED_SUN_DIR`]).
//!
//! Pipeline per frame (see [`render_belt`]):
//!   1. paint the dark parallax starfield for the current camera,
//!   2. dot in the central focus marker,
//!   3. hand the belt to `belt-core`, which sorts the rocks back-to-front by
//!      orbital depth and plots each as a speck or a sprite.
//!
//! The heavy cost is the handful of sprites; the specks are near-free point
//! plots, so the whole scene stays cheap enough to render live while the user
//! drags — exactly the "bake-or-stay-small" guidance in the workspace README.

// ===========================================================================
// Shared primitives (noise-core / dither-core) — see the workspace manifest.
// ===========================================================================

use noise_core::{clamp01, hash3, smoothstep};

// Shared scene-compositor primitives (camera, world→screen, seeded RNG).
// Camera is re-exported because it's part of this crate's public API (wasm.rs /
// the native bin reference `asteroid::Camera`).
pub use scene_core::Camera;
use scene_core::{to_screen, Rng};

// The shared deep-space backdrop, common to every scene crate.
use background_core::{paint_backdrop, paint_stars, Backdrop, StarLayer, StarTints, Starfield};

// THE rock renderer, shared with `solar`.
use belt_core::{paint_rocks, Half, RockLight, FIXED_SUN_DIR};
pub use belt_core::Asteroid;

// ===========================================================================
// Belt generation
// ===========================================================================

/// A whole generated asteroid belt: an empty focus ringed by many rocks.
/// Deterministic in `seed`. The `view` multipliers below are live, UI-tunable
/// overrides that do NOT change the belt's identity (same rocks, just rescaled)
/// — only the seed is structural.
pub struct Belt {
    pub seed: u32,
    pub inner: f32, // annulus inner radius, world units
    pub outer: f32, // annulus outer radius, world units
    pub rocks: Vec<Asteroid>,
    // --- live view multipliers (1.0 = as generated) ---
    pub spacing: f32,       // orbit-radius scale (belt size)
    pub rock_size: f32,     // body-radius scale (rock chunkiness)
    pub star_density: f32,  // background starfield density (0 = none)
    pub show_center: bool,  // draw the faint central focus marker
}

impl Belt {
    /// Build the belt for `seed` with a seed-derived rock count (~380..700).
    pub fn generate(seed: u32) -> Belt {
        Belt::generate_n(seed, 0)
    }

    /// Build the belt for `seed`, forcing the rock count when `count_override > 0`
    /// (0 keeps the seed-derived ~380..700). The auto count is still drawn from
    /// the RNG either way, so the shared rocks are identical whether or not the
    /// count is forced — nudging it just adds/removes the last-scattered rocks.
    pub fn generate_n(seed: u32, count_override: u32) -> Belt {
        let mut rng = Rng::new(seed ^ 0xA57E_0B17);
        let inner = rng.range(120.0, 175.0);
        let outer = inner + rng.range(150.0, 235.0);

        let auto = 380 + (rng.f() * 320.0) as usize; // ~380..700
        let count = if count_override > 0 {
            (count_override as usize).clamp(8, 4000)
        } else {
            auto
        };

        // The gaps and the rocks both come off this generator, in that order.
        // 5.5% sprites: this demo's camera is close enough that a generous share
        // of resolvable rocks reads as texture rather than as clutter.
        let rocks = belt_core::scatter(&mut rng, seed, inner, outer, count, 0.055);

        Belt {
            seed,
            inner,
            outer,
            rocks,
            spacing: 1.0,
            rock_size: 1.0,
            star_density: 0.6,
            show_center: true,
        }
    }

    /// Apply the live view multipliers (from the web UI). Sizes/spacing are
    /// clamped away from zero; star density to a sane range.
    pub fn set_view(&mut self, spacing: f32, rock_size: f32, star_density: f32, show_center: bool) {
        self.spacing = spacing.max(0.05);
        self.rock_size = rock_size.max(0.05);
        self.star_density = star_density.clamp(0.0, 4.0);
        self.show_center = show_center;
    }

    /// Number of rocks in the belt.
    pub fn rock_count(&self) -> usize {
        self.rocks.len()
    }

    /// The outermost extent (world units) with the current view multipliers —
    /// handy for framing / zoom-fit.
    pub fn extent(&self) -> f32 {
        self.outer * self.spacing + 12.0
    }
}

// ===========================================================================
// Background
// ===========================================================================

/// This belt's sky: mostly pale/blue-white, a few warm, rare cyan.
const STAR_TINTS: StarTints = &[
    (0.48, [0.90, 0.93, 1.00]),
    (0.68, [0.72, 0.82, 1.00]),
    (0.84, [1.00, 0.95, 0.78]),
    (0.95, [1.00, 0.82, 0.62]),
    (1.01, [0.74, 1.00, 0.96]),
];

/// Two parallax layers, scrolling on **pan** only — never on zoom, so a star
/// can't appear to outrun the belt.
const STAR_LAYERS: &[StarLayer] = &[
    StarLayer { parallax: 0.18, spacing: 7.0, threshold: 0.82, brightness: 0.60, faint: 0.5, salt: 0 },
    StarLayer { parallax: 0.36, spacing: 10.0, threshold: 0.86, brightness: 0.95, faint: 0.5, salt: 1 },
];

/// Flat dark navy, no nebula: the belt is the subject and the rocks read best
/// against an unbusy ground. Authored as the exact bytes (8, 7, 17).
const BACKDROP: Backdrop = Backdrop {
    base: [8.0 / 255.0, 7.0 / 255.0, 17.0 / 255.0],
    dither: 0.0,
    nebula: None,
};

/// Paint the space background: the navy ground plus the parallax starfield.
/// `bgx`/`bgy` are the accumulated screen-space camera pan.
fn paint_background(out: &mut [u8], w: u32, h: u32, seed: u32, density: f32, bgx: f32, bgy: f32) {
    paint_backdrop(out, w, h, &BACKDROP, seed, bgx, bgy, 1.0, 0.0, None);
    if density.max(0.0) <= 0.001 {
        return;
    }
    let sky = Starfield { density, ..Starfield::new(STAR_LAYERS, STAR_TINTS) };
    // Salt the star hash with the belt seed, so each belt gets its own sky.
    let belt = seed as i32;
    paint_stars(out, w, h, &sky, bgx, bgy, |cx, cy, salt| {
        hash3(cx, cy, belt.wrapping_add(17 + salt))
    });
}

/// A faint central focus marker: a small additive blue-grey glow at the empty
/// point the belt orbits, so the composition has an anchor without a body.
fn paint_center(out: &mut [u8], w: u32, h: u32, cam: &Camera) {
    let (cx, cy) = to_screen(0.0, 0.0, cam, w, h);
    let reach = 7.0f32;
    let r = reach.ceil() as i32;
    let (icx, icy) = (cx as i32, cy as i32);
    for dy in -r..=r {
        for dx in -r..=r {
            let (px, py) = (icx + dx, icy + dy);
            if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                continue;
            }
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            let g = smoothstep(reach, 0.0, dist) * 0.35;
            if g <= 0.0 {
                continue;
            }
            let idx = ((py as u32 * w + px as u32) * 4) as usize;
            out[idx] = (clamp01(out[idx] as f32 / 255.0 + g * 0.55) * 255.0) as u8;
            out[idx + 1] = (clamp01(out[idx + 1] as f32 / 255.0 + g * 0.62) * 255.0) as u8;
            out[idx + 2] = (clamp01(out[idx + 2] as f32 / 255.0 + g * 0.80) * 255.0) as u8;
        }
    }
}

// ===========================================================================
// Scene compositor
// ===========================================================================

/// Render the whole belt into `out` (RGBA, `w*h*4` bytes) at time `t`.
///
/// Draw order: starfield → central marker → rocks sorted back-to-front by
/// orbital depth, so rocks crossing the near side of the ring plot over those
/// on the far side. Big rocks come through as lit sprites; the many small ones
/// as depth-shaded specks. `t` advances the revolution + the sprite tumble.
///
/// There is nothing at the focus here, so the ring is drawn in one pass
/// ([`Half::All`]) — `solar` splits the same walk either side of its bodies.
pub fn render_belt(belt: &Belt, w: u32, h: u32, cam: &Camera, t: f32, out: &mut [u8]) {
    assert!(out.len() >= (w * h * 4) as usize);
    // The starfield is a fixed screen-space backdrop; its pan is the camera
    // displacement in screen space (cam·zoom), so pure zoom moves nothing.
    paint_background(out, w, h, belt.seed, belt.star_density, cam.x * cam.zoom, cam.y * cam.zoom);
    if belt.show_center {
        paint_center(out, w, h, cam);
    }

    let mut order = Vec::with_capacity(belt.rocks.len());
    paint_rocks(
        out, &belt.rocks, &mut order, w, h, cam, t, belt.spacing, belt.rock_size, 1.0,
        RockLight::Fixed(FIXED_SUN_DIR), Half::All, None,
    );
}

// Browser (wasm) C-ABI glue — excluded from native builds. See wasm.rs.
#[cfg(target_arch = "wasm32")]
mod wasm;
