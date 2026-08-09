# mazalot

<p align="center">
  <img src="docs/solar.gif" width="480" alt="A procedurally generated solar system: four worlds orbiting a blue-white star on dotted elliptical paths, with an asteroid belt and two comets, against a parallax starfield.">
</p>
<p align="center">
  <em>One seed, randomly generated. <a href="crates/solar/README.md">solar</a></em>
</p>

Procedural, seed-driven pixel-art sprite generators in Rust — **zero art assets**.
Every planet, star, comet, asteroid field and creature is math evaluated per pixel,
so a seed always rebuilds the identical image. Each generator compiles twice from
one source: a native GIF/PNG bin, and a ~56 KB raw-C-ABI WebAssembly module driving
a browser demo.

## The crates

Each has its own README with the detail.

**Demos** — what you can run:

| Crate | |
|---|---|
| [`planet`](crates/planet/README.md) | One planet filling the frame: 26 types, a full slider panel, an ablation lab and a worker pool. |
| [`star`](crates/star/README.md) | One star filling the frame: granulation, sunspots, prominences, corona, 8 spectral types. |
| [`solar`](crates/solar/README.md) | A draggable, zoomable solar system — a star, worlds in eccentric orbit, an asteroid belt and comets, on the CPU or the GPU. |
| [`moon`](crates/moon/README.md) | A world with moons orbiting it, depth-sorted so they pass in front of and behind. |
| [`comet`](crates/comet/README.md) | A comet on an eccentric orbit, its anti-sunward tail swinging through perihelion. |
| [`asteroid`](crates/asteroid/README.md) | A drifting, perspective-squashed asteroid belt. |
| [`character`](crates/character/README.md) | A paper-doll character compositor (native only). |
| [`bird`](crates/bird/README.md) | A disjoint creature generator: hybrid aliens and naturalistic earth birds. |

**Libraries** — the shared machinery, no third-party dependencies:

| Crate | |
|---|---|
| [`noise-core`](crates/noise-core/README.md) | 3D value-noise, fBm, domain warp, Worley and colour math — four-lane on wasm `simd128`, and the bottom of everything. |
| [`dither-core`](crates/dither-core/README.md) | Bayer ordered dither and level quantization: the pixel-art output stage. |
| [`scene-core`](crates/scene-core/README.md) | The compositor kit — draggable `Camera`, seeded `Rng`, `Tile` + `blit`, and the clip that doubles as the visibility test. |
| [`background-core`](crates/background-core/README.md) | **The** backdrop: dithered ground, seeded nebula, parallax star layers, and the cache a pan scrolls instead of rebuilding. |
| [`planet-core`](crates/planet-core/README.md) | **The** planet renderer: 26-type table, sphere shader, weather, rings, moons, and the GLSL port of all of it. |
| [`sun-core`](crates/sun-core/README.md) | The compact star tile — granulation plus a corona that is tabulated rather than shaded. |
| [`belt-core`](crates/belt-core/README.md) | **The** asteroid renderer: a seeded annulus with Kirkwood gaps, depth-lit specks and lumpy Lambert-lit sprites. |
| [`comet-core`](crates/comet-core/README.md) | **The** comet: a Keplerian orbit, and a head built entirely out of one soft additive disc. |
| [`wasm-abi`](crates/wasm-abi/README.md) | `alloc`/`dealloc` and opaque-handle macros for the raw C ABI. No wasm-bindgen. |
| [`render-io`](crates/render-io/README.md) | The only crate that touches `image`: GIF/poster helpers and the parallel GIF encoder. |

## Architecture

Every **demo crate** has the same three faces:

```
crates/<name>/src/lib.rs    pure render math (rlib for the bins, cdylib for wasm)
crates/<name>/src/wasm.rs   thin C-ABI wrapper, #[cfg(target_arch = "wasm32")]
crates/<name>/src/bin/*.rs  native generators, behind the `native` feature
crates/<name>/web/          the browser demo (index.html + a committed .wasm)
```

The library layer is 10 crates / ~3,900 lines and stacks in one direction only:

```
                          render-io ──── image, gif, rayon (the only third-party deps)
                          wasm-abi  ──── (nothing)

noise-core ──┬── dither-core ──┬── background-core ── solar, moon, comet, asteroid
             │                 │
             └── scene-core ───┼── planet-core ────── planet, solar, moon
                               │
                               ├── sun-core ───────── solar, comet
                               │
                               ├── belt-core ──────── asteroid, solar
                               │
                               └── comet-core ─────── comet, solar
```

● declared in that crate's `Cargo.toml` · ○ transitive · `render-io` is always
behind the `native` feature, so the wasm build never sees it.

Lines below are non-blank, non-comment Rust under each crate's `src/` — the code,
not the (dense) commentary or the GLSL beside it.

| library crate      | lines | planet | star | solar | moon | comet | asteroid |
|--------------------|------:|:------:|:----:|:-----:|:----:|:-----:|:--------:|
| `noise-core`       |   446 |   ○    |  ●   |   ●   |  ●   |   ●   |    ●     |
| `dither-core`      |    18 |   ○    |  ●   |   ○   |  ●   |   ●   |    ●     |
| `scene-core`       |   301 |   ○    |  ·   |   ●   |  ●   |   ●   |    ●     |
| `background-core`  |   580 |   ·    |  ·   |   ●   |  ●   |   ●   |    ●     |
| `planet-core`      |  1071 |   ●    |  ·   |   ●   |  ●   |   ·   |    ·     |
| `sun-core`         |   399 |   ·    |  ·   |   ●   |  ·   |   ●   |    ·     |
| `belt-core`        |   544 |   ·    |  ·   |   ●   |  ·   |   ·   |    ●     |
| `comet-core`       |   373 |   ·    |  ·   |   ●   |  ·   |   ●   |    ·     |
| `wasm-abi`         |    52 |   ●    |  ●   |   ●   |  ●   |   ●   |    ●     |
| `render-io`        |   148 |   ●    |  ●   |   ●   |  ●   |   ●   |    ●     |
| **`lib.rs`**       |       |  **3** | 369  |  722  | 344  |  153  |   119    |
| **`wasm.rs`**      |       |  147   |  34  |  297  |  50  |   49  |    41    |

Three rules hold the shape:

- **One renderer per thing.** `planet-core` is the only planet shader,
  `background-core` the only sky, `belt-core` the only rock, `comet-core` the only
  tail. A new framing goes into the core crate — `solar`'s belt is lit from a star
  instead of an off-screen sun, and that is a `RockLight`, not a second shader. A
  "simpler" copy in a new crate has been removed once already.
- **Demo crates never depend on each other.** They are cdylibs whose `#[no_mangle]`
  exports collide at link time in the wasm build. Share through an rlib — which is
  why `planet` is 18 lines over `planet-core`.
- **Library crates stay third-party-free.** The wasm build is
  `--no-default-features`, so anything reachable from `lib.rs` without the `native`
  feature ships in the module. `image` and `rand` live behind `render-io`.

## Running it

**Native — GIFs and PNGs into `out/`:**

```bash
cargo run --release -p planet    --bin planet
cargo run --release -p star      --bin sun        # note: the bin is `sun`
cargo run --release -p solar     --bin solar
cargo run --release -p moon      --bin moon
cargo run --release -p comet     --bin comet
cargo run --release -p asteroid  --bin asteroid
cargo run --release -p character --bin character
cargo run --release -p bird      --bin alien      # the disjoint half
cargo run --release -p bird      --bin bird
```

**Web — any demo.** Build the cdylib, drop it beside its page, serve:

```bash
c=solar    # or planet, star, moon, comet, asteroid, bird
cargo build -p $c --target wasm32-unknown-unknown --release --no-default-features
cp target/wasm32-unknown-unknown/release/$c.wasm crates/$c/web/$c.wasm
cd crates/$c/web && python3 -m http.server 8000   # http://localhost:8000/
```

Needs `rustup target add wasm32-unknown-unknown`. `--no-default-features` drops the
native-only `image`/`rand`. **Run wasm builds from the repo root** — `simd128` comes
from `.cargo/config.toml`, cargo reads it from the working directory, and without it
the noise kernels are slower than the scalar code they replaced.

`scripts/make-artifact.sh solar` bundles a demo into one self-contained HTML with
the wasm inlined as base64 — no server needed, hostable anywhere. See
[docs/artifacts.md](docs/artifacts.md).

## Rendering on the GPU

`planet` and `solar` default to **WebGL2**, falling back to the wasm CPU renderer
when it is missing. Seven `.glsl` files are the sanctioned second implementation:
`noise-core`'s prelude and `dither-core`'s, plus `planet-core`'s,
`background-core`'s and `sun-core`'s bodies and `belt-core`'s two and
`comet-core`'s one.

The port is cheap because the noise is **integer math** — `hash3` and `value_noise`
are wrapping multiplies, xors and shifts, with nothing a driver may round its own
way, so they transliterate into GLSL ES 3.00 exactly. Only the shading is
rewritten. Tables stay in Rust: `gl_uniforms()` ships `TYPES`, `SUNS` and
`STAR_LAYERS` as one flat float array, so a new planet type is still one row and
the GPU picks it up.

Going to the GPU was not about dividing the frame faster. The backdrop is
full-screen serial work, and a camera following a planet invalidates its cache
every frame — an Amdahl term no worker pool removes. Moving the whole frame deletes
that term instead, and nothing is read back at all.

Three things carried over, all explained in the crate pages:
[a scene is a draw list, not pixels](crates/solar/README.md#on-the-gpu),
[scatter, don't gather](crates/background-core/README.md#scatter-dont-gather) — the
first backdrop shader tested 27 cells per pixel for its stars and cost 4× what
point sprites do — and, for a population that is neither one fullscreen pass nor a
handful of quads, [instancing](crates/belt-core/README.md#webgl2): a belt's
hundreds of rocks and a comet's hundreds of discs come up from Rust as instance
records, so a whole belt is four draw calls.

**The GPU is checkable here, not measurable.** This container has no `/dev/dri`, so
the only WebGL2 available is ANGLE over SwiftShader — a software rasterizer. It
proves the shader is right and says nothing about throughput.

## Verifying a change

There are no unit tests for the rendering itself — **the generated images are the
test.**

```bash
cargo build --release --workspace
for c in planet solar moon comet asteroid bird character; do
  cargo run -q --release -p "$c" --bin "$c"
done
cargo run -q --release -p star --bin sun     # the bin is `sun`, not `star`
cargo run -q --release -p bird --bin alien   # bird has two bins; this one is easy to miss
(cd out && sha256sum *) | sort > /tmp/after.sha256
```

`out/` is gitignored and holds 74 files. Hash it **before** you touch anything,
again after, and diff. A refactor meant to be behaviour-preserving should come out
byte-identical; if something changed, you must be able to name which crate and why.

Then, as applicable:

- **`cargo test --workspace`** — roster tests and the GLSL wire-format checks. Fast;
  run it.
- **`node scripts/verify-gl.mjs --demo all`** — the GL path's equivalent of `out/`.
  It renders both paths in headless Chromium and diffs per pixel. Needs
  `npm i -g playwright`, and **nothing runs it for you** — no CI. Read the right
  column: pixels differing by *more than one quantization level* are the signal
  (0.00% today); one-level differences are ANGLE rounding a `sin` differently across
  a `quant` threshold. Its pass gate is a *rate* (0.5%), so read the warning when
  the rate is non-zero.
- **The wasm export set**, which is the contract with the JS and breaks a demo
  silently — see [wasm-abi](crates/wasm-abi/README.md#checking-the-export-set).
- **The wasm render path**, whenever you touch `noise-core`: `out/` only covers
  native. Instantiate the module in node with `{}`, call `alloc`/`render`/`dealloc`,
  hash the pixels.

The committed `crates/*/web/*.wasm` files go stale easily. Change a crate's render
path, rebuild and copy the wasm over.

## Gotchas

- **Float codegen is load-bearing.** Moving code between crates changes LTO and FMA
  contraction, which shifts pixels by a few /255 across dither thresholds — not a
  logic bug, but it *will* break byte-identity. Quantify the delta before deciding
  it is fine.
- **...and you do not have to *move* code to trigger it.** `gl_uniforms` computes no
  pixels, but merely existing in `planet-core` as another caller of `Lod::oct` and
  friends re-priced their inlining and moved `out/moon_*.png` by up to 4/255 across
  5% of its pixels — while five other crates stayed byte-identical, which is what
  makes it easy to miss. `mod gl` is therefore gated behind the `gl` feature (plus
  `test`), so the native generators never compile it.
- **Octave counts are derived from on-screen size** (`planet_core::Lod`), so the same
  planet at a different radius is legitimately different pixels. What must stay
  stable is a body at a *fixed* radius.
- **Benchmark with a control.** Timings on this machine swing ±60% between runs.
  Build the baseline in a throwaway `git worktree`, interleave the two binaries in
  one loop, and use an untouched pass as the control. Watch that the worktree build
  really has `simd128`.
- **Headless virtual time starves workers**, so a pooled CPU path reads as a blank
  canvas under `chromium --headless --virtual-time-budget`. Set the pool to 0 first.
- `cargo build --workspace` warns about a `bench` output-filename collision between
  `planet` and `solar`. Pre-existing; ignore it.
