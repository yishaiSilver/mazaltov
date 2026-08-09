# solar

![Four worlds orbiting a blue-white star on dotted elliptical paths, with an asteroid belt and two comets, against a parallax starfield.](../../docs/solar.gif)

A draggable, zoomable **solar system**: a central star with worlds in eccentric
orbit, an asteroid belt in the gap between two of them, and comets cutting across
the lot — against a parallax starfield, rendered into an arbitrary viewport. Same
seed, same system, forever.

```bash
cargo run --release -p solar --bin solar    # orbit + pan GIFs, posters, into out/
cargo run --release -p solar --bin bench    # frame decomposition

cargo build -p solar --target wasm32-unknown-unknown --release --no-default-features
cp target/wasm32-unknown-unknown/release/solar.wasm crates/solar/web/solar.wasm
cd crates/solar/web && python3 -m http.server 8000
```

Drag to pan · scroll / pinch to zoom · tap a planet to follow it.

## What is actually new here

The worlds in orbit are **literally the `planet` demo's worlds** — same archetype
table, same shader — asked for in [`planet-core`](../planet-core/README.md)'s
*sprite* framing: a transparent tile, sized to its disc and lit from an arbitrary
direction. The star is [`sun-core`](../sun-core/README.md)'s tile and the sky is
[`background-core`](../background-core/README.md). So the new work is the layer on
top:

- **Orbital layout** — from a seed: a star (1 of 5 archetypes), then 4–8 planets
  placed outward in bands, so rocky and lava worlds fall near the star and gas and
  ice giants far out. Speeds are Keplerian-ish — inner planets sweep faster.
- **Eccentric orbits** — each planet travels a Kepler ellipse with the star at a
  focus, solved from the mean anomaly, so worlds speed up at perihelion. The
  **Eccentricity** slider scales the whole system from circular (0) through as
  generated (1) to exaggerated (2).
- **Sun-lit phases** — each planet is lit from the star's *screen* direction, so
  worlds show crescent → gibbous phases depending on where they are in orbit.
- **Depth sorting** — planets are drawn back-to-front by orbital depth, so one on
  the far side is occluded by the sun and one on the near side passes in front.
- **Click to follow** — click a planet and the camera locks on and tracks it around
  its orbit; drag anywhere to release.
- **An asteroid belt**, from [`belt-core`](../belt-core/README.md) — the very rocks
  the `asteroid` demo scatters, lit from the star at the centre instead of a sun
  off the edge of the frame.
- **Comets**, from [`comet-core`](../comet-core/README.md) — the same Kepler solve
  and the same anti-sunward plumes the `comet` demo streams.

Each frame: paint the background, dot in each orbit path, plot the far half of the
belt, render every body to a small RGBA tile and alpha-blend it in depth-sorted,
plot the near half of the belt over them, then stream the comets additively on top.

### The belt gets its own lane

The first version of the belt looked for the widest gap the planets happened to
leave and dropped the rocks in it. That fails far more often than it looks like it
should: consecutive orbits are only 58–96 world units apart *before* the next
world's own radius is subtracted, so a four-planet system usually has no gap a ring
can sit in at all, and the belt kept falling back to a lap outside the whole system
where half of it is off-frame. Generation now **reserves** the lane before placing
anything and marches the outer worlds out past it, so every system has a real belt
between two real planets. `the_belt_clears_the_worlds_that_bound_it` pins it across
40 seeds.

Rock size is derived, not constant. A system's fit zoom varies about 2.6× with how
many worlds it has, and the two ends of `belt-core`'s size range pull opposite ways:
the multiplier that made a four-planet belt read as rubble put an eight-planet one
entirely under the quarter-pixel cull, and the one that rescued the eight-planet
belt made the four-planet sprites look like moons. Fit zoom goes as `1 / extent`, so
`default_rock_size` scales *with* extent and every belt lands on the same handful of
pixels whatever it is orbiting. The **Rock size** slider is a multiplier on that,
not an absolute — which is why the ABI hands it out (`belt_rock_size`) rather than
letting the UI hardcode a number.

A comet clears the corona by **rounding its orbit off**, not by growing it. Pushing
`a` outward is the obvious fix and the wrong one: it buys perihelion clearance by
sending aphelion out of frame, and a comet nobody ever sees is worse than a
slightly rounder one.

### Two halves, not one sort

Rocks are hundreds of bodies where planets are a handful, so interleaving them into
the depth-sorted body list would mean hundreds of draw calls on the GPU. The belt is
split at the focus instead — far half before the bodies, near half after — which is
two passes there and two here. What it costs is exactness where a planet crosses the
belt: a near-side rock is drawn over a planet that is nominally nearer still. Both
renderers make the same simplification in the same order, which is what keeps them
comparable pixel for pixel.

**Add a world** = a row in `ROSTER` (`src/lib.rs`) naming a `planet-core` type and
the orbital band it belongs in — the archetype itself is defined once, over in
`planet-core`. **Add a star** = a row in `SUNS`, same file. Both refer to types **by
string**, and a typo silently falls back to type 0, so this crate's tests exist to
catch exactly that. Keep them passing.

## Controls

Zoom reveals detail rather than magnifying fixed pixels: the render buffer is sized
so a rendered pixel is a constant on-screen block at every zoom, while bodies render
at a resolution that grows as you zoom in. A **Controls** dock exposes manual
overrides:

- **Layout** — planet count, planet spacing, planet size, sun size, orbit thickness
  (dashed-path line weight), eccentricity.
- **Motion** — orbit speed, and separate **planet** and **star rotation** speeds
  (three independent clocks; each accumulates, so changing a speed never jumps).
- **Pixelation** — scene / planet / sun pixel size, plus per-body **detail caps**
  (planets and sun separately): the lower bound of pixelation — how far you can
  zoom before a body stops resolving finer and just enlarges its blocks. Lower caps
  also keep zoomed-in views cheap.
- **Debris** — belt rocks (a live thinning, 0–100% of the ring), rock size (a
  multiplier on this system's derived default), and comet tails (0 leaves coma and
  nucleus alone).
- **Background** — star density (constant across zoom) and star parallax
  (scroll-rate multiplier: 0 pins the stars on pan, higher makes them feel closer).

Sizes, spacing, pixelation and detail caps are live view params applied with
`system_set_view` and no regeneration; only seed and planet count rebuild the
system. Works on touch. `node crates/solar/web/verify.mjs` renders the system
headlessly as a build check.

## The performance readout

Top-right, click to collapse, **P** to hide. Shows smoothed **FPS**, the **render
time**, the whole-frame time, that render as a **percent of a 60 fps budget** (with
a green→amber→red bar), the current render resolution, and whether the **backdrop
was cached or redrawn** this frame — so you can watch it flip to "cached ✓" the
instant you stop dragging.

Under WebGL2 it adds the adapter name, draw counts, and where the browser allows it
the real GPU time per frame:

```
36 fps · 1.1 ms render
submit 1.1 ms (GPU runs async)
backdrop: no cache needed
GPU Apple M2 · gpu 2.31 ms · 14% of a 60 fps slot
draw 5 bodies · 453 rocks · 87 discs · 2410 stars
```

Three things there are deliberate:

- `render` is relabelled **submit**, because the draw calls return long before the
  GPU has finished them — timing them and calling it CPU load would flatter the
  path.
- GPU time comes from `EXT_disjoint_timer_query_webgl2`, read a few frames late so
  asking never stalls the pipeline. Chrome exposes it, Firefox removed it, Safari
  never shipped it, so its absence is normal and the HUD says so. It is
  sanity-checked against the frame interval before it is believed — a frame cannot
  spend more GPU time than the wall clock between frames, and SwiftShader here
  reports ~750 ms against 50 ms frames. That matters beyond the display, because
  auto-detail paces off the number.
- A **software rasterizer is called out in amber.** `gl.RENDERER` is masked to
  something generic by every modern browser, so the real name needs
  `WEBGL_debug_renderer_info` — and a browser that has quietly fallen back to
  SwiftShader or llvmpipe is running this path with none of its advantages, which
  is the single most useful thing the HUD can tell you when the GPU renderer is
  somehow *slower* than the CPU one.

There is no WebGL API for GPU *utilization* or VRAM — browsers do not expose
either. GPU milliseconds against the vsync slot is the honest version of the same
question.

## Profiling

`cargo run -p solar --release --bin bench` decomposes a frame by rendering the same
scene under controlled scenarios: bodies culled off-screen (background only),
density 0 (no stars), zoomed past the nebula fade (base fill only). At 1000×640,
seed 7 (4 planets), native, before and after the caching:

| scenario | before | after |
|---|---|---|
| fit view, panning (drag) | ~17 ms · 58 fps | **~4 ms · 240 fps** |
| fit view, still camera | ~17 ms · 58 fps | **~2.6 ms · 385 fps** |
| zoomed onto the sun | ~39 ms · 26 fps | **~8 ms · 125 fps** |
| zoomed onto a planet | ~35 ms · 29 fps | ~34 ms · 30 fps |

The background half of that is `BackdropCache`
([background-core](../background-core/README.md)); `render_system_cached` is this
crate's layer on top, which also caches the orbit paths, so a still camera makes the
whole backdrop one `memcpy`. The star half is `SunCache`
([sun-core](../sun-core/README.md)); the zoomed-in planet is
[planet-core](../planet-core/README.md#zoomed-in).

**Timing a scene means putting the body on screen.** Two ways to get this wrong,
both of which produce a confident number: a camera parked where a planet started
drifts off it within a few frames and then you are timing the backdrop (this bench
once printed 0.28 ms for a scenario whose real cost is 40 ms), and a camera that
jumps far each frame re-bakes the nebula and buries the body under it. Use
`ms_follow` as the template.

## On the GPU

`solar` renders in six passes — one fullscreen triangle for the backdrop, the
dashed orbit paths and the stars as point sprites, the far half of the belt as
instanced quads, one quad per body back-to-front with alpha blending (which *is*
the painter's algorithm `blit` was implementing by hand), the near half of the
belt, then every comet's discs additively.

**A GPU scene is a draw list, not pixels.** `gl_bodies()` emits one record per body
— the destination rect from `dest_rect`, then that shader's uniform block — sorted
back-to-front, and every number in it comes from the same expressions `draw_bodies`
uses (`Planet::at`, `to_screen`, the detail caps, the sunward light).

**Debris is instanced, because it is neither shape.** A belt is hundreds of rocks
and a comet is hundreds of soft discs: point sprites cannot carry a rock's
silhouette, and a quad per body would be hundreds of draw calls. `gl_belt_specks` /
`gl_belt_rocks` / `gl_comet_splats` pack one *instance record* per body out of the
same `belt-core` and `comet-core` walks the CPU plots from, so a whole belt is four
draws and a whole comet system is one. The quad corners come from `gl_VertexID` and
every attribute has divisor 1 — there is no per-vertex data at all.

Everything the CPU path had to cache is simply absent:

| CPU | GPU |
|---|---|
| `BackdropCache` — a scrolling sprite memmoved on a pan | one triangle; a camera that follows a body costs the same as a still one |
| `SunCache` + a quantized boil clock | no bake, so `t_sun` passes straight through and the convection stops stepping |
| `visible_tile_rect`, hand-arranging which tile pixels get shaded | the rasterizer clips the quad |
| ~32 MB/frame of copies: band slices, worker transfers, `putImageData` | nothing is read back |

Do not port those caches back without a measurement — dropping them is most of the
win.

The per-body pixelation knobs still work, exactly: the fragment shader maps its
destination pixel back through the *same* expression `blit` uses, so a body is
blocky in the places `planet_pixel` and the detail cap make it blocky, with no
second render target. Change one, change both.

```bash
node scripts/verify-gl.mjs --demo solar --size 240
```

diffs whole scenes at three zooms (fit, mid, zoomed onto a body) and lands at
**0.00%** of pixels differing by more than a quantization level — belt and comets
included. Its raw disagreement rate is 17–30% and that is the nebula, not the
bodies — see
[background-core](../background-core/README.md#scatter-dont-gather).

**Known divergence: the orbit dots.** `paint_orbit` adds to a *ceiling* (26→90,
30→96, 40→120), so a dot crossing a bright star DARKENS it; the GPU's
`blendFunc(ONE, ONE)` saturates at 255 instead. 62–1025 px/frame hit that ceiling at
seeds 7 and 21 — real, ~0.04% of pixels, under `verify-gl`'s rate gate. Unfixed.
Reproduce by counting pixels at exactly `(90, 96, 120)`.

Adding the comets gave that ceiling a few hundred more dots a frame to hit, and it
is the *only* thing the harness now reports past a quantization level: at the fit
zoom one pixel comes out `(90, 96, 120)` on the CPU against `(156, 163, 189)` on the
GPU. Every rock and every comet disc is exact.

## Hand-synced name arrays

The C ABI cannot return strings, so `ROSTER` is mirrored in `web/index.html`,
`web/verify.mjs` **and** `scripts/verify-gl.mjs`. Nothing checks the lengths agree.
Reorder the roster and `grep` for the array by name.
