// rock.glsl — the GPU twin of `plot_sprite`: the handful of rocks in a belt big
// enough to be worth a silhouette and a surface.
//
// Concatenated after `noise_core::GL_PRELUDE` + `dither_core::GL_PRELUDE`, and
// paired with a vertex shader that expands one instance record into a quad:
//
//   stride 16 — (sx, sy, rad, reach), (r, g, b, shade), (ofs.xyz, spin), (light.xyz, _)
//
// `reach` is `sprite_reach`, the padded half-extent of the box the CPU walks —
// the silhouette warp can push the edge out to ~1.3 radii, and a quad cropped to
// `rad` would clip the lumps off.
//
// Unlike the star and planet shaders this one has no tile behind it: `plot_sprite`
// writes straight to the frame, so the mapping here is the identity and the only
// thing to get right is the top-down row flip. Everything else is transliterated
// line for line, including the darkened limb, which is a `1.6 / rad` band and so
// is the one term that changes with zoom.

uniform int u_vh;    // viewport height, for the top-down row index

in vec3 v_body;      // sx, sy, rad — screen px
in vec4 v_tint;      // albedo rgb, depth shade
in vec4 v_ofs;       // seed offsets xyz (span 220), tumble angle
in vec3 v_light;     // unit light dir (+x right, +y up, +z toward viewer)

out vec4 fragColor;

void main() {
  float sx = v_body.x, sy = v_body.y, rad = v_body.z;
  int ipx = int(gl_FragCoord.x);
  int ipy = u_vh - 1 - int(gl_FragCoord.y);
  // `gl_FragCoord.x` IS `px + 0.5`, and `u_vh - gl_FragCoord.y` IS `py + 0.5`,
  // so these are the CPU's two expressions with the halves already folded in.
  float nx = (gl_FragCoord.x - sx) / rad;
  float ny = (sy - (float(u_vh) - gl_FragCoord.y)) / rad;
  float r = sqrt(nx * nx + ny * ny);

  // Low-freq radial warp of the unit boundary → an irregular lump.
  float spin = v_ofs.w;
  float theta = atan(ny, nx) + spin;
  float warp = fbm(cos(theta) * 1.7 + v_ofs.x, sin(theta) * 1.7 + v_ofs.y, 3.0, 3);
  float edge = 0.78 + 0.34 * warp;   // silhouette radius in [~0.78, ~1.12]
  if (r > edge) discard;

  // Fake a rounded surface inside the warped silhouette.
  float rn = min(r / edge, 1.0);
  float nz = sqrt(max(1.0 - rn * rn, 0.0));
  // Rotate the surface point about Y by the tumble so craters drift.
  float sa = sin(spin), ca = cos(spin);
  float ssx = nx * ca + nz * sa + v_ofs.x;
  float ssy = ny + v_ofs.y;
  float ssz = -nx * sa + nz * ca + v_ofs.z;

  // Cratered, mottled albedo.
  float mott = fbm(ssx * 3.0, ssy * 3.0, ssz * 3.0, 4);
  float pit = sstep(0.16, 0.0, worley(ssx * 2.4, ssy * 2.4, ssz * 2.4));
  vec3 col = v_tint.rgb * (0.72 + 0.5 * mott);
  col = lerp3(col, col * vec3(0.5, 0.5, 0.52), pit * 0.7);

  // Lambert against the light, with a little ambient fill.
  float diff = max(nx * v_light.x + ny * v_light.y + nz * v_light.z, 0.0);
  float lit = (0.14 + 0.9 * diff) * v_tint.w;
  vec3 o = col * lit;

  // Crisp darkened limb for sprite readability.
  if (rn > 1.0 - 1.6 / rad) o *= vec3(0.34, 0.34, 0.38);

  fragColor = vec4(toByte(quant(o, bayer(ipx, ipy), 22.0, 0.7)), 1.0);
}
