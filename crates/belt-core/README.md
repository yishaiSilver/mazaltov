# belt-core

**The** asteroid renderer: the seeded annulus scatter, and the two ways a rock is
drawn. Used by [`asteroid`](../asteroid/README.md) for a lone ring of rubble and
by [`solar`](../solar/README.md) for the belt between two planetary orbits.

A belt breaks the shape every other body renderer in the workspace has. A planet
or a star is *one* expensive thing you shade into a tile and blit; a belt is
several hundred cheap things, almost all of which land on a handful of pixels. So
there is no tile here at all — rocks are plotted straight into the frame.

## One walk

`visit_rocks` is the only traversal. It depth-sorts the ring, decides what each
rock is worth this frame — where it lands, how big, how lit — and hands it to a
consumer:

- `paint_rocks` plots it (`plot_speck` / `plot_sprite`);
- `gl_speck_instances` / `gl_rock_instances` pack it into a GPU instance record.

Same discipline as [`background-core`](../background-core/README.md)'s stars, and
for the same reason: the two renderers cannot drift about *which* rocks are drawn,
where, or in what order, because there is only one place that decides.

## Two kinds of rock, chosen once

`Asteroid::big` is decided at generation time, not per frame, so a rock does not
change character as you zoom.

| | what it is | cost |
|---|---|---|
| **speck** | a 1–3 px block of the rock's albedo, depth-shaded and Bayer-dithered | a few stores |
| **sprite** | a disc whose silhouette is warped by a low-frequency radial fBm, surfaced with a cratered fBm + Worley pit field, Lambert-lit | a small per-pixel loop |

`big_frac` — the share that are sprites — is a **framing** decision rather than a
property of belts. `asteroid`'s close-up camera wants 5.5%, where a generous share
of resolvable rocks reads as texture; `solar` wants 2.5%, where any more starts
looking like a second population of moons.

`belt_density` carves two or three Kirkwood-style resonance gaps by rejection
sampling, which is what gives a ring structure without a texture, and the depth
shading is what sells the perspective squash.

## Two framings, one light

`RockLight` is the whole difference between the two callers:

- `Fixed(FIXED_SUN_DIR)` — a sun off the edge of the frame, the same direction for
  every rock. This is `asteroid`.
- `At(sx, sy)` — a star at a screen position, so each rock is lit from wherever the
  star actually is, on the same sunward-plus-viewer-bias basis `solar` lights its
  planets from. This is `solar`.

A new framing is a light source, not a second shader.

## Halves

`Half` splits the ring at the focus. A belt with nothing inside it is one pass
(`All`); a belt around a star is `Far` before the bodies and `Near` after them, so
the rocks pass behind and in front. Combined with `only_big`, that is four passes —
which is exactly four instanced draw calls on the GPU, in the order the CPU plots
them.

## WebGL2

`src/speck.glsl` and `src/rock.glsl` are the two fragment shaders, concatenated
after `noise-core`'s and `dither-core`'s preludes and paired with a vertex shader
that expands one instance record into a quad. The record layouts (`stride 6` and
`stride 16`) are a wire format documented in each shader's header; `cargo test -p
belt-core` pins the strides and checks the instance lists are the very rocks the
CPU walk yields.

Two placements have to be exact, and neither is obvious:

- A speck's quad is `plot_speck`'s own rounded block origin — **not** the rock's
  centre. The dither bias is a function of the pixel, so a quad one px wider would
  quantize at coordinates the CPU never visits and the block would come out a
  different *colour*, not merely a different size.
- A sprite's quad is the padded `sprite_reach` box, because the silhouette warp
  pushes the edge out to ~1.3 radii and a quad cropped to `rad` shaves the lumps
  off.
