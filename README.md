# JI Dig

Walk through the desert, follow the broken pottery, and dig up finds from
Ancient Israel. Live at <https://ji-devs.github.io/ji-dig/>.

Written in Rust on [awsm-renderer](https://github.com/awsm-fun/awsm-renderer).
It needs a browser with WebGPU.

## Run it

You need Rust and [Trunk](https://trunkrs.dev).

```sh
trunk serve --release       # http://127.0.0.1:9010/
cargo test
```

Add `?lite` or `?full` to the address to pick the graphics level, and
`?reset` to forget stored settings.

Pushing to `main` deploys to GitHub Pages.

## How it works

- `page.rs` runs on the page: input, HUD, settings, and automatic resolution
  (from awsm-renderer-kit). `game.rs` runs in a worker: the game and renderer.
- `sand.rs` and `shaders/sim.wgsl` simulate the sand on the GPU in 2 cm cells,
  9.6 m around the player. Loose sand slides until it rests at about 32 degrees;
  packed sand stands steeper. The latest 41 m around the player are remembered.
- `tools.rs` moves the tools: a stroke cuts the sand, carries it and pours it.
  `grains.rs` are the flying grains; some carry the dug sand and add it to the
  ground where they land. `dust.rs` draws the dust.
- `shaders/prop_material.wgsl` shades wood, steel and loose sand;
  `shaders/sky_material.wgsl` draws the moving clouds, whose shadows cross the
  sand (`atmosphere.wgsl`). `birds.rs` are the storks.
- `audio.rs` makes all sounds from filtered noise, so there are no sound files.
- `terrain.rs`, `shaders/bake.wgsl` and `shaders/terrain_vertex.wgsl` draw the
  ground as nested rings, finest near the player.
- `dunes.rs` and `shaders/dunes.wgsl` are the same landscape for CPU and GPU:
  change them together.
- `artifacts.rs` holds the finds and their texts.
