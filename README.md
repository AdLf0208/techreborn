# Tech Reborn for Horizon

A [Horizon](https://github.com/horizon-rust/horizon) native port of
[Tech Reborn](https://github.com/TechReborn/TechReborn) 6.2.1 (MIT), for
Minecraft Java 26.3. One package (`techreborn.hmod`, mod API 0.2) carries the
blocks, items, models, textures, loot tables and lang **and** the Rust behaviour.

## What it does

The smallest closed energy loop of the mod, and its first processing machines:

- **Solid fuel generator** (`techreborn:solid_fuel_generator`) — burns any item
  with a `minecraft:cooking_fuel` component for `burn_time / 4` steps and makes
  **10 E** a step into a 10,000 E buffer (coal: 400 steps, 4,000 E).
- **Copper cable** (`techreborn:copper_cable`) — moves up to **128 E** a tick
  either way through a 512 E buffer, joining its six sides; adjacent cables
  form one network that pools its energy and splits it evenly, as upstream
  does.
- **Electric furnace** (`techreborn:electric_furnace`) — smelts vanilla smelting
  recipes for their own cooking time at **1 E** a tick (one raw iron: 200 ticks,
  200 E) into a 1,000 E buffer, with three slots and its own menu.
- **Grinder** (`techreborn:grinder`) — the first processing machine with its
  **own recipe type** (`techreborn:grinder`): the jar's grinder recipes are
  decoded through the registered type and matched in the port (an item, a
  `#tag` or a list of them, resolved by the game's own ingredient test), spending
  the recipe's `power` EU a tick into a 1,000 E buffer. One coal becomes one
  coal dust in 230 ticks at 2 E a tick; an iron ore becomes two raw iron in 270.
  Its menu carries the input, output and battery slots plus the four upgrade
  slots, and two overclockers halve the cook total while tripling the energy a
  tick.
- **Cable cover and wrench** (`techreborn:wood_plate`, `techreborn:wrench`) — a
  wooden plate covers a bare copper cable (`covered=true`, one plate in
  survival); a covered cable is a full block that never shocks; the wrench
  strips the cover off and drops the wooden plate back.
- **Waterlogged cable** — a cable placed into water holds it
  (`waterlogged=true`) and gives it back when broken; placed on dry ground it
  stays dry (`false`).
- **Machine GUIs** (`techreborn:solid_fuel_generator`,
  `techreborn:electric_furnace` and `techreborn:grinder` menus) —
  right-clicking a machine opens its own menu with the carried Tech Reborn
  panel, slot frames and energy bar; the generator adds its burn flame and the
  furnace and grinder their progress arrow and cook data. A coal clicked into
  the generator's fuel slot starts the burn; a raw iron clicked into the
  furnace's input cooks with energy.
- **Redstone-config tab** — the tab at the screen's left edge opens a panel with
  one row per machine element (item I/O, power I/O); pressing a row's state bar
  cycles `IGNORED` → `ENABLED_ON` → `ENABLED_OFF` and the machine's tick obeys it
  (the same `redstoneConfig` NBT `/techreborn redstone` writes).
- **Slot-configuration tab** — the second tab opens the machine's slot panel; a
  slot button selects a slot and the Auto Input / Auto Output bars toggle its
  saved lock (`slotConfig.slot_<i>.input|output`, upstream's keys). A locked
  input slot refuses automation inserts through the container capability
  (`can_place_item`), so a hopper or `/loot insert` moves nothing until the
  toggle is pressed back. The per-side IO map and extract gating are not
  carried (the pin's container face lists are static).
- **Upgrade handler** — every machine menu carries upstream's four upgrade
  slots behind the upgrades panel; `techreborn:overclocker_upgrade` is carried
  and adds 0.25 speed (capped at 0.99) and multiplies the energy a tick costs by
  1.75, exactly as `IUpgradeHandler` does. Two overclockers halve a raw iron's
  cook to 100 ticks at 3 E a tick; `/techreborn info` reads the multipliers out.
  An upgrade slot takes only upgrade items (`menu_slot_rules`), and the tab
  strip sits below the panel as upstream's `GuiBase` places it. The generator
  reads no multiplier in its burn tick (upstream doesn't either), so its
  overclocker slots change nothing but the readback.

## What it does not do (yet)

The energy-storage and transformer upgrades are `blocked`: the pin declares a
block's energy buffer once (`ModEnergyBuffer`, a fixed capacity and rate), so a
machine cannot grow its capacity or input rate from an item
(`blocked(no-dynamic-energy-capacity)`). The superconductor (AESU) and muffler
(sounds) upgrades need machine surfaces this slice does not carry. No crafting
recipes (they need Tech Reborn items outside this slice), no per-side slot IO,
no other machines, storage units, multiblocks, other cables, ores or tools.
`notes.md` lists the gaps and the deliberate deviations; `FINDINGS.md` has every
number with its upstream file.

## Install

The launcher compiles a native mod into the game it runs, so the package is
built for one exact Horizon build:

```sh
horizon-launcher native-build path/to/techreborn --instance <instance> --trust-native-code
```

The manifest pins Horizon `7ec3f5b4` and mixins `e59da909`; `cargo horizon-mod
check techreborn.hmod` validates the package, and `cargo horizon-mod fits
techreborn.hmod` says which builds it fits.

## Build the package

```sh
cargo horizon-mod build          # writes target/horizon-mod/techreborn.hmod
cargo test                       # the pure logic in src/runtime.rs
```

## Licence

MIT, as upstream. `LICENSE` holds the upstream notice; `LICENSE-NOTICE.md` says
where it was read from. The carried assets (models, textures, lang, loot
tables, blockstates) are Tech Reborn's own MIT files, taken from the 26.3 build.
