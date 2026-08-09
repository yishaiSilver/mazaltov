//! The comet's WebGL2 instance records — see the module doc-comment in lib.rs
//! for why this is not compiled into the native build.
//!
//! A comet is already a scatter on the CPU: [`visit_splats`] produces a few
//! hundred soft discs and [`splat`] stamps them. The GPU wants exactly the same
//! list, as instances of one quad — so this module is thin on purpose. All the
//! Kepler solving, the anti-sunward geometry and the fbm that roughens the
//! plumes stay in Rust, and the shader is handed nothing but discs.
//!
//! The one thing that has to be got right is the arithmetic of the blend.
//! `add_px` TRUNCATES its addend to a byte before adding, where a float
//! framebuffer blend would add first and round afterwards — over the ~260 discs
//! of a bright comet that difference would compound into visible banding. So the
//! fragment shader emits `toByte(...)`, i.e. a whole number of 255ths, and an
//! `ONE, ONE` blend then lands on precisely the byte the CPU computes.

use super::*;

/// Floats per splat instance: `(cx, cy, rad)` then `(r, g, b)` — the disc's
/// centre and radius in screen px, and its colour before the falloff. The
/// falloff and its dither are per-pixel, so they stay in the shader.
pub const GL_SPLAT_STRIDE: usize = 6;

/// The GLSL ES 3.00 fragment shader for one additive disc. Not a complete
/// program: it is concatenated after `noise_core::GL_PRELUDE` +
/// `dither_core::GL_PRELUDE`, and paired with a vertex shader that expands
/// `(cx, cy, rad)` into a quad.
pub const GL_SHADER: &str = include_str!("splat.glsl");

/// Pack one comet's head into `out` as instance records, returning how many
/// discs were written. Arguments are [`visit_splats`]'s, verbatim.
#[allow(clippy::too_many_arguments)]
pub fn gl_splat_instances(
    w: u32,
    h: u32,
    cam: &Camera,
    c: &Comet,
    spacing: f32,
    starx: f32,
    stary: f32,
    t: f32,
    tail: f32,
    out: &mut [f32],
) -> usize {
    let cap = out.len() / GL_SPLAT_STRIDE;
    let mut n = 0;
    visit_splats(w, h, cam, c, spacing, starx, stary, t, tail, |cx, cy, rad, col| {
        if n >= cap {
            return;
        }
        let o = n * GL_SPLAT_STRIDE;
        out[o..o + 3].copy_from_slice(&[cx, cy, rad]);
        out[o + 3..o + 6].copy_from_slice(&col);
        n += 1;
    });
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Comet = Comet {
        a: 260.0, e: 0.68, arg: 2.1, period: 9.0, phase: 0.0, tilt: 0.95,
        nucleus: 3.6, tint: 0, seed: 909,
    };

    /// The instance record is a wire format between two languages.
    #[test]
    fn glsl_attribute_layout_matches_the_rust() {
        assert!(
            GL_SHADER.contains(&format!("stride {GL_SPLAT_STRIDE} ")),
            "splat.glsl must document `stride {GL_SPLAT_STRIDE}`"
        );
        // The degenerate-disc cutoff is shared, not restated — a shader that
        // hard-coded its own would drop or duplicate the smallest tail discs.
        assert!(
            GL_SHADER.contains(&format!("{DOT_RADIUS}")),
            "splat.glsl must collapse below DOT_RADIUS ({DOT_RADIUS})"
        );
        assert!(GL_SHADER.contains("u_vh"), "splat.glsl must take the viewport height");
    }

    /// Every disc the CPU splats has to reach the GPU, in order, unchanged.
    #[test]
    fn instances_are_the_discs_the_walk_yields() {
        let cam = Camera { x: 20.0, y: -5.0, zoom: 2.0 };
        let mut want = Vec::new();
        visit_splats(480, 300, &cam, &C, 1.0, 240.0, 150.0, 1.7, 1.0, |cx, cy, r, col| {
            want.push((cx, cy, r, col))
        });
        let mut buf = vec![0.0f32; MAX_SPLATS_PER_COMET * GL_SPLAT_STRIDE];
        let n = gl_splat_instances(480, 300, &cam, &C, 1.0, 240.0, 150.0, 1.7, 1.0, &mut buf);
        assert_eq!(n, want.len());
        assert!(n > 20, "only {n} discs — the head is not being streamed");
        for (k, (cx, cy, r, col)) in want.iter().enumerate() {
            let o = k * GL_SPLAT_STRIDE;
            assert_eq!(&buf[o..o + 3], &[*cx, *cy, *r], "disc {k} geometry");
            assert_eq!(&buf[o + 3..o + 6], col, "disc {k} colour");
        }
    }

    /// A short buffer truncates rather than overruns.
    #[test]
    fn the_instance_buffer_is_respected() {
        let mut small = vec![0.0f32; 4 * GL_SPLAT_STRIDE];
        let n = gl_splat_instances(
            480, 300, &Camera::centered(), &C, 1.0, 240.0, 150.0, 0.0, 1.0, &mut small,
        );
        assert_eq!(n, 4);
    }
}
