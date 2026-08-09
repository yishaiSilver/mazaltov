// speck.glsl — the GPU twin of `plot_speck`, the 1-3 px block that almost every
// rock in a belt turns out to be.
//
// Concatenated after `noise_core::GL_PRELUDE` + `dither_core::GL_PRELUDE`, and
// paired with a vertex shader that expands one instance record into a quad:
//
//   stride 6 — (x0, y0, edge) then (r, g, b)
//
// `x0`/`y0` are `plot_speck`'s own rounded block origin, so the quad covers the
// exact pixels the CPU stamps. That matters more than it looks: the dither bias
// is a function of the PIXEL, so a quad one px wider would quantize at
// coordinates the CPU never visits and the block would come out a different
// colour rather than merely a different size.
//
// The colour arrives pre-multiplied by the rock's depth shade and unquantized —
// per-pixel is the only place the Bayer bias can be applied.

uniform int u_vh;    // viewport height, for the top-down row index

in vec3 v_col;

out vec4 fragColor;

void main() {
  int px = int(gl_FragCoord.x);
  int py = u_vh - 1 - int(gl_FragCoord.y);
  // Opaque: `plot_speck` composites over the background rather than blending.
  fragColor = vec4(toByte(quant(v_col, bayer(px, py), 22.0, 0.7)), 1.0);
}
