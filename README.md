# Tech Reborn — Horizon port

Adds Tech Reborn's first closed energy loop to Horizon: solid fuel generator, copper cable and electric furnace.

## Overview

Tech Reborn is a large industrial tech mod by Team Reborn, spanning machines, energy networks, storage and ore processing.

This repository is a clean-room Horizon port of the first closed energy loop, shipped as one flat `.hmod` package (mod API `0.2`). It carries the blocks, items, models, textures, loot tables and lang from the MIT-licensed upstream jar together with the Rust behaviour.

## Original mod

| | |
|---|---|
| Upstream mod | Tech Reborn 6.2.1 |
| Original authors | Team Reborn (modmuss50, drcrazy and contributors) |
| Port author | AdLf0208 |
| Upstream repository | https://github.com/TechReborn/TechReborn |
| Project page | — |
| Port kind | Clean-room Rust rewrite; carried content comes from the MIT-licensed upstream jar. |

## Features

- **Solid fuel generator** (`techreborn:solid_fuel_generator`) — burns any item with a cooking-fuel value for `burn_time / 4` steps and makes 10 E a step into a 10,000 E buffer (coal: 400 steps, 4,000 E).
- **Copper cable** (`techreborn:copper_cable`) — moves up to 128 E a tick either way through a 512 E buffer, joining its six sides.
- **Electric furnace** (`techreborn:electric_furnace`) — smelts vanilla smelting recipes for their own cooking time at 1 E a tick into a 1,000 E buffer, with three slots and the furnace menu.

### Not yet ported

- Crafting recipes (they need Tech Reborn items outside this slice), generator GUI, battery items, upgrades, wrenching, other machines, storage units, multiblocks, other cables, ores and tools — see `notes.md` and `FINDINGS.md`.

## Install

1. Install the [Horizon launcher](https://github.com/horizon-rust/horizon/releases).
2. Download `techreborn.hmod` from the latest release (or build it below).
3. Add the package to the instance's mods; the launcher checks the manifest pin.

## Compatibility

- Horizon `0b14f8acfd97fa2c750e42795249dcc981178ca4` + horizon-mixins `e59da9094f0c2fdda6c627fe9eff22dec6a906f0`, Minecraft Java 26.3
- Mod API `0.2`; package kind `native-mod`; side `both`
- Package file `techreborn.hmod`; pins are owned by `horizon-mod.toml`.

## Build, test and verification

Validation history is recorded per version in `VALIDATION.md`, `notes.md` and (where present) `RECEIPT.md`; the campaign runs slice acceptance in hosted GitHub Actions and the recorded logs remain the source of truth.

For maintainers inspecting a checkout: `cargo test` runs the pure logic in `src/runtime.rs`; `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, then `cargo horizon-mod build`, `cargo horizon-mod check` and `cargo horizon-mod fits --build <pin>`.

Verification record:
- The ladder, package digest and in-game assertions (including fail-capable counterfactuals where recorded) for each version are in `VALIDATION.md`, `notes.md` and `RECEIPT.md` when present.

## Licensing

**Code licence:** MIT — see [`LICENSE`](LICENSE).

**Assets:** The blocks, items, models, textures, blockstates, loot tables and lang are carried from the MIT-licensed Tech Reborn jar; provenance is in `LICENSE-NOTICE.md`.

**Attribution / source:** Tech Reborn by Team Reborn (modmuss50, drcrazy and contributors). Upstream MIT notices are preserved in `LICENSE`; the Rust is a clean-room rewrite, not a translation of the Java.

**Files:** `LICENSE`, `LICENSE-NOTICE.md`.

## Links and media

- Upstream repository: https://github.com/TechReborn/TechReborn

**Media policy:** No upstream screenshots or ARR images are copied into this repository; link the official gallery instead or use generated visuals with a recorded licence basis.

## Project guide

- `notes.md` — gaps, deliberate deviations and verification record.
- `FINDINGS.md` — upstream numbers and file references.
- `VALIDATION.md` — ladder and in-game evidence per version.
