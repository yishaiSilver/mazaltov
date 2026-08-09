# comet

A comet on an eccentric orbit with an anti-sunward tail, whipping through
perihelion past a [`sun-core`](../sun-core/README.md) star.

```bash
cargo run --release -p comet --bin comet

cargo build -p comet --target wasm32-unknown-unknown --release --no-default-features
cp target/wasm32-unknown-unknown/release/comet.wasm crates/comet/web/comet.wasm
cd crates/comet/web && python3 -m http.server 8000
```

A sibling of [`solar`](../solar/README.md) — the same draggable camera, the same
[`background-core`](../background-core/README.md) sky, the same constant-block
pixel-art scheme. **Follow comet** locks the camera to the head, which is the case
worth watching: the tail always points away from the star, so it swings through a
half-turn as the comet rounds perihelion and is longest and brightest there.

No `planet-core` dependency. The Kepler solve and the head — two anti-sunward
plumes, a coma and a nucleus, all of them the same soft additive disc — live in
[`comet-core`](../comet-core/README.md), shared verbatim with the comets
[`solar`](../solar/README.md) puts on eccentric orbits inside a whole system. What
this crate adds is the *framing*: one star at the focus filling the picture, a quiet
two-layer sky, and a camera that can follow a head through perihelion.
