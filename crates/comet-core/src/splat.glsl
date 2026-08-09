// splat.glsl — the GPU twin of `splat`, the one primitive a comet is made of.
//
// Concatenated after `noise_core::GL_PRELUDE` + `dither_core::GL_PRELUDE`, and
// paired with a vertex shader that expands one instance record into a quad:
//
//   stride 6 — (cx, cy, rad) then (r, g, b)
//
// Two things the pairing has to agree on:
//
//   * **The degenerate disc.** Below radius 0.6 (`DOT_RADIUS`) a disc covers no
//     pixel centre at all, so the CPU stops integrating and writes one
//     full-strength pixel instead. The vertex shader collapses the quad to that
//     same single pixel and the branch below matches its colour, or the faint
//     tips of every tail would simply vanish on the GPU.
//   * **The blend arithmetic.** `add_px` truncates its addend to a whole 255th
//     BEFORE adding. `toByte` here does the same, so an `ONE, ONE` blend over an
//     8-bit target lands on exactly the byte the CPU computes — which matters
//     because a bright comet lays down a couple of hundred of these discs on top
//     of one another and a half-255th of drift per disc would band the plume.

uniform int u_vh;    // viewport height, for the top-down row index

in vec3 v_col;
in vec3 v_disc;      // cx, cy, rad — screen px

out vec4 fragColor;

void main() {
  float rad = v_disc.z;
  if (rad < 0.6) {
    // One pixel at full strength; the vertex shader has already cropped the
    // quad to it.
    fragColor = vec4(toByte(v_col), 1.0);
    return;
  }
  // `gl_FragCoord.x` IS `px + 0.5`, and `u_vh - gl_FragCoord.y` IS `py + 0.5`.
  float dx = gl_FragCoord.x - v_disc.x;
  float dy = (float(u_vh) - gl_FragCoord.y) - v_disc.y;
  float q = (dx * dx + dy * dy) / (rad * rad);
  if (q >= 1.0) discard;

  int px = int(gl_FragCoord.x);
  int py = u_vh - 1 - int(gl_FragCoord.y);
  // Smooth core-bright falloff; dither so faint tiers don't band.
  float fall = pow(1.0 - q, 1.6) + bayer(px, py) * 0.04;
  if (fall <= 0.0) discard;

  fragColor = vec4(toByte(v_col * fall), 1.0);
}
