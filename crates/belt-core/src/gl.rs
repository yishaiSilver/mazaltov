//! The belt's WebGL2 instance records — see the module doc-comment in lib.rs for
//! why this is not compiled into the native build.
//!
//! A belt is the one thing in the workspace that is neither a fullscreen pass
//! nor a handful of quads: hundreds of bodies, each a few pixels. Neither of the
//! shapes the other crates use fits it. Point sprites cannot carry a rock's
//! silhouette, and one quad per rock would be hundreds of draw calls a frame.
//!
//! So a rock is an **instance**: [`gl_speck_instances`] and
//! [`gl_rock_instances`] pack one record per rock out of the very walk
//! [`paint_rocks`] plots from, and the caller draws each pass as a single
//! instanced quad. Four passes cover a belt with something at its focus — far
//! specks, far sprites, near specks, near sprites — which is four draw calls for
//! the whole ring, in exactly the order the CPU paints it.

use super::*;

/// Floats per speck instance: `(x0, y0, edge, r, g, b)` — the destination block
/// in screen px, and the pre-dither colour. The quantizer runs per pixel in the
/// shader, because its Bayer bias is a function of the pixel, not the rock.
pub const GL_SPECK_STRIDE: usize = 6;

/// Floats per sprite instance: `(sx, sy, rad, reach)`, `(r, g, b, shade)`,
/// `(ofs.xyz, spin)`, `(light.xyz, _)` — four vec4 attributes.
pub const GL_ROCK_STRIDE: usize = 16;

/// The GLSL ES 3.00 fragment shader for a speck. Not a complete program: it is
/// concatenated after `noise_core::GL_PRELUDE` + `dither_core::GL_PRELUDE`, and
/// paired with a vertex shader that expands `(x0, y0, edge)` into a quad.
pub const GL_SPECK_SHADER: &str = include_str!("speck.glsl");

/// The GLSL ES 3.00 fragment shader for a lit sprite — the GPU twin of
/// [`plot_sprite`]. Same prelude and same quad expansion as the speck.
pub const GL_ROCK_SHADER: &str = include_str!("rock.glsl");

/// Pack the specks of one pass into `out`, returning how many were written.
///
/// Arguments are [`visit_rocks`]'s; `only_big` is pinned to `Some(false)`, so a
/// caller picks the side of the ring and gets its dust.
#[allow(clippy::too_many_arguments)]
pub fn gl_speck_instances(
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
    out: &mut [f32],
) -> usize {
    let cap = out.len() / GL_SPECK_STRIDE;
    let mut n = 0;
    visit_rocks(
        rocks, order, w, h, cam, t, spacing, rock_size, amount, light, half, Some(false),
        |r| {
            if n >= cap {
                return;
            }
            // `plot_speck`'s own block placement, so the quad covers exactly the
            // pixels the CPU stamps — not a pixel more, or the dither pattern
            // would be sampled at coordinates the CPU never visits.
            let d = speck_edge(r.rad_px);
            let o = n * GL_SPECK_STRIDE;
            out[o] = (r.sx - d as f32 * 0.5).round();
            out[o + 1] = (r.sy - d as f32 * 0.5).round();
            out[o + 2] = d as f32;
            out[o + 3] = r.tint[0] * r.shade;
            out[o + 4] = r.tint[1] * r.shade;
            out[o + 5] = r.tint[2] * r.shade;
            n += 1;
        },
    );
    n
}

/// Pack the lit sprites of one pass into `out`, returning how many were written.
/// The companion to [`gl_speck_instances`], with `only_big` pinned to
/// `Some(true)`.
#[allow(clippy::too_many_arguments)]
pub fn gl_rock_instances(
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
    out: &mut [f32],
) -> usize {
    let cap = out.len() / GL_ROCK_STRIDE;
    let mut n = 0;
    visit_rocks(
        rocks, order, w, h, cam, t, spacing, rock_size, amount, light, half, Some(true),
        |r| {
            if n >= cap {
                return;
            }
            let ofs = seed_offsets(r.seed);
            let o = n * GL_ROCK_STRIDE;
            out[o..o + 4].copy_from_slice(&[r.sx, r.sy, r.rad_px, sprite_reach(r.rad_px)]);
            out[o + 4..o + 8].copy_from_slice(&[r.tint[0], r.tint[1], r.tint[2], r.shade]);
            out[o + 8..o + 12].copy_from_slice(&[ofs[0], ofs[1], ofs[2], r.spin_a]);
            out[o + 12..o + 16].copy_from_slice(&[r.light[0], r.light[1], r.light[2], 0.0]);
            n += 1;
        },
    );
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belt(n: usize) -> Vec<Asteroid> {
        let mut rng = Rng::new(11);
        scatter(&mut rng, 11, 130.0, 320.0, n, 0.055)
    }

    /// The instance records are a wire format: the vertex shader reads them as
    /// four (or two) vec4s, so the strides must match what the GLSL declares.
    #[test]
    fn glsl_attribute_layout_matches_the_rust() {
        assert!(
            GL_SPECK_SHADER.contains(&format!("stride {GL_SPECK_STRIDE} ")),
            "speck.glsl must document `stride {GL_SPECK_STRIDE}`"
        );
        assert!(
            GL_ROCK_SHADER.contains(&format!("stride {GL_ROCK_STRIDE} ")),
            "rock.glsl must document `stride {GL_ROCK_STRIDE}`"
        );
        // Both fragment shaders read the screen row through the same top-down
        // flip the CPU plotters index with.
        for (name, src) in [("speck", GL_SPECK_SHADER), ("rock", GL_ROCK_SHADER)] {
            assert!(src.contains("u_vh"), "{name}.glsl must take the viewport height");
        }
    }

    /// The GPU has to be handed the same rocks, in the same order, at the same
    /// places — the instance count and the CPU's visit count are the same walk.
    #[test]
    fn instances_are_the_rocks_the_walk_yields() {
        let rocks = belt(600);
        let cam = Camera { x: 8.0, y: -3.0, zoom: 1.1 };
        let (mut o1, mut o2) = (Vec::new(), Vec::new());
        let mut specks = vec![0.0f32; 4096 * GL_SPECK_STRIDE];
        let mut sprites = vec![0.0f32; 256 * GL_ROCK_STRIDE];
        for half in [Half::Far, Half::Near] {
            let mut want_speck = Vec::new();
            let mut want_sprite = Vec::new();
            visit_rocks(
                &rocks, &mut o1, 320, 200, &cam, 1.3, 1.0, 1.6, 1.0,
                RockLight::At(160.0, 100.0), half, None,
                |r| if r.big { want_sprite.push((r.sx, r.sy)) } else { want_speck.push((r.sx, r.sy)) },
            );
            let ns = gl_speck_instances(
                &rocks, &mut o2, 320, 200, &cam, 1.3, 1.0, 1.6, 1.0,
                RockLight::At(160.0, 100.0), half, &mut specks,
            );
            let nr = gl_rock_instances(
                &rocks, &mut o2, 320, 200, &cam, 1.3, 1.0, 1.6, 1.0,
                RockLight::At(160.0, 100.0), half, &mut sprites,
            );
            assert_eq!(ns, want_speck.len());
            assert_eq!(nr, want_sprite.len());
            for (k, &(sx, sy)) in want_sprite.iter().enumerate() {
                assert_eq!(sprites[k * GL_ROCK_STRIDE], sx, "sprite {k} x");
                assert_eq!(sprites[k * GL_ROCK_STRIDE + 1], sy, "sprite {k} y");
            }
            assert!(specks[..ns * GL_SPECK_STRIDE].iter().all(|v| v.is_finite()));
            assert!(sprites[..nr * GL_ROCK_STRIDE].iter().all(|v| v.is_finite()));
        }
    }

    /// A short buffer must truncate rather than overrun.
    #[test]
    fn instance_buffers_are_respected() {
        let rocks = belt(900);
        let mut order = Vec::new();
        let mut small = vec![0.0f32; 5 * GL_SPECK_STRIDE];
        let n = gl_speck_instances(
            &rocks, &mut order, 900, 500, &Camera::centered(), 0.0, 1.0, 1.0, 1.0,
            RockLight::Fixed(FIXED_SUN_DIR), Half::All, &mut small,
        );
        assert_eq!(n, 5);
    }
}
