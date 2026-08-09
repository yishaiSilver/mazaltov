//! belt-core — **the** asteroid renderer, shared by every scene with rubble in it.
//!
//! A belt is hundreds of small bodies on near-circular orbits, and almost all of
//! them land on a handful of pixels. That shapes the whole crate: the rocks are
//! *scattered*, never gathered — [`visit_rocks`] walks the belt once, decides
//! what each rock is worth this frame, and hands it to a consumer that either
//! plots it ([`plot_speck`] / [`plot_sprite`]) or emits a GPU instance record.
//! One walk, two backends, exactly as `background-core` does for its stars.
//!
//! One renderer, two framings, in the same spirit as `planet-core`:
//!
//!   * `asteroid` points a camera at a lone ring of rubble around an empty
//!     focus, lit from a fixed off-screen sun ([`FIXED_SUN_DIR`]);
//!   * `solar` drops the same rocks into a gap between two planetary orbits and
//!     lights them from the star at the centre of the system.
//!
//! Both get there through [`RockLight`], so a new framing is a light source
//! rather than a second shader.
//!
//! A rock is drawn one of two ways, chosen once at generation time
//! ([`Asteroid::big`]) rather than per frame, so a rock does not change
//! character as you zoom:
//!
//!   * a **speck** — a 1-3 px block of the rock's albedo, depth-shaded and
//!     dithered. Near-free, and what the great majority of a belt is.
//!   * a **sprite** — a disc whose silhouette is warped by a low-frequency
//!     radial fbm (so no two rocks share an outline), surfaced with a cratered
//!     fbm + Worley pit field and Lambert-lit. This is the payoff for zooming in.

use dither_core::bayer;
use noise_core::{clamp01, fbm, mix, smoothstep, worley, Rgb};
use scene_core::{to_screen, Camera, Rng, ORBIT_FLATTEN};

use std::f32::consts::TAU;

/// Bounded, decorrelated per-rock noise offsets — the belt uses a 220-unit span
/// (small enough that f32 precision holds and the noise doesn't collapse).
fn seed_offsets(seed: u32) -> [f32; 3] {
    noise_core::seed_offsets(seed, 220.0)
}

/// Ordered-dither quantize to kill banding while staying crisp under motion.
/// Rocks use 22 levels; the shared 8x8 Bayer path lives in `dither-core`.
fn quant(o: Rgb, bx: f32) -> Rgb {
    dither_core::quant(o, bx, 22.0, 0.7)
}

// ===========================================================================
// The rock model
// ===========================================================================

/// Fixed off-screen sun direction for a belt with no star in frame, in the
/// screen frame (+x right, +y up, +z toward viewer). Upper-left, angled at the
/// camera so terminators fall pleasingly rather than dead edge-on.
pub const FIXED_SUN_DIR: [f32; 3] = [-0.60, 0.55, 0.58];

/// Rock albedos: a spread of carbonaceous greys and stony red-browns. One is
/// picked per rock by seed and tinted by its brightness.
pub const ROCK_TINTS: &[Rgb] = &[
    [0.52, 0.50, 0.47], // grey stone
    [0.44, 0.41, 0.39], // dark grey
    [0.56, 0.46, 0.36], // tan
    [0.50, 0.38, 0.30], // red-brown
    [0.40, 0.36, 0.34], // sooty carbon
    [0.60, 0.55, 0.48], // pale dust
];

/// One rock on its orbit. Distances are in **world units**; angles are radians.
#[derive(Clone, Copy)]
pub struct Asteroid {
    pub orbit: f32,  // orbital radius, world units
    pub radius: f32, // body radius, world units
    pub speed: f32,  // angular speed, radians per unit time
    pub phase: f32,  // angle at time 0
    pub spin: f32,   // sprite tumble turns per unit time (big rocks only)
    pub big: bool,   // rendered as a lit sprite (true) or a cheap speck (false)
    pub tint: Rgb,   // surface albedo
    pub seed: u32,   // this rock's noise seed
}

impl Asteroid {
    /// World-space position + a depth key at time `t`. `spacing` scales the
    /// orbit radius (a live UI multiplier). Depth > 0 means the rock is on the
    /// near side of the ring (drawn in front, a touch brighter and larger).
    pub fn at(&self, t: f32, spacing: f32) -> (f32, f32, f32) {
        let a = self.phase + self.speed * t;
        let (s, c) = a.sin_cos();
        let x = c * self.orbit * spacing;
        let y = s * self.orbit * ORBIT_FLATTEN * spacing;
        (x, y, s) // depth = sin(a): +1 at the front of the ellipse
    }
}

/// Belt population density in [0, 1] at normalized radius `rn` (0 = inner rim,
/// 1 = outer rim): a soft-edged plateau carved by a few Gaussian resonance gaps.
fn belt_density(rn: f32, gaps: &[(f32, f32); 3]) -> f32 {
    // Fade the very rims so the ring has soft edges, not hard walls.
    let mut d = smoothstep(0.0, 0.10, rn) * smoothstep(1.0, 0.90, rn);
    // A gentle overall crest so the middle is richer than the edges.
    d *= 0.7 + 0.3 * (1.0 - (rn - 0.5).abs() * 2.0);
    // Carve the gaps.
    for &(center, width) in gaps {
        let x = (rn - center) / width;
        d *= 1.0 - 0.9 * (-x * x).exp();
    }
    clamp01(d)
}

/// Scatter `count` rocks through the annulus `inner..outer`, drawing every
/// random choice from `rng` in a fixed order so a caller that has already used
/// the same generator keeps its own numbers.
///
/// Two or three Kirkwood-style resonance gaps are drawn FIRST, at seed-varied
/// radii — thin low-density annuli that give the belt structure without a
/// texture — then the rocks are rejection-sampled away from them. `seed` salts
/// each rock's own noise seed and is independent of the generator's state, so a
/// scene can place several belts without their rocks sharing surfaces.
///
/// `big_frac` is the share of rocks rendered as lit sprites rather than specks.
/// It is a framing decision, not a property of belts: at the `asteroid` demo's
/// close-up a generous share reads as texture, while a whole system wants a ring
/// that is mostly dust with a few rocks big enough to resolve.
pub fn scatter(
    rng: &mut Rng,
    seed: u32,
    inner: f32,
    outer: f32,
    count: usize,
    big_frac: f32,
) -> Vec<Asteroid> {
    let gaps = [
        (rng.range(0.18, 0.34), rng.range(0.030, 0.055)),
        (rng.range(0.44, 0.60), rng.range(0.028, 0.050)),
        (rng.range(0.70, 0.86), rng.range(0.024, 0.045)),
    ];

    // Reference radius for the Keplerian speed law (inner sweeps faster).
    let kref = inner;

    let mut rocks = Vec::with_capacity(count);
    for i in 0..count {
        // Sample an orbit radius, biased away from the gaps by rejection.
        let mut orbit = inner;
        for _ in 0..6 {
            let cand = rng.range(inner, outer);
            let rn = (cand - inner) / (outer - inner);
            orbit = cand;
            if rng.f() < belt_density(rn, &gaps) {
                break;
            }
        }

        // A small fraction are "big" rocks rendered as lit sprites; the rest
        // are tiny lit specks.
        let big = rng.below(big_frac);
        let radius = if big { rng.range(3.2, 6.6) } else { rng.range(0.55, 1.7) };

        // Keplerian-ish: inner rocks sweep faster. Direction shared so the
        // whole belt revolves the same way. A little per-rock jitter keeps
        // the ring from looking like a rigid turntable.
        let speed = 0.55 * (kref / orbit).powf(1.5) * rng.range(0.9, 1.1);
        let phase = rng.range(0.0, TAU);
        let spin = rng.range(0.2, 0.8) * if rng.below(0.5) { -1.0 } else { 1.0 };

        // Rocky albedo tinted by a per-rock brightness (carbonaceous rocks
        // are dim, stony ones catch more light).
        let base = ROCK_TINTS[(rng.f() * ROCK_TINTS.len() as f32) as usize % ROCK_TINTS.len()];
        let bright = rng.range(0.45, 1.0);
        let tint = [base[0] * bright, base[1] * bright, base[2] * bright];

        let rseed = seed.wrapping_mul(2_654_435_761).wrapping_add(i as u32 * 40_503 + 1);
        rocks.push(Asteroid { orbit, radius, speed, phase, spin, big, tint, seed: rseed });
    }
    rocks
}

// ===========================================================================
// The one walk
// ===========================================================================

/// Where a belt's light comes from — the crate's whole framing story.
#[derive(Clone, Copy)]
pub enum RockLight {
    /// A sun off the edge of the frame, in the same direction for every rock.
    /// This is `asteroid`'s belt around an empty focus.
    Fixed([f32; 3]),
    /// A star at a screen position, so each rock is lit from wherever the star
    /// actually is. This is `solar`'s belt inside a system.
    At(f32, f32),
}

impl RockLight {
    /// Unit light direction at screen `(sx, sy)`, in the tile's frame (+x right,
    /// +y up, +z toward viewer). The `At` case is `solar`'s planet lighting: the
    /// screen-space vector toward the star, biased toward the viewer so the
    /// terminator sits pleasingly rather than dead edge-on.
    #[inline]
    fn dir(&self, sx: f32, sy: f32) -> [f32; 3] {
        match *self {
            RockLight::Fixed(l) => l,
            RockLight::At(starx, stary) => {
                let (dx, dy) = (starx - sx, stary - sy);
                let lmag = (dx * dx + dy * dy).sqrt().max(1e-3);
                let (lx, ly) = (dx / lmag, -dy / lmag); // screen y is down → flip
                let lz = 0.55;
                let m = (lx * lx + ly * ly + lz * lz).sqrt();
                [lx / m, ly / m, lz / m]
            }
        }
    }
}

/// Which half of the ring to visit. A belt is drawn in two passes when there is
/// something at its focus to pass behind and in front of.
#[derive(Clone, Copy, PartialEq)]
pub enum Half {
    /// Every rock, back to front — a belt with nothing inside it.
    All,
    /// Rocks on the far side of the focus (depth < 0), drawn before the bodies.
    Far,
    /// Rocks on the near side (depth >= 0), drawn after them.
    Near,
}

/// What one rock is worth this frame: where it lands, how big, how lit.
/// [`visit_rocks`] produces these; a consumer plots them or packs them for the
/// GPU.
#[derive(Clone, Copy)]
pub struct RockDraw {
    pub big: bool,
    /// Screen position of the rock's centre, px.
    pub sx: f32,
    pub sy: f32,
    /// On-screen radius in px, already grown for near-side rocks.
    pub rad_px: f32,
    pub tint: Rgb,
    /// Depth brightness multiplier.
    pub shade: f32,
    /// Tumble angle (sprites only).
    pub spin_a: f32,
    /// Unit light direction (sprites only).
    pub light: [f32; 3],
    pub seed: u32,
}

/// Depth → brightness: rocks on the near side (depth ~ +1) catch a touch more
/// light than those on the far side (depth ~ −1). A subtle read, not a spotlight.
fn depth_shade(depth: f32) -> f32 {
    0.66 + 0.34 * (0.5 + 0.5 * depth)
}

/// Walk the belt back-to-front and hand every visible rock to `emit`.
///
/// This is the crate's single traversal: [`paint_rocks`] plots what it yields,
/// and the GPU path packs the same yields into instance records, so the two
/// renderers cannot drift about *which* rocks are drawn, where, or in what
/// order. Cost tracks rocks, not pixels.
///
/// `half` selects the far or near side of the ring (see [`Half`]); `only_big`
/// restricts the pass to one of the two rock kinds, which is what lets a GPU
/// consumer coalesce a whole side into two instanced draws while the CPU walks
/// it in exactly the same order. `amount` in `0..=1` thins the belt live — the
/// rocks are generated in no particular radial order, so taking a prefix is a
/// uniform thinning rather than a haircut on one rim.
///
/// `order` is a caller-owned scratch buffer, so a scene that draws four passes a
/// frame allocates nothing.
#[allow(clippy::too_many_arguments)]
pub fn visit_rocks<E>(
    rocks: &[Asteroid],
    order: &mut Vec<(f32, u32)>,
    w: u32,
    h: u32,
    cam: &Camera,
    t: f32,
    spacing: f32,
    rock_size: f32,
    amount: f32,
    light: RockLight,
    half: Half,
    only_big: Option<bool>,
    mut emit: E,
) where
    E: FnMut(&RockDraw),
{
    let n = ((rocks.len() as f32 * clamp01(amount)) as usize).min(rocks.len());
    if n == 0 {
        return;
    }
    let (wf, hf) = (w as f32, h as f32);

    // Depth-sort a lightweight (depth, index) list back-to-front. Hundreds of
    // entries — trivially cheap next to the per-pixel sprite work.
    order.clear();
    order.reserve(n);
    for (i, rk) in rocks[..n].iter().enumerate() {
        let (_, _, depth) = rk.at(t, spacing);
        order.push((depth, i as u32));
    }
    order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    for &(depth, i) in order.iter() {
        let rk = &rocks[i as usize];
        if let Some(big) = only_big {
            if rk.big != big {
                continue;
            }
        }
        match half {
            Half::All => {}
            Half::Far if depth < 0.0 => {}
            Half::Near if depth >= 0.0 => {}
            _ => continue,
        }
        let (wx, wy, _) = rk.at(t, spacing);
        let (sx, sy) = to_screen(wx, wy, cam, w, h);
        // Near-side rocks read a hair larger, as if a touch closer.
        let grow = 1.0 + 0.22 * depth.max(0.0);
        let rad_px = rk.radius * rock_size * grow * cam.zoom;
        if rad_px < 0.25 {
            continue;
        }
        // Cull rocks fully off-screen (crucial when zoomed in).
        let e = rad_px * 1.5 + 2.0;
        if sx + e < 0.0 || sx - e > wf || sy + e < 0.0 || sy - e > hf {
            continue;
        }
        let rad_px = if rk.big { rad_px.max(2.0) } else { rad_px };
        emit(&RockDraw {
            big: rk.big,
            sx,
            sy,
            rad_px,
            tint: rk.tint,
            shade: depth_shade(depth),
            spin_a: rk.phase + rk.spin * t * TAU,
            light: light.dir(sx, sy),
            seed: rk.seed,
        });
    }
}

/// Plot every rock [`visit_rocks`] yields into `out` (RGBA, `w*h*4` bytes).
/// Arguments are that walk's, verbatim.
#[allow(clippy::too_many_arguments)]
pub fn paint_rocks(
    out: &mut [u8],
    rocks: &[Asteroid],
    order: &mut Vec<(f32, u32)>,
    w: u32,
    h: u32,
    cam: &Camera,
    t: f32,
    spacing: f32,
    rock_size: f32,
    amount: f32,
    light: RockLight,
    half: Half,
    only_big: Option<bool>,
) {
    visit_rocks(
        rocks, order, w, h, cam, t, spacing, rock_size, amount, light, half, only_big,
        |r| {
            if r.big {
                plot_sprite(out, w, h, r.sx, r.sy, r.rad_px, r.tint, r.shade, r.seed, r.spin_a, r.light);
            } else {
                plot_speck(out, w, h, r.sx, r.sy, r.rad_px, r.tint, r.shade);
            }
        },
    );
}

// ===========================================================================
// The two rock renderers
// ===========================================================================

/// The block edge in px [`plot_speck`] stamps for an on-screen radius. Shared
/// with the GPU path, which sizes its instance quad from exactly this.
#[inline]
pub fn speck_edge(rad_px: f32) -> i32 {
    ((rad_px * 2.0).round() as i32).clamp(1, 3)
}

/// Plot a tiny lit speck: a `d`×`d` block of the rock's tint, dithered. `d` is
/// derived from the on-screen radius and clamped to the 1–3px "belt dust" band.
/// Composited opaquely over the background — cheap, no per-pixel lighting.
pub fn plot_speck(out: &mut [u8], w: u32, h: u32, sx: f32, sy: f32, rad_px: f32, tint: Rgb, shade: f32) {
    let d = speck_edge(rad_px);
    let x0 = (sx - d as f32 * 0.5).round() as i32;
    let y0 = (sy - d as f32 * 0.5).round() as i32;
    let col = [tint[0] * shade, tint[1] * shade, tint[2] * shade];
    for oy in 0..d {
        let py = y0 + oy;
        if py < 0 || py >= h as i32 {
            continue;
        }
        for ox in 0..d {
            let px = x0 + ox;
            if px < 0 || px >= w as i32 {
                continue;
            }
            let q = quant(col, bayer(px as u32, py as u32));
            let idx = ((py as u32 * w + px as u32) * 4) as usize;
            out[idx] = (q[0] * 255.0) as u8;
            out[idx + 1] = (q[1] * 255.0) as u8;
            out[idx + 2] = (q[2] * 255.0) as u8;
            out[idx + 3] = 255;
        }
    }
}

/// Half-extent in px of the box [`plot_sprite`] walks — the silhouette warp can
/// push the edge out to ~1.3 radii, so the box is padded. Shared with the GPU
/// path, whose instance quad has to cover exactly the pixels the CPU visits.
#[inline]
pub fn sprite_reach(rad_px: f32) -> f32 {
    rad_px * 1.34 + 1.5
}

/// Render a big rock as a lumpy Lambert-lit sprite, composited into `out` at
/// screen `(sx, sy)`. The silhouette is a disc warped by a low-frequency radial
/// noise (so no two rocks share an outline), the surface is a cratered fbm, and
/// lighting is Lambert against `light` (+x right, +y up, +z toward viewer).
/// `spin_a` tumbles the surface/silhouette so the rock turns as it drifts.
#[allow(clippy::too_many_arguments)]
pub fn plot_sprite(
    out: &mut [u8],
    w: u32,
    h: u32,
    sx: f32,
    sy: f32,
    rad_px: f32,
    tint: Rgb,
    shade: f32,
    seed: u32,
    spin_a: f32,
    light: [f32; 3],
) {
    let reach = sprite_reach(rad_px);
    let x0 = (sx - reach).floor() as i32;
    let y0 = (sy - reach).floor() as i32;
    let x1 = (sx + reach).ceil() as i32;
    let y1 = (sy + reach).ceil() as i32;
    let ofs = seed_offsets(seed);
    let (sina, cosa) = spin_a.sin_cos();
    let l = light;

    for py in y0..=y1 {
        if py < 0 || py >= h as i32 {
            continue;
        }
        for px in x0..=x1 {
            if px < 0 || px >= w as i32 {
                continue;
            }
            let nx = (px as f32 + 0.5 - sx) / rad_px;
            let ny = (sy - (py as f32 + 0.5)) / rad_px;
            let r = (nx * nx + ny * ny).sqrt();

            // Low-freq radial warp of the unit boundary → an irregular lump.
            let theta = ny.atan2(nx) + spin_a;
            let warp = fbm(theta.cos() * 1.7 + ofs[0], theta.sin() * 1.7 + ofs[1], 3.0, 3);
            let edge = 0.78 + 0.34 * warp; // silhouette radius in [~0.78, ~1.12]
            if r > edge {
                continue;
            }

            // Fake a rounded surface inside the warped silhouette.
            let rn = (r / edge).min(1.0);
            let nz = (1.0 - rn * rn).max(0.0).sqrt();
            // Rotate the surface point about Y by the tumble so craters drift.
            let ssx = nx * cosa + nz * sina + ofs[0];
            let ssy = ny + ofs[1];
            let ssz = -nx * sina + nz * cosa + ofs[2];

            // Cratered, mottled albedo.
            let mott = fbm(ssx * 3.0, ssy * 3.0, ssz * 3.0, 4);
            let pit = smoothstep(0.16, 0.0, worley(ssx * 2.4, ssy * 2.4, ssz * 2.4));
            let mut col = [
                tint[0] * (0.72 + 0.5 * mott),
                tint[1] * (0.72 + 0.5 * mott),
                tint[2] * (0.72 + 0.5 * mott),
            ];
            col = mix(col, [col[0] * 0.5, col[1] * 0.5, col[2] * 0.52], pit * 0.7);

            // Lambert against the sun, with a little ambient fill.
            let diff = (nx * l[0] + ny * l[1] + nz * l[2]).max(0.0);
            let lit = (0.14 + 0.9 * diff) * shade;
            let mut o = [col[0] * lit, col[1] * lit, col[2] * lit];

            // Crisp darkened limb for sprite readability.
            if rn > 1.0 - 1.6 / rad_px {
                o = [o[0] * 0.34, o[1] * 0.34, o[2] * 0.38];
            }

            let q = quant(o, bayer(px as u32, py as u32));
            let idx = ((py as u32 * w + px as u32) * 4) as usize;
            out[idx] = (q[0] * 255.0) as u8;
            out[idx + 1] = (q[1] * 255.0) as u8;
            out[idx + 2] = (q[2] * 255.0) as u8;
            out[idx + 3] = 255;
        }
    }
}

// ---------------------------------------------------------------------------

/// The GPU instance records + GLSL for both rock renderers.
///
/// **Browser-only, and gated so that it is** — see the same note on
/// `planet_core`'s `mod gl`. Another caller of the seeded helpers in this
/// crate's LTO unit is enough to re-price their inlining and move `out/`.
#[cfg(any(feature = "gl", test))]
mod gl;
#[cfg(any(feature = "gl", test))]
pub use gl::{
    gl_rock_instances, gl_speck_instances, GL_ROCK_SHADER, GL_ROCK_STRIDE, GL_SPECK_SHADER,
    GL_SPECK_STRIDE,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn belt(seed: u32, n: usize) -> Vec<Asteroid> {
        let mut rng = Rng::new(seed);
        scatter(&mut rng, seed, 120.0, 300.0, n, 0.055)
    }

    /// The scatter must respect its annulus and stay finite — a rock outside it
    /// would sit in an orbit the caller thought it had left clear.
    #[test]
    fn rocks_land_inside_the_annulus() {
        let rocks = belt(7, 400);
        assert_eq!(rocks.len(), 400);
        for r in &rocks {
            assert!((120.0..=300.0).contains(&r.orbit), "orbit {} outside the annulus", r.orbit);
            assert!(r.radius > 0.0 && r.radius.is_finite());
            assert!(r.speed.is_finite() && r.speed > 0.0);
        }
        // A belt is mostly dust. If this ever flips, a scene sized for a handful
        // of sprites is suddenly shading hundreds of them.
        let big = rocks.iter().filter(|r| r.big).count();
        assert!(big > 0 && big < rocks.len() / 8, "{big} of {} rocks are sprites", rocks.len());
    }

    /// The gaps have to actually carve: a belt with a flat radial histogram
    /// means the rejection sampling is not biting and the ring reads as a
    /// featureless annulus.
    #[test]
    fn resonance_gaps_thin_the_ring() {
        let rocks = belt(21, 3000);
        let mut bins = [0usize; 20];
        for r in &rocks {
            let rn = (r.orbit - 120.0) / 180.0;
            bins[((rn * 20.0) as usize).min(19)] += 1;
        }
        let peak = *bins.iter().max().unwrap();
        let trough = *bins[2..18].iter().min().unwrap();
        assert!(trough * 2 < peak, "radial histogram is flat: peak {peak}, trough {trough}");
    }

    /// The two halves must partition the belt exactly — `solar` draws them
    /// either side of its bodies, so a rock counted twice is drawn twice and a
    /// rock counted neither way silently vanishes.
    #[test]
    fn far_and_near_partition_the_belt() {
        let rocks = belt(3, 500);
        let cam = Camera { x: 0.0, y: 0.0, zoom: 1.4 };
        let count = |half, only_big| {
            let mut n = 0;
            let mut o = Vec::new();
            visit_rocks(
                &rocks, &mut o, 400, 260, &cam, 0.7, 1.0, 1.0, 1.0,
                RockLight::Fixed(FIXED_SUN_DIR), half, only_big, |_| n += 1,
            );
            n
        };
        let all = count(Half::All, None);
        assert!(all > 50, "only {all} rocks visible — the walk is culling everything");
        assert_eq!(count(Half::Far, None) + count(Half::Near, None), all);
        assert_eq!(count(Half::All, Some(true)) + count(Half::All, Some(false)), all);
        // ...and the four passes `solar` actually issues must add up too.
        let split: usize = [Half::Far, Half::Near]
            .iter()
            .flat_map(|&h| [Some(true), Some(false)].map(move |b| (h, b)))
            .map(|(h, b)| count(h, b))
            .sum();
        assert_eq!(split, all);
    }

    /// `amount` thins live, and 1.0 must be the whole belt untouched.
    #[test]
    fn amount_thins_the_belt() {
        let rocks = belt(9, 400);
        let cam = Camera::centered();
        let count = |amt| {
            let mut n = 0;
            let mut o = Vec::new();
            visit_rocks(
                &rocks, &mut o, 900, 500, &cam, 0.0, 1.0, 1.0, amt,
                RockLight::Fixed(FIXED_SUN_DIR), Half::All, None, |_| n += 1,
            );
            n
        };
        let full = count(1.0);
        assert!(count(0.0) == 0);
        assert!(count(0.5) < full && count(0.5) > 0);
        assert_eq!(count(2.0), full, "over 1.0 must clamp, not index past the end");
    }
}
