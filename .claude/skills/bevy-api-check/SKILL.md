---
name: bevy-api-check
description: Look up Bevy / lightyear / avian APIs in the exact pinned crate sources before using them. Bevy breaks APIs every release and memory of older versions is unreliable. Use before writing or changing any engine-facing code.
---
# bevy-api-check

Pinned versions: see `[workspace.dependencies]` in `Cargo.toml` (Bevy =0.20.1, lightyear =0.31.0, avian3d =0.8.0 at M0).

## Steps
1. `cargo fetch` (sources land in `~/.cargo/registry/src/index.crates.io-*/`).
2. Find the item in the pinned source, e.g.
   `rg -n "pub fn run_loop" ~/.cargo/registry/src/*/bevy_app-0.20.1/src/` or
   `rg -n "pub struct MinimalPlugins" ~/.cargo/registry/src/*/bevy_internal-0.20.1/src/`.
   Feature flags: `sed -n '/^\[features\]/,$p' ~/.cargo/registry/src/*/bevy-0.20.1/Cargo.toml`.
3. Prefer an official example from the same tag (e.g. Bevy `v0.20.1` `examples/`) over blog posts or memory:
   `gh api "repos/bevyengine/bevy/contents/examples/<path>?ref=v0.20.1" --jq .content | base64 -d`.
4. Or build local docs: `cargo doc -p bevy --no-deps --open`.
5. Note renamed concepts you hit (e.g. Bevy 0.17+ `Message`/`MessageReader`/`MessageWriter` for buffered events).

## Output
In the PR's Plan section: "APIs checked: <item> — <file path:line> (crate@version)". If the API you remembered doesn't
exist in the pinned version, say so and use what the source shows.
