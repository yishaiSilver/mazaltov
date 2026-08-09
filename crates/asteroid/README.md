# asteroid

A drifting, perspective-squashed asteroid belt.

```bash
cargo run --release -p asteroid --bin asteroid

cargo build -p asteroid --target wasm32-unknown-unknown --release --no-default-features
cp target/wasm32-unknown-unknown/release/asteroid.wasm crates/asteroid/web/asteroid.wasm
cd crates/asteroid/web && python3 -m http.server 8000
```

A sibling of [`solar`](../solar/README.md) — same draggable camera, same
[`background-core`](../background-core/README.md) sky, same constant-block
pixel-art scheme. Live `belt_set_view` sliders: rock count, spacing, rock size,
star density, and a centre-marker toggle.

Rocks are not tiles. A distant one is a single depth-shaded speck and a near one is
a small procedural sprite, both plotted straight into the frame — so a belt's cost
tracks how many rocks land on screen, not how wide it is.

That renderer, and the seeded annulus scatter behind it, live in
[`belt-core`](../belt-core/README.md), shared verbatim with the belt
[`solar`](../solar/README.md) hangs between two planetary orbits. What this crate
adds is the *framing*: an empty focus with a faint marker on it, a quiet two-layer
sky, and a sun that is off the edge of the picture rather than in the middle of it
(`FIXED_SUN_DIR`). It also asks for a generous 5.5% of resolvable sprites, because
at this camera distance they read as texture rather than as clutter.
