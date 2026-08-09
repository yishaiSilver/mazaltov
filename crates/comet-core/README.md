# comet-core

**The** comet: a Keplerian orbit and the glowing head that streams off it. Used by
[`comet`](../comet/README.md) for a lone visitor filling the frame and by
[`solar`](../solar/README.md) for the ones cutting across a whole system.

## The orbit is solved, not faked

`Comet::state` solves Kepler's equation `M = E − e·sin E` by a few Newton steps
every frame. The mean anomaly `M` advances perfectly uniformly with time; `E`, and
so the real position, does not — which is precisely why the comet **speeds up
through perihelion** and crawls at aphelion. Kepler's 2nd law falls out for free
rather than being approximated with a sine.

`Comet::path_point` is the same ellipse sampled by *geometry* instead of by time,
which is what a dashed orbit path wants: uniform in `E` draws the curve, uniform in
`t` would bunch the dashes wherever the comet dawdles.

## The head is one primitive, several hundred times

Two anti-sunward plumes, a coma and a nucleus sound like four things to shade. They
are all the same thing: a soft, additive, Bayer-dithered disc.

- the **ion tail** — straight, narrow, cold blue, longest — marches radially away
  from the star;
- the **dust tail** — shorter, wider, warmer — bends toward the trailing direction
  by `curve · s²`, so it lags along the orbit;
- both lengthen and brighten with `activity`, a single `~1/dist` number that is the
  entire "busier near the star" behaviour;
- then the coma and the nucleus, over the head.

`visit_splats` is the one walk that decides where every disc goes. `draw_comet`
splats what it yields; `gl_splat_instances` packs the identical list into GPU
instance records. Nothing about a comet is evaluated per pixel by the scene — the
cost is a *bounded* number of small discs (`MAX_SPLATS_PER_COMET`), which is why a
comet is cheap enough to redraw every frame with no cache at all.

## Two framings

`draw_comet` takes `spacing` and `tail`, both 1.0 for the `comet` demo:

- **`spacing`** scales the orbit without touching `dist`, so `solar`'s layout knob
  moves the comet on screen while the activity curve still tracks its *true*
  distance from the star.
- **`tail`** scales both plumes' length; at 0 they fall under the minimum length
  and the head is coma and nucleus alone.

## WebGL2

`src/splat.glsl` is the fragment shader for one disc, paired with a vertex shader
that expands a `stride 6` instance record `(cx, cy, rad, r, g, b)` into a quad.

The arithmetic of the blend is the part that has to be got right. `add_px`
**truncates its addend to a whole 255th before adding**, where a float framebuffer
blend would add first and round afterwards. Half a 255th of drift per disc is
nothing; two hundred discs deep into a bright plume it is visible banding. So the
shader emits `toByte(...)` and an `ONE, ONE` blend lands on precisely the byte the
CPU computes.

The other shared constant is `DOT_RADIUS` (0.6). Below it a disc covers no pixel
centre at all, so the CPU stops integrating and writes one full-strength pixel; the
vertex shader collapses the quad to that same pixel and the fragment shader takes
the matching branch. Get it wrong and the faint tips of every tail vanish on one
renderer only.
