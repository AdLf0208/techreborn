//! Tech Reborn for Horizon, slice 1: the solid fuel generator, the copper cable and the
//! electric furnace — energy in, energy moved, energy spent.
//!
//! Tech Reborn 6.2.1 (`TechReborn/TechReborn` @ `140bc0fc`, MIT) is a NeoForge mod; this is a
//! clean-room Rust rewrite of the behaviour recorded in `FINDINGS.md`, not a translation.
//!
//! The numbers live in [`runtime`], which has no `mod_api` types and is tested with `cargo test`
//! alone. This file is the glue: the three block entity Parts, the energy buffers and item
//! containers the three blocks declare, the machine's placement facing, and the `/techreborn`
//! harness commands.
//!
//! Energy lives in each block entity's saved compound as the int `energy` (the key
//! `ModEnergyBuffer` documents), so it survives a save and each block's own tick reads it
//! there. A ticking block entity is out of the world while its tick runs, so a block reads and
//! writes its own buffer through the entity it is handed and reaches its neighbours through the
//! `horizon:energy` capability.

pub mod runtime;

use mod_api::*;

use crate::runtime::{
    BATTERY_CAPACITY, BATTERY_IO_RATE, BURN_BAR_SIZE, CABLE_CAPACITY, CABLE_RATE, COPPER_CABLE,
    CableFace, CoverAction, ELECTROCUTION_DAMAGE, ENERGY_BAR_FILL, FURNACE_CAPACITY,
    FURNACE_DATA_SLOTS, FURNACE_ENERGY_BAR, FURNACE_INVENTORY, FURNACE_MAX_INPUT,
    FURNACE_MENU_SLOTS, FURNACE_PROGRESS_BAR, FURNACE_SCREEN_HEIGHT, FURNACE_SCREEN_WIDTH,
    FuelSlot, Furnace, GENERATOR_BURN_BAR, GENERATOR_CAPACITY, GENERATOR_CONTAINER_SLOTS,
    GENERATOR_DATA_SLOTS, GENERATOR_ENERGY_BAR, GENERATOR_INVENTORY, GENERATOR_MAX_OUTPUT,
    GENERATOR_MENU_SLOTS, GENERATOR_SCREEN_HEIGHT, GENERATOR_SCREEN_WIDTH, GRINDER_CAPACITY,
    GRINDER_MAX_INPUT, Generator, GeneratorBars, Grinder, MachineRecipe, NeighbourKind,
    OUTPUT_SLOT_SIZE, PROGRESS_BAR_HEIGHT, PROGRESS_BAR_WIDTH, PoolEndpoint, REDSTONE_TAB_BUTTON,
    REDSTONE_TAB_ELEMENTS, RedstoneElement, RedstoneState, RedstoneTabPress, SLOT_TAB_BUTTON,
    SlotTabPress, UPGRADE_SLOTS, UPGRADES_PANEL, UpgradeMultipliers, WOOD_PLATE_ITEM,
    below_upgrades, cable_placement, cable_removal, cable_shocks, charge_from_battery,
    clamp_energy, cover_action, discharge_into_battery, electrocute, element_active,
    facing_for_yaw, furnace_bars, furnace_frame_slots, furnace_screen_slots, furnace_tick,
    generator_bars, generator_frame_slots, generator_screen_slots, grinder_tick,
    neighbour_willingness, pool_capacity, pool_move_limit, pool_plan, redstone_button_target,
    redstone_state_button, redstone_tab_press, slot_button, slot_button_target,
    slot_config_default, slot_config_text, slot_input_enabled, slot_output_enabled, slot_tab_press,
    slot_toggle_button, split_even, upgrade_may_place, upgrade_multipliers,
};

/// The three blocks of the slice (`TRContent.Machine.SOLID_FUEL_GENERATOR`,
/// `TRContent.Cables.COPPER`, `TRContent.Machine.ELECTRIC_FURNACE`).
const GENERATOR: &str = "techreborn:solid_fuel_generator";
/// The generator's own menu type, declared by the carried content at
/// `data/techreborn/horizon/menu/solid_fuel_generator.json` (`GuiGenerator`'s
/// `BuiltScreenHandler`, `new ScreenHandlerBuilder("generator")`).
const GENERATOR_MENU: &str = "techreborn:solid_fuel_generator";
const CABLE: &str = COPPER_CABLE;
const FURNACE: &str = "techreborn:electric_furnace";
/// The grinder (`TRContent.Machine.GRINDER`), the first processing machine
/// after the furnace.
const GRINDER: &str = "techreborn:grinder";

/// The grinder's own menu type, declared by the carried content at
/// `data/techreborn/horizon/menu/grinder.json` (`GuiGrinder`'s
/// `BuiltScreenHandler`, `new ScreenHandlerBuilder("grinder")`).
const GRINDER_MENU: &str = "techreborn:grinder";

/// The grinder's recipe type (`ModRecipes.GRINDER`): the engine decodes the
/// jar's `data/techreborn/recipe/grinder/*.json` through this mod's registered
/// raw serializer, and the tick matches them in mod memory (`recipes_of_type`)
/// because `recipe_for` answers `NotMatchable` for a mod-owned type.
const GRINDER_RECIPE: &str = "techreborn:grinder";

/// The electric furnace's own menu type, declared by the carried content at
/// `data/techreborn/horizon/menu/electric_furnace.json` (`GuiElectricFurnace`'s
/// `BuiltScreenHandler`, `new ScreenHandlerBuilder("electricfurnace")`).
const FURNACE_MENU: &str = "techreborn:electric_furnace";

/// `SolidFuelGeneratorBlockEntity`: the fuel slot, then the battery slot.
const GENERATOR_SLOTS: usize = 2;
/// `ElectricFurnaceBlockEntity`: input 0, output 1, battery 2.
const INPUT_SLOT: usize = 0;
const OUTPUT_SLOT: usize = 1;
/// The three slots the furnace's own menu shows (`RebornInventory(3)`).
const MENU_SLOTS: usize = 3;
/// The grinder's menu slots: its three machine slots, then the four upgrades
/// (`GrinderBlockEntity`'s `RebornInventory(3)` + `MachineBaseBlockEntity`'s
/// upgrade inventory).
const GRINDER_MENU_SLOTS: usize = MENU_SLOTS + UPGRADE_SLOTS;
/// The grinder's menu data slots: the energy, the cook time, its total, the
/// redstone tab's two element states, then the slot tab's lock mask.
const GRINDER_DATA_SLOTS: usize = 6;
/// The damage type the jar carries
/// (`data/techreborn/damage_type/electric_shock.json`, `TRDamageTypes.ELECTRIC_SHOCK`).
const ELECTRIC_SHOCK: &str = "techreborn:electric_shock";
/// The red cell battery (`TRContent.RED_CELL_BATTERY`), a `BatteryItem`: 10,000 E and a
/// 32 E a tick transfer rate, both from `TechRebornConfig`.
const BATTERY_ITEM: &str = "techreborn:red_cell_battery";
/// The data component the battery's energy lives in, registered by `component_types`.
const BATTERY_COMPONENT: &str = "techreborn:energy";
/// `ElectricFurnaceBlockEntity`'s battery slot (input 0, output 1, battery 2).
const FURNACE_BATTERY_SLOT: usize = 2;
/// `GrinderBlockEntity`'s energy slot (input 0, output 1, battery 2).
const GRINDER_BATTERY_SLOT: usize = 2;

thread_local! {
    /// Cable positions and the entities that touched them since their last
    /// tick. `entity_inside` cannot read or write a block entity at the pin, so
    /// it records the touch and the cable's own tick settles it against the
    /// buffer (`CableBlock.entityInside` + `setEnergy(0)`).
    static TOUCHED: std::cell::RefCell<Vec<([i32; 3], u32)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The server's `techreborn:grinder` recipes, kept across ticks and dropped
    /// when the data reloads (`tags_updated`): a mod-owned recipe type is matched
    /// in mod memory, so the pin asks for one `recipes_of_type` per load, not one
    /// per tick.
    static GRINDER_RECIPES: std::cell::RefCell<Option<std::sync::Arc<[mod_api::Recipe]>>> = const { std::cell::RefCell::new(None) };
}
/// The most touches kept between two cable ticks; past it the queue is
/// dropped (a removed cable can leave its last touches behind).
const TOUCHED_MAX: usize = 256;
/// The most cables one pooled tick gathers. Upstream's BFS is unbounded; the
/// cap keeps one tick's work bounded, and a network past it is treated as
/// separate networks (recorded deviation).
const MAX_NETWORK_CABLES: usize = 64;
/// How many cable shocks have landed, shown by `/techreborn info` (a harness
/// read: a shock empties the cable, so a drain is otherwise unattributable).
static SHOCKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Whether the open machine screen's redstone tab is open. Upstream keeps it per
/// GUI (`GuiBase.selectedTab`); one screen is open at a time in the game, and
/// the part's `screen` resets it when a menu opens.
static REDSTONE_TAB_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether the open machine screen's slot tab is open (the same one-tab rule:
/// opening it closes the redstone tab, as upstream has one `selectedTab`).
static SLOT_TAB_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The slot whose popup the slot tab shows, `usize::MAX` for none
/// (`SlotConfigGui.selectedSlot`, cleared when the panel closes or a menu opens).
static SLOT_TAB_SELECTED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Upstream's saved keys: `energy` (the buffer's amount), `BurnTime` and `TotalBurnTime`, and
/// the furnace's `cookTime` / `cookTimeTotal`.
const KEY_ENERGY: &str = "energy";
const KEY_BURN_TIME: &str = "BurnTime";
const KEY_TOTAL_BURN: &str = "TotalBurnTime";
const KEY_COOK_TIME: &str = "cookTime";
const KEY_COOK_TOTAL: &str = "cookTimeTotal";
/// `MachineBaseBlockEntity`'s saved redstone configuration: a map of element to state under
/// `elements` (`RedstoneConfiguration.CODEC`).
const KEY_REDSTONE_CONFIG: &str = "redstoneConfig";
const KEY_REDSTONE_ELEMENTS: &str = "elements";
/// `MachineBaseBlockEntity`'s saved slot configuration (`slotConfiguration.write(view
/// .child("slotConfig"))`): per slot, the automation bits under `slot_<i>` -> `input` /
/// `output` (`SlotConfiguration.SlotConfigHolder`).
const KEY_SLOT_CONFIG: &str = "slotConfig";
/// The menu data slot carrying the lock mask, after the redstone tab's two.
const SLOT_CONFIG_DATA: usize = 5;

/// The one `impl Hooks` at the crate root.
#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Attach the three block entities, their buffers, their containers and the machine
    /// facing to the three blocks of the carried content.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let generator_block = r.block_key(GENERATOR);
        let cable_block = r.block_key(CABLE);
        let furnace_block = r.block_key(FURNACE);
        let grinder_block = r.block_key(GRINDER);
        // The fluid the cable holds when it is placed into water
        // (`CableBlock.getStateForPlacement` reads `Fluids.WATER`).
        let water = r.fluid_key("minecraft:water");

        r.block_energy(&generator_block, generator_buffer());
        r.block_energy(&cable_block, cable_buffer());
        r.block_energy(&furnace_block, furnace_buffer());
        r.block_energy(&grinder_block, grinder_buffer());
        r.block_container(&generator_block, generator_container());
        r.block_container(&furnace_block, furnace_container());
        r.block_container(&grinder_block, grinder_container());
        // The battery declares its buffer as NeoForge's `Capabilities.Energy.ITEM`:
        // `ItemComponentEnergy` keeps the energy in the component of the stack at the
        // place, so every place a battery is read or written (a machine slot, a player's
        // hand) goes through the same handler.
        let component = ComponentId::new(BATTERY_COMPONENT).expect("a namespaced component id");
        r.item_capability(&ITEM_ENERGY, BATTERY_ITEM, move |_, place| {
            Some(Box::new(ItemComponentEnergy::new(
                place.clone(),
                component.clone(),
                u32::try_from(BATTERY_CAPACITY).expect("the battery capacity is positive"),
                u32::try_from(BATTERY_IO_RATE).expect("the battery rate is positive"),
                u32::try_from(BATTERY_IO_RATE).expect("the battery rate is positive"),
            )))
        });
        // Each machine is one Part attached once, to its block entity type:
        // `block_entity_part` also puts the block half of that part on every block of the type
        // (`expand_block_entity_parts`), which is what makes the placement facing below — a
        // block-value hook — reach the block. Calling `block_part` for the same type as well
        // attaches it twice, and the engine refuses the whole package ("… is attached to … twice").
        let generator = r.block_entity_type(GENERATOR).blocks(&[GENERATOR]).build();
        let cable = r.block_entity_type(CABLE).blocks(&[CABLE]).build();
        let furnace = r.block_entity_type(FURNACE).blocks(&[FURNACE]).build();
        let grinder = r.block_entity_type(GRINDER).blocks(&[GRINDER]).build();
        r.block_entity_part(&generator, GeneratorPart)
            .expect("a block entity type this mod declares takes its own part");
        r.block_entity_part(&cable, CablePart { water })
            .expect("a block entity type this mod declares takes its own part");
        r.block_entity_part(&furnace, FurnacePart)
            .expect("a block entity type this mod declares takes its own part");
        r.block_entity_part(&grinder, GrinderPart)
            .expect("a block entity type this mod declares takes its own part");
        // The furnace, generator and grinder menus' own slot rules (`UpgradeSlot.mayPlace`):
        // a menu part is attached to the menu type, not to a block entity.
        r.menu_part(FURNACE_MENU, FurnaceMenuRules);
        r.menu_part(GENERATOR_MENU, GeneratorMenuRules);
        r.menu_part(GRINDER_MENU, GrinderMenuRules);
        // The grinder's own recipe type and the raw JSON serializer that decodes
        // its files: the engine loads `data/techreborn/recipe/grinder/*.json`
        // only when the type has a registered serializer, and the tick matches
        // them in mod memory (a mod-owned type is never matched by the engine).
        r.register_recipe_type(GRINDER_RECIPE);
        r.register_raw_recipe_serializer(GRINDER_RECIPE, GRINDER_RECIPE);
    }

    /// The server rebuilt its data tables (a world's first open, `/reload`):
    /// the grinder's cached recipe list may have changed, so drop it.
    fn tags_updated(&self, _: HostSide<'_>, _: &mut TagsUpdatedEvent) {
        GRINDER_RECIPES.with_borrow_mut(|cache| *cache = None);
    }

    /// The battery's energy component must be a registered type before content loads: the
    /// carried `techreborn:red_cell_battery` item declares it, and the handler writes it.
    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.types.push(BATTERY_COMPONENT.to_owned());
    }

    /// `/techreborn info <pos>` and `/techreborn energy <pos> <amount>`: upstream has no
    /// commands; these exist so a harness can read and set a buffer without a GUI.
    fn register_commands(
        &self,
        _: &mut dyn ServerHost,
        event: &mut mod_api::RegisterCommandsEvent<'_>,
    ) {
        event
            .commands
            .push(Command::new("techreborn info <pos:block_pos>"));
        event.commands.push(Command::op(
            "techreborn energy <pos:block_pos> <amount:integer>",
            2,
        ));
        // The GUI's redstone-config setter, as a command (no screen in the port).
        event.commands.push(Command::new(
            "techreborn redstone <pos:block_pos> <element:word> <state:word>",
        ));
    }

    /// The executor of both `/techreborn` usages.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("techreborn") {
            return Flow::Continue;
        }
        let Some(pos) = position_argument(event.command.argument("pos")) else {
            feedback(host, "usage: /techreborn info <x> <y> <z>");
            return Flow::Cancel;
        };
        match event.command.literals.get(1).map(String::as_str) {
            Some("info") => {
                let line = readout(host, pos);
                feedback(host, &line);
            }
            Some("energy") => {
                let Some(amount) = integer_argument(event.command.argument("amount")) else {
                    feedback(host, "usage: /techreborn energy <x> <y> <z> <amount>");
                    return Flow::Cancel;
                };
                let line = set_energy(host, pos, amount);
                feedback(host, &line);
            }
            Some("redstone") => {
                let Some(element) = string_argument(event.command.argument("element")) else {
                    feedback(
                        host,
                        "usage: /techreborn redstone <x> <y> <z> <element> <state>",
                    );
                    return Flow::Cancel;
                };
                let Some(state) = string_argument(event.command.argument("state")) else {
                    feedback(
                        host,
                        "usage: /techreborn redstone <x> <y> <z> <element> <state>",
                    );
                    return Flow::Cancel;
                };
                let line = set_redstone(host, pos, element, state);
                feedback(host, &line);
            }
            _ => feedback(
                host,
                "usage: /techreborn info <x> <y> <z> | /techreborn energy <x> <y> <z> <amount> | /techreborn redstone <x> <y> <z> <element> <state>",
            ),
        }
        Flow::Cancel
    }
}

// ---------------------------------------------------------------------------
// The three parts: a block entity each, a tick each, and a machine facing
// ---------------------------------------------------------------------------

/// The solid fuel generator (`SolidFuelGeneratorBlockEntity`).
struct GeneratorPart;

#[mod_api::horizon_part]
impl BlockPart for GeneratorPart {
    /// `BlockMachineBase.setPlacedBy`: the machine faces its placer.
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        facing_state(level, event)
    }

    /// `MachineBlock.useWithoutItem`: a machine's menu. The engine opens a
    /// container menu by itself only for vanilla block classes
    /// (`horizon-world/src/level/interact.rs`, the `OpenMenu` arms), so a mod
    /// block opens its own through the player handle.
    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let pos = event.click.pos;
        if block_at(host, pos).as_deref() != Some(GENERATOR) {
            return None;
        }
        let level = in_place_level(host)?;
        let entity = host.block_entity(level, pos)?;
        let player = host.player(event.click.player)?;
        match player.open_menu(host, entity) {
            Ok(true) => Some(InteractionResult::Success),
            _ => None,
        }
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for GeneratorPart {
    fn block_entity(
        &self,
        _: LevelSide,
        _: &mut mod_api::BlockEntityEvent<'_>,
    ) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut mod_api::BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::BlockEntityTickEvent<'_>,
    ) {
        generator_tick(host, event);
    }

    /// `GuiGenerator`: the generator's own menu layout - 176 x 166, the fuel
    /// and battery slots at upstream's coordinates, the player inventory below.
    /// The Tech Reborn panel is drawn by [`mod_api::BlockEntityPart::screen_draw`]
    /// (`own_background`), the title and the inventory label by the engine.
    fn screen(&self, host: &dyn Host, event: &mut mod_api::ScreenEvent<'_>) -> Option<Screen> {
        let _ = host;
        if event.block != GENERATOR {
            return None;
        }
        reset_tabs();
        Some(Screen {
            width: GENERATOR_SCREEN_WIDTH,
            height: GENERATOR_SCREEN_HEIGHT,
            slots: generator_screen_slots(),
            inventory_x: GENERATOR_INVENTORY[0],
            inventory_y: GENERATOR_INVENTORY[1],
            own_labels: false,
            own_background: true,
            ..Screen::default()
        })
    }

    /// `GuiGenerator.extractBackground`/`extractLabels`: the carried Tech Reborn
    /// panel and slot frames, the energy bar and the burn flame.
    fn screen_draw(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenDrawEvent<'_>) {
        if event.block != GENERATOR {
            return;
        }
        draw_generator_screen(event);
        draw_redstone_tab(host, event, below_upgrades(REDSTONE_TAB_BUTTON));
        draw_slot_config_tab(
            host,
            event,
            GENERATOR_SLOTS,
            below_upgrades(SLOT_TAB_BUTTON),
        );
    }

    /// `RedstoneConfigGui` and `SlotConfigGui` on the generator's screen: a tab
    /// toggles its panel, and a panel button sends a menu button id
    /// (`SetRedstoneStatePayload` / `IoSavePayload`).
    fn screen_click(
        &self,
        host: &dyn ClientHost,
        event: &mut mod_api::ScreenClickEvent<'_>,
    ) -> Option<i32> {
        let _ = host;
        if event.block != GENERATOR {
            return None;
        }
        redstone_screen_click(event, below_upgrades(REDSTONE_TAB_BUTTON)).or_else(|| {
            slot_config_screen_click(event, GENERATOR_SLOTS, below_upgrades(SLOT_TAB_BUTTON))
        })
    }

    /// `SetRedstoneStatePayload` / `IoSavePayload` on the server: the clicked element
    /// and state, or the clicked slot's toggled automation bit, go into the block
    /// entity's saved configuration.
    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut mod_api::MenuButtonEvent<'_>) {
        if redstone_button_target(event.context.id).is_some() {
            redstone_menu_button(host, event);
        } else {
            slot_config_menu_button(event, GENERATOR_SLOTS);
        }
    }

    /// `Container.canPlaceItem` on the generator's container: a locked slot
    /// refuses every shared insertion path (`SlotConfiguration.canInsertItem`
    /// without its per-side half).
    fn can_place_item(&self, event: &mut mod_api::CanPlaceItemEvent<'_>) -> Option<bool> {
        can_place_locked(event, GENERATOR_SLOTS)
    }
}

/// The copper cable (`CableBlockEntity`): it has no facing and no container,
/// and it holds the water it is placed in (`CableBlock` is a
/// `SimpleWaterloggedBlock`).
struct CablePart {
    /// `minecraft:water`, the only fluid `CableBlock.getStateForPlacement`
    /// marks the cable `WATERLOGGED` for.
    water: FluidKey,
}

#[mod_api::horizon_part]
impl BlockPart for CablePart {
    /// `CableBlock.getStateForPlacement` with `ChorusPlantBlock.getStateWithConnections`:
    /// the cable is `WATERLOGGED` when the position holds water, and its six
    /// sides join their neighbours. The engine's pipe placement never writes
    /// `waterlogged` (`horizon-world/src/level/place.rs`, the `Class::Pipe` arm),
    /// so this part answers with the whole state: connections included, as the
    /// pipe branch would have set them.
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        if level.state_block(event.state) != Some(CABLE) {
            return None;
        }
        let pos = event.context.pos;
        let mut neighbours = [None; 6];
        for (neighbour, face) in neighbours.iter_mut().zip(CableFace::ALL) {
            let [dx, dy, dz] = face.offset();
            let at = pos.offset(dx, dy, dz);
            *neighbour = level
                .block_state([at.x, at.y, at.z])
                .and_then(|state| level.state_block(state));
        }
        let placement = cable_placement(event.fluid.fluid == self.water, neighbours);
        let mut state = event.state;
        for (face, joins) in CableFace::ALL.into_iter().zip(placement.connections) {
            state = level.state_with_property(
                state,
                face.property(),
                if joins { "true" } else { "false" },
            )?;
        }
        state = level.state_with_property(
            state,
            "waterlogged",
            if placement.waterlogged {
                "true"
            } else {
                "false"
            },
        )?;
        Some(Some(state))
    }

    /// `Level.removeBlock`: the engine leaves the removed block's fluid as its
    /// legacy block, but a mod block's `waterlogged` property is not in that
    /// fluid answer (measured in game: a waterlogged cable broke into air), so
    /// the cable gives back the water it held itself.
    fn remove_block(
        &self,
        level: &dyn LevelHost,
        event: &mut mod_api::RemoveBlockEvent,
    ) -> Option<BlockState> {
        if level.state_block(event.state) != Some(CABLE) {
            return None;
        }
        let waterlogged = level.state_property(event.state, "waterlogged") == Some("true");
        level.block_state_id(cable_removal(waterlogged)?)
    }

    /// `CableBlock.useWithoutItem`: the wooden plate puts the cover on a bare
    /// cable (one plate in survival) and the wrench strips a cover off, dropping
    /// the wooden plate back. A covered cable is a full block and does not shock.
    fn use_item_on(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        cable_use(host, event)
    }

    /// `CableBlock.entityInside`: a bare cable shocks a living entity that
    /// touches it. This hook can neither read nor write the block entity, so it
    /// records the touch; the cable's own tick checks the buffer, queues the
    /// hurt and empties the buffer (`setEnergy(0)`).
    fn entity_inside(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut mod_api::EntityInsideEvent<'_>,
    ) {
        if level.is_client_side() {
            return;
        }
        // Upstream hurts only `entity instanceof LivingEntity`.
        if !level.swept_entity().is_some_and(|swept| swept.living) {
            return;
        }
        let id = u32::try_from(event.entity).unwrap_or(u32::MAX);
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        TOUCHED.with_borrow_mut(|touched| {
            if touched.len() >= TOUCHED_MAX {
                touched.clear();
            }
            touched.push((pos, id));
        });
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for CablePart {
    fn block_entity(
        &self,
        _: LevelSide,
        _: &mut mod_api::BlockEntityEvent<'_>,
    ) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut mod_api::BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::BlockEntityTickEvent<'_>,
    ) {
        cable_tick(host, event);
    }
}

/// The electric furnace (`ElectricFurnaceBlockEntity`).
struct FurnacePart;

#[mod_api::horizon_part]
impl BlockPart for FurnacePart {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        facing_state(level, event)
    }

    /// `MachineBlock.useWithoutItem`: the furnace's own menu, opened through the
    /// player handle - the engine opens a container menu by itself only for
    /// vanilla block classes.
    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let pos = event.click.pos;
        if block_at(host, pos).as_deref() != Some(FURNACE) {
            return None;
        }
        let level = in_place_level(host)?;
        let entity = host.block_entity(level, pos)?;
        let player = host.player(event.click.player)?;
        match player.open_menu(host, entity) {
            Ok(true) => Some(InteractionResult::Success),
            _ => None,
        }
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for FurnacePart {
    fn block_entity(
        &self,
        _: LevelSide,
        _: &mut mod_api::BlockEntityEvent<'_>,
    ) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut mod_api::BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::BlockEntityTickEvent<'_>,
    ) {
        furnace_tick_of(host, event);
    }

    /// `GuiElectricFurnace`: the furnace's own menu layout - 176 x 166, the
    /// input, output and energy slots at upstream's coordinates, the player
    /// inventory below. The panel is drawn by [`mod_api::BlockEntityPart::screen_draw`]
    /// (`own_background`), the title and the inventory label by the engine.
    fn screen(&self, host: &dyn Host, event: &mut mod_api::ScreenEvent<'_>) -> Option<Screen> {
        let _ = host;
        if event.block != FURNACE {
            return None;
        }
        reset_tabs();
        Some(Screen {
            width: FURNACE_SCREEN_WIDTH,
            height: FURNACE_SCREEN_HEIGHT,
            slots: furnace_screen_slots(),
            inventory_x: FURNACE_INVENTORY[0],
            inventory_y: FURNACE_INVENTORY[1],
            own_labels: false,
            own_background: true,
            ..Screen::default()
        })
    }

    /// `GuiElectricFurnace.extractBackground`/`extractLabels`: the carried Tech
    /// Reborn panel, the slot frames, the energy bar and the progress arrow.
    fn screen_draw(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenDrawEvent<'_>) {
        if event.block != FURNACE {
            return;
        }
        draw_machine_screen(event);
        draw_redstone_tab(host, event, below_upgrades(REDSTONE_TAB_BUTTON));
        draw_slot_config_tab(host, event, MENU_SLOTS, below_upgrades(SLOT_TAB_BUTTON));
    }

    /// `RedstoneConfigGui` and `SlotConfigGui` on the furnace's screen: a tab
    /// toggles its panel, and a panel button sends a menu button id
    /// (`SetRedstoneStatePayload` / `IoSavePayload`).
    fn screen_click(
        &self,
        host: &dyn ClientHost,
        event: &mut mod_api::ScreenClickEvent<'_>,
    ) -> Option<i32> {
        let _ = host;
        if event.block != FURNACE {
            return None;
        }
        redstone_screen_click(event, below_upgrades(REDSTONE_TAB_BUTTON)).or_else(|| {
            slot_config_screen_click(event, MENU_SLOTS, below_upgrades(SLOT_TAB_BUTTON))
        })
    }

    /// `SetRedstoneStatePayload` / `IoSavePayload` on the server: the clicked element
    /// and state, or the clicked slot's toggled automation bit, go into the block
    /// entity's saved configuration.
    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut mod_api::MenuButtonEvent<'_>) {
        if redstone_button_target(event.context.id).is_some() {
            redstone_menu_button(host, event);
        } else {
            slot_config_menu_button(event, MENU_SLOTS);
        }
    }

    /// `Container.canPlaceItem` on the furnace's container: a locked slot refuses
    /// every shared insertion path (`SlotConfiguration.canInsertItem` without its
    /// per-side half).
    fn can_place_item(&self, event: &mut mod_api::CanPlaceItemEvent<'_>) -> Option<bool> {
        can_place_locked(event, MENU_SLOTS)
    }
}

/// The furnace menu's slot rules: an upgrade slot (`UpgradeSlot`) takes only an
/// upgrade item, as upstream's `stack.getItem() instanceof IUpgrade` decides.
struct FurnaceMenuRules;

#[mod_api::horizon_part]
impl mod_api::MenuPart for FurnaceMenuRules {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut mod_api::MenuSlotRulesEvent<'_>) {
        if event.menu != FURNACE_MENU {
            return;
        }
        if !(MENU_SLOTS..FURNACE_MENU_SLOTS).contains(&event.slot) {
            return;
        }
        if !upgrade_may_place(&event.stack.item().id(host)) {
            event.may_place = false;
        }
    }
}

/// The generator menu's slot rules: the same `UpgradeSlot.mayPlace` filter on
/// its four upgrade slots (the generator's menu builder adds them too).
struct GeneratorMenuRules;

#[mod_api::horizon_part]
impl mod_api::MenuPart for GeneratorMenuRules {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut mod_api::MenuSlotRulesEvent<'_>) {
        if event.menu != GENERATOR_MENU {
            return;
        }
        if !(GENERATOR_CONTAINER_SLOTS..GENERATOR_MENU_SLOTS).contains(&event.slot) {
            return;
        }
        if !upgrade_may_place(&event.stack.item().id(host)) {
            event.may_place = false;
        }
    }
}

/// The grinder (`GrinderBlockEntity`): the furnace's three machine slots
/// (input, output, battery) plus the upgrade inventory, and the same screen
/// layout (`GuiGrinder` draws its slots and progress bar at the same
/// coordinates as `GuiElectricFurnace`).
struct GrinderPart;

#[mod_api::horizon_part]
impl BlockPart for GrinderPart {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        facing_state(level, event)
    }

    /// `MachineBlock.useWithoutItem`: the grinder's own menu, opened through the
    /// player handle - the engine opens a container menu by itself only for
    /// vanilla block classes.
    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let pos = event.click.pos;
        if block_at(host, pos).as_deref() != Some(GRINDER) {
            return None;
        }
        let level = in_place_level(host)?;
        let entity = host.block_entity(level, pos)?;
        let player = host.player(event.click.player)?;
        match player.open_menu(host, entity) {
            Ok(true) => Some(InteractionResult::Success),
            _ => None,
        }
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for GrinderPart {
    fn block_entity(
        &self,
        _: LevelSide,
        _: &mut mod_api::BlockEntityEvent<'_>,
    ) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut mod_api::BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::BlockEntityTickEvent<'_>,
    ) {
        grinder_tick_of(host, event);
    }

    /// `GuiGrinder`: 176 x 166, the input, output and energy slots where
    /// upstream's menu builder puts them, the player inventory below. The
    /// grinder's slot coordinates and its 76,48 progress bar are the furnace's,
    /// so the same layout functions answer both screens.
    fn screen(&self, host: &dyn Host, event: &mut mod_api::ScreenEvent<'_>) -> Option<Screen> {
        let _ = host;
        if event.block != GRINDER {
            return None;
        }
        reset_tabs();
        Some(Screen {
            width: FURNACE_SCREEN_WIDTH,
            height: FURNACE_SCREEN_HEIGHT,
            slots: furnace_screen_slots(),
            inventory_x: FURNACE_INVENTORY[0],
            inventory_y: FURNACE_INVENTORY[1],
            own_labels: false,
            own_background: true,
            ..Screen::default()
        })
    }

    /// `GuiGrinder.extractBackground`/`extractLabels`: the carried Tech Reborn
    /// panel, the slot frames, the energy bar and the progress arrow.
    fn screen_draw(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenDrawEvent<'_>) {
        if event.block != GRINDER {
            return;
        }
        draw_machine_screen(event);
        draw_redstone_tab(host, event, below_upgrades(REDSTONE_TAB_BUTTON));
        draw_slot_config_tab(host, event, MENU_SLOTS, below_upgrades(SLOT_TAB_BUTTON));
    }

    /// `RedstoneConfigGui` and `SlotConfigGui` on the grinder's screen: a tab
    /// toggles its panel, and a panel button sends a menu button id
    /// (`SetRedstoneStatePayload` / `IoSavePayload`).
    fn screen_click(
        &self,
        host: &dyn ClientHost,
        event: &mut mod_api::ScreenClickEvent<'_>,
    ) -> Option<i32> {
        let _ = host;
        if event.block != GRINDER {
            return None;
        }
        redstone_screen_click(event, below_upgrades(REDSTONE_TAB_BUTTON)).or_else(|| {
            slot_config_screen_click(event, MENU_SLOTS, below_upgrades(SLOT_TAB_BUTTON))
        })
    }

    /// `SetRedstoneStatePayload` / `IoSavePayload` on the server for the
    /// grinder's menu.
    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut mod_api::MenuButtonEvent<'_>) {
        if redstone_button_target(event.context.id).is_some() {
            redstone_menu_button(host, event);
        } else {
            slot_config_menu_button(event, MENU_SLOTS);
        }
    }

    /// `Container.canPlaceItem` on the grinder's container: a locked slot
    /// refuses every shared insertion path.
    fn can_place_item(&self, event: &mut mod_api::CanPlaceItemEvent<'_>) -> Option<bool> {
        can_place_locked(event, MENU_SLOTS)
    }
}

/// The grinder menu's slot rules: an upgrade slot takes only an upgrade item,
/// as upstream's `stack.getItem() instanceof IUpgrade` decides.
struct GrinderMenuRules;

#[mod_api::horizon_part]
impl mod_api::MenuPart for GrinderMenuRules {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut mod_api::MenuSlotRulesEvent<'_>) {
        if event.menu != GRINDER_MENU {
            return;
        }
        if !(MENU_SLOTS..GRINDER_MENU_SLOTS).contains(&event.slot) {
            return;
        }
        if !upgrade_may_place(&event.stack.item().id(host)) {
            event.may_place = false;
        }
    }
}

// ---------------------------------------------------------------------------
// What the blocks declare: energy buffers and item containers
// ---------------------------------------------------------------------------

/// Each block's energy buffer, as `ModEnergyBuffer` states it: the generator holds 10,000 E and
/// only gives (10 E a tick of burning, at most 32 out of one call), the cable holds 512 E and
/// moves 128 either way, the furnace holds 1,000 E and only takes (32 a call).
fn generator_buffer() -> ModEnergyBuffer {
    ModEnergyBuffer {
        capacity: GENERATOR_CAPACITY,
        max_insert: 0,
        max_extract: GENERATOR_MAX_OUTPUT,
        insert_faces: [false; 6],
        extract_faces: [true; 6],
    }
}

fn cable_buffer() -> ModEnergyBuffer {
    ModEnergyBuffer {
        capacity: CABLE_CAPACITY,
        max_insert: CABLE_RATE,
        max_extract: CABLE_RATE,
        insert_faces: [true; 6],
        extract_faces: [true; 6],
    }
}

fn furnace_buffer() -> ModEnergyBuffer {
    ModEnergyBuffer {
        capacity: FURNACE_CAPACITY,
        max_insert: FURNACE_MAX_INPUT,
        max_extract: 0,
        insert_faces: [true; 6],
        extract_faces: [false; 6],
    }
}

/// The grinder's buffer: 1,000 E, 32 E a call in, nothing out
/// (`grinderMaxEnergy` / `grinderMaxInput`).
fn grinder_buffer() -> ModEnergyBuffer {
    ModEnergyBuffer {
        capacity: GRINDER_CAPACITY,
        max_insert: GRINDER_MAX_INPUT,
        max_extract: 0,
        insert_faces: [true; 6],
        extract_faces: [false; 6],
    }
}

/// The generator's two machine slots plus the four upgrade slots: the fuel and
/// battery slots, then `MachineBaseBlockEntity`'s upgrade inventory, reached by
/// the menu only (no face lists them and none is an `inputs` slot).
fn generator_container() -> ModContainer {
    ModContainer {
        slots: GENERATOR_MENU_SLOTS,
        faces: std::array::from_fn(|_| vec![0, 1]),
        inputs: vec![0],
        outputs: Vec::new(),
        menu: Some(GENERATOR_MENU.to_owned()),
    }
}

/// The furnace's seven slots (`RebornInventory(3)` plus the four upgrade
/// slots): input, output, battery, then the upgrades. The upgrade slots are
/// reached by the menu only, like upstream's separate upgrade inventory: no
/// face lists them and none is an `inputs` slot, so no hopper inserts there.
fn furnace_container() -> ModContainer {
    ModContainer {
        slots: FURNACE_MENU_SLOTS,
        faces: std::array::from_fn(|_| vec![INPUT_SLOT, OUTPUT_SLOT, 2]),
        inputs: vec![INPUT_SLOT],
        outputs: vec![OUTPUT_SLOT],
        menu: Some(FURNACE_MENU.to_owned()),
    }
}

/// The grinder's seven slots (`RebornInventory(3)` plus the four upgrade
/// slots): input, output, battery, then the upgrades. The upgrade slots are
/// reached by the menu only, like upstream's separate upgrade inventory.
fn grinder_container() -> ModContainer {
    ModContainer {
        slots: GRINDER_MENU_SLOTS,
        faces: std::array::from_fn(|_| vec![INPUT_SLOT, OUTPUT_SLOT, 2]),
        inputs: vec![INPUT_SLOT],
        outputs: vec![OUTPUT_SLOT],
        menu: Some(GRINDER_MENU.to_owned()),
    }
}

/// The `facing` a machine takes when it is placed, as `BlockMachineBase`'s
/// `placer.getDirection().getOpposite()` gives it: the machine faces the player, so a look
/// along +Z (yaw 0, south) leaves it facing north.
fn facing_state(
    level: &dyn LevelHost,
    event: &mut mod_api::StateForPlacementEvent<'_>,
) -> Option<Option<BlockState>> {
    let facing = facing_for_yaw(event.context.yaw);
    level
        .state_with_property(event.state, "facing", facing)
        .map(Some)
}

// ---------------------------------------------------------------------------
// The ticks
// ---------------------------------------------------------------------------

/// `SolidFuelGeneratorBlockEntity.tick`: burn a step of fuel into the buffer, then load the
/// next item when the steps run out.
fn generator_tick(host: &mut dyn ServerHost, event: &mut mod_api::BlockEntityTickEvent<'_>) {
    let mut generator = Generator::new();
    generator.energy = be_int(&event.entity.nbt, KEY_ENERGY).clamp(0, GENERATOR_CAPACITY);
    generator.burn_time = be_int(&event.entity.nbt, KEY_BURN_TIME);
    generator.total_burn = be_int(&event.entity.nbt, KEY_TOTAL_BURN);
    // `updateState` reads the block's own ACTIVE state before it decides, and
    // the field is not saved: a burning tick never calls it again, so the tick
    // must start from the world's value or it would write a stale `false`.
    generator.active = property_of(host, event.pos, "active").as_deref() == Some("true");
    if event.entity.items.len() < GENERATOR_MENU_SLOTS {
        event.entity.items.resize(GENERATOR_MENU_SLOTS, None);
    }
    // `PowerAcceptorBlockEntity.discharge(1)` runs before the burn: the buffer
    // fills the battery in the second slot, at most `getMaxOutput` (0 while the
    // POWER_IO redstone element is inactive).
    let power_io = power_io_active(host, event.pos, &event.entity.nbt);
    let output_cap = if power_io { GENERATOR_MAX_OUTPUT } else { 0 };
    generator.energy = battery_slot_move(
        host,
        &mut event.entity,
        GENERATOR_SLOTS - 1,
        generator.energy,
        false,
        output_cap,
    );
    {
        let mut fuel = SlotFuel {
            host: &mut *host,
            items: &mut event.entity.items,
        };
        generator.tick(&mut fuel);
    }
    set_be_int(&mut event.entity.nbt, KEY_ENERGY, generator.energy);
    set_be_int(&mut event.entity.nbt, KEY_BURN_TIME, generator.burn_time);
    set_be_int(&mut event.entity.nbt, KEY_TOTAL_BURN, generator.total_burn);
    // The menu's data slots (`syncEnergyValue` + the two burn values + the tab's
    // element states): the screen draws its energy bar, burn flame and redstone
    // tab from them.
    let data: [i32; GENERATOR_DATA_SLOTS] = generator_menu_data(&generator, &event.entity.nbt);
    if event.entity.data != data {
        event.entity.data = data.to_vec();
    }
    set_active(host, event.pos, generator.active);
}

/// The generator's menu data slots: the buffer, the burn steps left, the last
/// fuel's total, then the redstone tab's element states and the slot tab's lock
/// mask. This runs before the menu's first sync, so a screen opened on a cold
/// generator shows zeros until its first tick.
fn generator_menu_data(generator: &Generator, nbt: &Compound) -> [i32; GENERATOR_DATA_SLOTS] {
    let [item_io, power_io] = redstone_data(nbt);
    [
        generator.energy,
        generator.burn_time,
        generator.total_burn,
        item_io,
        power_io,
        slot_mask(nbt, GENERATOR_SLOTS),
    ]
}

/// `GuiGenerator.extractBackground`/`extractLabels`: the carried Tech Reborn panel
/// (`GuiSprites.BACKGROUND`, a 20 x 20 nine-slice), every slot's frame
/// (`GuiSprites.SLOT`), the energy bar (`drawMultiEnergyBar`: a 14 x 50 base with a
/// 48-pixel overlay filling from the bottom) and the burn flame (`drawBurnBar`: a
/// 13 x 13 flame lit from the bottom by the burn left).
fn draw_generator_screen(event: &mut mod_api::ScreenDrawEvent<'_>) {
    let [x, y] = event.origin;
    let bars: GeneratorBars = generator_bars(event.data);
    let draw = &mut *event.draw;
    draw.gui_nine_slice(
        GENERATOR_BACKGROUND_SPRITE,
        [x, y, GENERATOR_SCREEN_WIDTH, GENERATOR_SCREEN_HEIGHT],
        0xFFFF_FFFF,
    );
    for slot in generator_frame_slots() {
        // `GuiBase.drawSlot` blits the 18 x 18 frame at (x - 1, y - 1).
        let _ = draw.sprite(
            GENERATOR_SLOT_SPRITE,
            [0.0, 0.0, 18.0, 18.0],
            [x + slot[0] - 1.0, y + slot[1] - 1.0, 18.0, 18.0],
            None,
        );
    }
    let [bar_x, bar_y, bar_width, bar_height] = GENERATOR_ENERGY_BAR;
    let _ = draw.sprite(
        GENERATOR_POWER_BASE_SPRITE,
        [0.0, 0.0, bar_width, bar_height],
        [x + bar_x, y + bar_y, bar_width, bar_height],
        None,
    );
    if bars.energy > 0 {
        let filled = bars.energy as f32;
        let _ = draw.sprite(
            GENERATOR_POWER_OVERLAY_SPRITE,
            [0.0, ENERGY_BAR_FILL - filled, 12.0, filled],
            [x + bar_x + 1.0, y + bar_y + 49.0 - filled, 12.0, filled],
            None,
        );
    }
    let [flame_x, flame_y] = GENERATOR_BURN_BAR;
    let _ = draw.sprite(
        GENERATOR_BURN_BACKGROUND_SPRITE,
        [0.0, 0.0, BURN_BAR_SIZE, BURN_BAR_SIZE],
        [x + flame_x, y + flame_y, BURN_BAR_SIZE, BURN_BAR_SIZE],
        None,
    );
    if bars.burn > 0 {
        let lit = bars.burn as f32;
        let _ = draw.sprite(
            GENERATOR_BURN_OVERLAY_SPRITE,
            [0.0, BURN_BAR_SIZE - lit, BURN_BAR_SIZE, lit],
            [
                x + flame_x,
                y + flame_y + BURN_BAR_SIZE - lit,
                BURN_BAR_SIZE,
                lit,
            ],
            None,
        );
    }
    // `GuiBuilder.drawUpgrades`: the upgrades panel left of the machine, its
    // four slot cells behind the menu's upgrade slots.
    let [panel_x, panel_y, panel_width, panel_height] = UPGRADES_PANEL;
    let _ = draw.sprite(
        UPGRADES_PANEL_SPRITE,
        [0.0, 0.0, panel_width, panel_height],
        [x + panel_x, y + panel_y, panel_width, panel_height],
        None,
    );
}

/// The carried GUI sprites (`assets/techreborn/textures/gui/sprites/`), the
/// Tech Reborn screen's own drawing renamed into this mod's namespace.
const GENERATOR_BACKGROUND_SPRITE: &str = "techreborn:gui/sprites/generator_background";
const GENERATOR_SLOT_SPRITE: &str = "techreborn:gui/sprites/slot";
const GENERATOR_POWER_BASE_SPRITE: &str = "techreborn:gui/sprites/power_bar_base";
const GENERATOR_POWER_OVERLAY_SPRITE: &str = "techreborn:gui/sprites/power_bar_overlay";
const GENERATOR_BURN_BACKGROUND_SPRITE: &str = "techreborn:gui/sprites/burn_background";
const GENERATOR_BURN_OVERLAY_SPRITE: &str = "techreborn:gui/sprites/burn_overlay";

/// The furnace screen's sprites. The Tech Reborn panel (`GuiSprites.BACKGROUND`)
/// and the slot/energy-bar sprites are the same carried files the generator
/// screen draws (they are RebornCore's, one set for every machine screen);
/// the output frame and the arrow are the furnace's own additions.
const FURNACE_BACKGROUND_SPRITE: &str = GENERATOR_BACKGROUND_SPRITE;
const FURNACE_SLOT_SPRITE: &str = GENERATOR_SLOT_SPRITE;
const FURNACE_POWER_BASE_SPRITE: &str = GENERATOR_POWER_BASE_SPRITE;
const FURNACE_POWER_OVERLAY_SPRITE: &str = GENERATOR_POWER_OVERLAY_SPRITE;
const FURNACE_OUTPUT_SLOT_SPRITE: &str = "techreborn:gui/sprites/output_slot";
const FURNACE_PROGRESS_BASE_SPRITE: &str = "techreborn:gui/sprites/progress_right_base";
const FURNACE_PROGRESS_OVERLAY_SPRITE: &str = "techreborn:gui/sprites/progress_right_overlay";
/// The carried RebornCore `GuiSprites.UPGRADES` panel (24 x 81), renamed into this
/// mod's namespace like the other GUI sprites.
const UPGRADES_PANEL_SPRITE: &str = "techreborn:gui/sprites/upgrades";

/// `GuiElectricFurnace.extractBackground`/`extractLabels` (and `GuiGrinder`, whose
/// slot coordinates and progress bar are the same): the carried Tech Reborn
/// panel, every slot frame (the output slot's 26 x 26 one included), the energy
/// bar (`drawMultiEnergyBar`) and the progress arrow (`drawProgressBar`).
fn draw_machine_screen(event: &mut mod_api::ScreenDrawEvent<'_>) {
    let [x, y] = event.origin;
    let bars = furnace_bars(event.data);
    let draw = &mut *event.draw;
    draw.gui_nine_slice(
        FURNACE_BACKGROUND_SPRITE,
        [x, y, FURNACE_SCREEN_WIDTH, FURNACE_SCREEN_HEIGHT],
        0xFFFF_FFFF,
    );
    for frame in furnace_frame_slots() {
        let sprite = if frame.size == OUTPUT_SLOT_SIZE {
            FURNACE_OUTPUT_SLOT_SPRITE
        } else {
            FURNACE_SLOT_SPRITE
        };
        let _ = draw.sprite(
            sprite,
            [0.0, 0.0, frame.size, frame.size],
            [x + frame.at[0], y + frame.at[1], frame.size, frame.size],
            None,
        );
    }
    let [bar_x, bar_y, bar_width, bar_height] = FURNACE_ENERGY_BAR;
    let _ = draw.sprite(
        FURNACE_POWER_BASE_SPRITE,
        [0.0, 0.0, bar_width, bar_height],
        [x + bar_x, y + bar_y, bar_width, bar_height],
        None,
    );
    if bars.energy > 0 {
        let filled = bars.energy as f32;
        let _ = draw.sprite(
            FURNACE_POWER_OVERLAY_SPRITE,
            [0.0, ENERGY_BAR_FILL - filled, 12.0, filled],
            [x + bar_x + 1.0, y + bar_y + 49.0 - filled, 12.0, filled],
            None,
        );
    }
    let [arrow_x, arrow_y] = FURNACE_PROGRESS_BAR;
    let _ = draw.sprite(
        FURNACE_PROGRESS_BASE_SPRITE,
        [0.0, 0.0, PROGRESS_BAR_WIDTH, PROGRESS_BAR_HEIGHT],
        [
            x + arrow_x,
            y + arrow_y,
            PROGRESS_BAR_WIDTH,
            PROGRESS_BAR_HEIGHT,
        ],
        None,
    );
    if bars.progress > 0 {
        let filled = bars.progress as f32;
        let _ = draw.sprite(
            FURNACE_PROGRESS_OVERLAY_SPRITE,
            [0.0, 0.0, filled, PROGRESS_BAR_HEIGHT],
            [x + arrow_x, y + arrow_y, filled, PROGRESS_BAR_HEIGHT],
            None,
        );
    }
    // `GuiBuilder.drawUpgrades`: the upgrades panel left of the machine, its
    // four slot cells behind the menu's upgrade slots.
    let [panel_x, panel_y, panel_width, panel_height] = UPGRADES_PANEL;
    let _ = draw.sprite(
        UPGRADES_PANEL_SPRITE,
        [0.0, 0.0, panel_width, panel_height],
        [x + panel_x, y + panel_y, panel_width, panel_height],
        None,
    );
}

/// The generator's fuel slot: the item's smelting burn time, and the shrink (or the crafting
/// remainder) that takes it.
struct SlotFuel<'a> {
    host: &'a mut dyn ServerHost,
    items: &'a mut Vec<Option<ItemStack>>,
}

impl FuelSlot for SlotFuel<'_> {
    fn peek(&self) -> Option<u32> {
        let stack = self.items.first()?.as_ref()?;
        // The engine's `minecraft:cooking_fuel` value, 0 for an item that is no fuel.
        let ticks = self.host.item_burn_time(stack.item()).unwrap_or(0).max(0);
        Some(ticks as u32)
    }

    fn take(&mut self) {
        let Some(slot) = self.items.first_mut() else {
            return;
        };
        let Some(stack) = slot.clone() else {
            return;
        };
        match stack.clone().shrink(1) {
            Some(rest) => *slot = Some(rest),
            None => *slot = self.host.item_crafting_remainder(&stack),
        }
    }
}

/// `CableBlock.useWithoutItem` on a cable: the wooden plate covers a bare cable
/// (shrinking the stack in survival, as upstream does), and a wrench strips a
/// cover off and drops the wooden plate back at the block.
fn cable_use(
    host: &mut dyn ServerHost,
    event: &mut UseItemOnEvent<'_>,
) -> Option<InteractionResult> {
    let click = event.click;
    let held = click.stack.filter(|stack| stack.count() > 0)?;
    let held_id = held.item().id(&*host);
    let covered = property_of(host, click.pos, "covered").as_deref() == Some("true");
    match cover_action(&held_id, covered)? {
        CoverAction::PlaceCover => {
            if !host.set_block_property(click.pos, "covered", "true") {
                return None;
            }
            if !host
                .player(click.player)
                .and_then(|player| player.is_creative(&*host))
                .unwrap_or(false)
            {
                consume_one_from_hand(host, click, held);
            }
            Some(InteractionResult::Success)
        }
        CoverAction::RemoveCover => {
            if !host.set_block_property(click.pos, "covered", "false") {
                return None;
            }
            let plate = Identifier::parse(WOOD_PLATE_ITEM)
                .ok()
                .and_then(|id| host.item_key(&id))
                .and_then(|item| ItemStack::new(item, 1));
            if let Some(stack) = plate
                && let Some(level) = in_place_level(host)
            {
                let _ = level.pop_resource(host, click.pos, stack);
            }
            Some(InteractionResult::Success)
        }
    }
}

/// Take one item out of the hand that clicked the cable (`!player.isCreative()`,
/// upstream's `stack.shrink(1)`). The main hand is the selected hotbar slot; the
/// off hand is slot 40 (`player_set_inventory_slot`'s number).
fn consume_one_from_hand(
    host: &mut dyn ServerHost,
    click: &mod_api::BlockClick<'_>,
    held: &ItemStack,
) {
    let Some(player) = host.player(click.player) else {
        return;
    };
    let slot = match click.hand {
        Hand::Main => player
            .selected_slot(&*host)
            .and_then(|slot| u32::try_from(slot).ok()),
        Hand::Off => Some(40),
    };
    let Some(slot) = slot else {
        return;
    };
    let rest = held.clone().shrink(1);
    let _ = player.set_inventory_slot(host, slot, rest);
}

/// `CableTickManager.handleCableTick`: a network of same-rate cables pools its
/// energy in one tick, moves it for the whole network and splits what is left
/// evenly. The network ticks once, on its lowest position; every cable still
/// settles its own touches.
fn cable_tick(host: &mut dyn ServerHost, event: &mut mod_api::BlockEntityTickEvent<'_>) {
    let energy = clamp_energy(be_int(&event.entity.nbt, KEY_ENERGY));
    let Some(level) = in_place_level(host) else {
        return;
    };
    // Upstream's `gatherCables`: the BFS joins the adjacent copper cables. The
    // lowest position runs the pooled tick, so one network moves its energy once.
    let network = cable_network(host, level, event.pos);
    let after = if network.first() == Some(&event.pos) {
        pooled_tick(host, level, event, &network, energy)
    } else {
        energy
    };
    // `CableBlock.entityInside` + `setEnergy(0)`: a bare cable holding energy
    // shocks whatever living entity touched it since the last tick and is
    // emptied by the shock. `entity_inside` records the touch (it can neither
    // read nor write the block entity); here the buffer is known, the hurt is
    // the engine's own with upstream's 1 damage, and the drain follows a hurt
    // that really landed.
    let touched = TOUCHED.with_borrow_mut(|touched| {
        let mut mine = Vec::new();
        touched.retain(|(pos, id)| {
            let keep = *pos != event.pos;
            if !keep {
                mine.push(*id);
            }
            keep
        });
        mine
    });
    // A wooden-plate cover (`covered=true`) shields the cable: only a bare
    // cable shocks (upstream defect fixed: entityInside ignored COVERED and the
    // carried copper cable could not even be covered).
    let covered = property_of(host, event.pos, "covered").as_deref() == Some("true");
    let mut shocked = false;
    if cable_shocks(after, covered) {
        for id in touched {
            let Some(entity) = host.entity(id) else {
                continue;
            };
            if entity.hurt(host, ELECTRIC_SHOCK, ELECTROCUTION_DAMAGE, None, None) == Some(true) {
                shocked = true;
            }
        }
    }
    if shocked {
        SHOCKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    let shock = electrocute(after, shocked);
    if shock.energy_after != energy {
        set_be_int(&mut event.entity.nbt, KEY_ENERGY, shock.energy_after);
    }
}

/// The network of copper cables `start` belongs to, as sorted positions: the
/// loaded cable block entities joined through the six faces, at most
/// [`MAX_NETWORK_CABLES`]. A cable in an unloaded chunk is not joined
/// (`CableTickManager` checks `hasChunkAt` the same way).
fn cable_network(host: &dyn ServerHost, level: LevelRef, start: [i32; 3]) -> Vec<[i32; 3]> {
    let mut network = vec![start];
    let mut queue = vec![start];
    while let Some(pos) = queue.pop() {
        for face in Direction::ALL {
            if network.len() >= MAX_NETWORK_CABLES {
                break;
            }
            let at = neighbour(pos, face);
            if network.contains(&at) {
                continue;
            }
            if level.block(host, at).map(|block| block.id(host)).as_deref() != Some(CABLE) {
                continue;
            }
            if host.block_entity(level, at).is_none() {
                continue;
            }
            network.push(at);
            queue.push(at);
        }
    }
    network.sort();
    network
}

/// One network tick, run by the network's lowest cable: pool every cable's
/// buffer, pull into the pooled free room, push out of the pool with upstream's
/// even share, then split what is left across the cables. Answers this cable's
/// share, which the caller writes to its own buffer (the other cables are
/// written here through `block_entity_merge_data`, the `/data merge block`
/// path, since a tick may only edit its own event view directly).
fn pooled_tick(
    host: &mut dyn ServerHost,
    level: LevelRef,
    event: &mut mod_api::BlockEntityTickEvent<'_>,
    network: &[[i32; 3]],
    own_energy: i32,
) -> i32 {
    // Every cable's buffer: the ticking one from its event, the others from
    // their saved data (a cable out of the world for its own tick is not read).
    let energies: Vec<i32> = network
        .iter()
        .map(|pos| {
            if *pos == event.pos {
                own_energy
            } else {
                host.block_entity(level, *pos)
                    .and_then(|entity| entity.data(&*host))
                    .map_or(0, |data| clamp_energy(be_int(&data, KEY_ENERGY)))
            }
        })
        .collect();
    // The network's targets: every neighbour outside it, once. Upstream shares
    // one `OfferedEnergyStorage` per adjacent storage; here the first cable's
    // face is the one a move uses.
    let mut endpoints = Vec::new();
    let mut seen: Vec<[i32; 3]> = Vec::new();
    for (cable, pos) in network.iter().enumerate() {
        for face in Direction::ALL {
            let at = neighbour(*pos, face);
            if network.contains(&at) || seen.contains(&at) {
                continue;
            }
            let Some((stored, capacity)) = energy_of(host, level, at, face.opposite()) else {
                continue;
            };
            seen.push(at);
            let space = capacity.saturating_sub(stored);
            let kind = match block_at(host, at).as_deref() {
                Some(GENERATOR) => NeighbourKind::Generator,
                Some(FURNACE) | Some(GRINDER) => NeighbourKind::Furnace,
                _ => NeighbourKind::Other,
            };
            // POWER_IO on our machines' own faces (see `cable_tick`'s old note):
            // both ends are this port's code, so the cable makes the decision.
            let power_io = match kind {
                NeighbourKind::Furnace | NeighbourKind::Generator => host
                    .block_entity(level, at)
                    .map(|entity| entity.data(&*host).unwrap_or_default())
                    .is_none_or(|data| power_io_active(host, at, &data)),
                NeighbourKind::Other => true,
            };
            let (can_insert, can_extract) = neighbour_willingness(kind, power_io, space, stored);
            endpoints.push(PoolEndpoint {
                cable,
                face: face as u8,
                can_insert,
                can_extract,
                space,
                stored,
            });
        }
    }
    let plan = pool_plan(&energies, &endpoints);
    let capacity = pool_capacity(network.len());
    let mut pool = energies
        .iter()
        .fold(0i32, |sum, energy| sum.saturating_add(*energy))
        .clamp(0, capacity);
    for change in &plan.moves {
        let endpoint = endpoints[change.endpoint];
        let direction = Direction::ALL[endpoint.face as usize];
        let at = neighbour(network[endpoint.cable], direction);
        let limit = pool_move_limit(*change, pool, capacity).max(0);
        if limit == 0 {
            continue;
        }
        let moved = move_energy(host, level, at, direction.opposite(), limit, change.pull);
        pool = if change.pull {
            (pool + moved).min(capacity)
        } else {
            (pool - moved).max(0)
        };
    }
    // Split what is left, as upstream does: each cable takes what is left over
    // the cables left, so the remainder goes to the later cables.
    let shares = split_even(pool, network.len());
    let mut own = 0;
    for (pos, share) in network.iter().zip(shares) {
        if *pos == event.pos {
            own = share;
            set_be_int(&mut event.entity.nbt, KEY_ENERGY, share);
        } else if let Some(entity) = host.block_entity(level, *pos) {
            let mut data = Compound::new();
            data.insert(KEY_ENERGY.into(), Tag::Int(share));
            let _ = entity.merge_data(host, data);
        }
    }
    own
}

/// `ElectricFurnaceBlockEntity.tick`: smelt the vanilla smelting recipe of the input slot for
/// its own ticks, spending 1 E a tick, and put the result in the output slot when the cook
/// completes.
fn furnace_tick_of(host: &mut dyn ServerHost, event: &mut mod_api::BlockEntityTickEvent<'_>) {
    if event.entity.items.len() < FURNACE_MENU_SLOTS {
        event.entity.items.resize(FURNACE_MENU_SLOTS, None);
    }
    let upgrades = upgrade_multipliers_of(&*host, &event.entity.items);
    let input = event.entity.items[INPUT_SLOT].clone();
    let output = event.entity.items[OUTPUT_SLOT].clone();
    let recipe = input.as_ref().and_then(|stack| {
        let level = in_place_level(host)?;
        let kind = Identifier::parse("minecraft:smelting").ok()?;
        let found = level
            .recipe_for(host, &kind, &RecipeInput::Single(stack.clone()))
            .ok()
            .flatten()?;
        let max = host.max_stack_size(found.output.item()).unwrap_or(64);
        Some((found.processing_time, found.output, max))
    });
    let output_fits = match (&output, &recipe) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(slot), Some((_, result, max))) => {
            slot.is_stackable_with(result) && slot.count().saturating_add(result.count()) <= *max
        }
    };
    let mut furnace = Furnace {
        energy: be_int(&event.entity.nbt, KEY_ENERGY).clamp(0, FURNACE_CAPACITY),
        cook_time: be_int(&event.entity.nbt, KEY_COOK_TIME),
        cook_total: be_int(&event.entity.nbt, KEY_COOK_TOTAL),
        active: false,
    };
    // `PowerAcceptorBlockEntity.charge(2)` runs before the recipe logic: the
    // battery in the third slot fills the buffer, at most `getMaxInput` (0 while
    // the POWER_IO redstone element is inactive).
    let power_io = power_io_active(host, event.pos, &event.entity.nbt);
    let input_cap = if power_io { FURNACE_MAX_INPUT } else { 0 };
    furnace.energy = battery_slot_move(
        host,
        &mut event.entity,
        FURNACE_BATTERY_SLOT,
        furnace.energy,
        true,
        input_cap,
    );
    let step = furnace_tick(
        &mut furnace,
        input.is_some(),
        recipe.as_ref().map(|(ticks, _, _)| *ticks),
        output_fits,
        upgrades,
    );
    if step.energy_used != 0 || step.craft || furnace.cook_time == 0 {
        set_be_int(&mut event.entity.nbt, KEY_ENERGY, furnace.energy);
        set_be_int(&mut event.entity.nbt, KEY_COOK_TIME, furnace.cook_time);
        set_be_int(&mut event.entity.nbt, KEY_COOK_TOTAL, furnace.cook_total);
    }
    if step.craft
        && let Some((_, result, _)) = recipe
    {
        apply_craft(&mut event.entity, &result);
    }
    let active = furnace.active;
    // The menu's data slots (`syncEnergyValue` + the two cook values + the tab's
    // element states): the screen draws its energy bar, progress arrow and
    // redstone tab from them.
    let data: [i32; FURNACE_DATA_SLOTS] = furnace_menu_data(&furnace, &event.entity.nbt);
    if event.entity.data != data {
        event.entity.data = data.to_vec();
    }
    set_active(host, event.pos, active);
}

/// The furnace's upgrade multipliers: each upgrade slot's item id through the
/// host, then the carried overclocker rule. The four slots are upstream's
/// `upgradeInventory` (`getUpgradeSlotCount()`).
fn upgrade_multipliers_of(
    host: &dyn ServerHost,
    items: &[Option<ItemStack>],
) -> UpgradeMultipliers {
    let ids: Vec<Option<String>> = (0..UPGRADE_SLOTS)
        .map(|index| {
            items
                .get(MENU_SLOTS + index)
                .and_then(|slot| slot.as_ref())
                .map(|stack| stack.item().id(host))
        })
        .collect();
    upgrade_multipliers(&ids)
}

/// Take one input item and put the recipe's result in the output slot
/// (`ElectricFurnaceBlockEntity.craftRecipe`).
fn apply_craft(entity: &mut mod_api::ModBlockEntityView<'_>, result: &ItemStack) {
    if let Some(slot) = entity.items.get_mut(INPUT_SLOT)
        && let Some(stack) = slot.take()
    {
        *slot = stack.shrink(1);
    }
    match entity.items.get_mut(OUTPUT_SLOT) {
        Some(slot) => match slot {
            Some(stack) if stack.is_stackable_with(result) => {
                let _ = stack.grow(result.count());
            }
            other => *other = Some(result.clone()),
        },
        None => entity.items.push(Some(result.clone())),
    }
}

/// The furnace's menu data slots: the buffer, the cook progress, its total,
/// then the redstone tab's element states and the slot tab's lock mask
/// (upstream's `syncEnergyValue`, the two `SyncedObjectTypes.INT` and the synced
/// configurations). This runs before the menu's first sync, so a screen opened
/// on a cold furnace shows zeros until its first tick.
fn furnace_menu_data(furnace: &Furnace, nbt: &Compound) -> [i32; FURNACE_DATA_SLOTS] {
    let [item_io, power_io] = redstone_data(nbt);
    [
        furnace.energy,
        furnace.cook_time,
        furnace.cook_total,
        item_io,
        power_io,
        slot_mask(nbt, MENU_SLOTS),
    ]
}

// ---------------------------------------------------------------------------
// The grinder (`GrinderBlockEntity` / its `RecipeCrafter`)
// ---------------------------------------------------------------------------

/// The server's `techreborn:grinder` recipes, read once per data load: the pin
/// asks a mod-owned type to be matched in mod memory rather than crossed every
/// tick. [`Mod::tags_updated`] drops the cache when the data reloads.
fn grinder_recipes(host: &dyn ServerHost) -> std::sync::Arc<[mod_api::Recipe]> {
    GRINDER_RECIPES.with_borrow_mut(|cache| {
        if cache.is_none() {
            *cache = Some(host.recipes_of_type(GRINDER_RECIPE));
        }
        cache.as_ref().cloned().unwrap_or_default()
    })
}

/// One carried `techreborn:grinder` recipe matched by the input stack: its
/// numbers, its output and that output's stack limit.
struct GrinderMatch {
    recipe: MachineRecipe,
    output: ItemStack,
    output_max: u32,
}

/// The first carried grinder recipe whose ingredient takes `stack`. The
/// ingredient is resolved by the engine (`recipe_ingredient` resolves an item,
/// a `#tag` or a list of them), so a tag recipe matches exactly as the game's
/// own ingredient test would; `None` when no recipe matches.
fn grinder_recipe(host: &dyn ServerHost, stack: &ItemStack) -> Option<GrinderMatch> {
    let recipes = grinder_recipes(host);
    for recipe in recipes.iter() {
        let json = &recipe.json;
        let ingredient_json = json
            .get("ingredients")
            .and_then(|list| list.get(0))
            .and_then(|entry| entry.get("ingredient"));
        let Some(ingredient_json) = ingredient_json else {
            continue;
        };
        let Ok(Some(ingredient)) = host.recipe_ingredient(&ingredient_json.to_string()) else {
            continue;
        };
        if !ingredient.test(host, stack) {
            continue;
        }
        let Some(output) = json.get("outputs").and_then(|list| list.get(0)) else {
            continue;
        };
        let Some(id) = output.get("id").and_then(|id| id.as_str()) else {
            continue;
        };
        let parsed = Identifier::parse(id).ok();
        let Some(item) = parsed.and_then(|id| host.item_key(&id)) else {
            continue;
        };
        let count = output.get("count").and_then(|count| count.as_u64());
        let Ok(count) = u32::try_from(count.unwrap_or(1)) else {
            continue;
        };
        let Some(output) = ItemStack::new(item, count) else {
            continue;
        };
        let power = json.get("power").and_then(|power| power.as_i64());
        let power = i32::try_from(power.unwrap_or(0)).unwrap_or(i32::MAX);
        let time = json.get("time").and_then(|time| time.as_u64());
        let time = u32::try_from(time.unwrap_or(0)).unwrap_or(u32::MAX);
        return Some(GrinderMatch {
            recipe: MachineRecipe { power, time },
            output,
            output_max: host.max_stack_size(item).unwrap_or(64),
        });
    }
    None
}

/// `GrinderBlockEntity.tick`: the grinder's own `techreborn:grinder` recipe,
/// its `RecipeCrafter` spending EU/t a tick out of the 1,000 E buffer, with the
/// overclocker's multipliers reused from the furnace.
fn grinder_tick_of(host: &mut dyn ServerHost, event: &mut mod_api::BlockEntityTickEvent<'_>) {
    if event.entity.items.len() < GRINDER_MENU_SLOTS {
        event.entity.items.resize(GRINDER_MENU_SLOTS, None);
    }
    let upgrades = upgrade_multipliers_of(&*host, &event.entity.items);
    let input = event.entity.items[INPUT_SLOT].clone();
    let output = event.entity.items[OUTPUT_SLOT].clone();
    let matched = input
        .as_ref()
        .and_then(|stack| grinder_recipe(&*host, stack));
    let output_fits = match (&output, &matched) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(slot), Some(found)) => {
            let count = slot.count().saturating_add(found.output.count());
            slot.is_stackable_with(&found.output) && count <= found.output_max
        }
    };
    let mut grinder = Grinder {
        energy: be_int(&event.entity.nbt, KEY_ENERGY).clamp(0, GRINDER_CAPACITY),
        cook_time: be_int(&event.entity.nbt, KEY_COOK_TIME),
        cook_total: be_int(&event.entity.nbt, KEY_COOK_TOTAL),
        active: false,
    };
    // `PowerAcceptorBlockEntity.charge(2)` runs before the recipe logic.
    let power_io = power_io_active(host, event.pos, &event.entity.nbt);
    let input_cap = if power_io { GRINDER_MAX_INPUT } else { 0 };
    grinder.energy = battery_slot_move(
        host,
        &mut event.entity,
        GRINDER_BATTERY_SLOT,
        grinder.energy,
        true,
        input_cap,
    );
    let step = grinder_tick(
        &mut grinder,
        input.is_some(),
        matched.as_ref().map(|found| found.recipe),
        output_fits,
        upgrades,
    );
    if step.energy_used != 0 || step.craft || grinder.cook_time == 0 {
        set_be_int(&mut event.entity.nbt, KEY_ENERGY, grinder.energy);
        set_be_int(&mut event.entity.nbt, KEY_COOK_TIME, grinder.cook_time);
        set_be_int(&mut event.entity.nbt, KEY_COOK_TOTAL, grinder.cook_total);
    }
    if step.craft
        && let Some(found) = &matched
    {
        apply_craft(&mut event.entity, &found.output);
    }
    let active = grinder.active;
    let data: [i32; GRINDER_DATA_SLOTS] = grinder_menu_data(&grinder, &event.entity.nbt);
    if event.entity.data != data {
        event.entity.data = data.to_vec();
    }
    set_active(host, event.pos, active);
}

/// The grinder's menu data slots: the buffer, the cook progress, its total,
/// then the redstone tab's element states and the slot tab's lock mask, as the
/// furnace's.
fn grinder_menu_data(grinder: &Grinder, nbt: &Compound) -> [i32; GRINDER_DATA_SLOTS] {
    let [item_io, power_io] = redstone_data(nbt);
    [
        grinder.energy,
        grinder.cook_time,
        grinder.cook_total,
        item_io,
        power_io,
        slot_mask(nbt, MENU_SLOTS),
    ]
}

// ---------------------------------------------------------------------------
// Battery slots
// ---------------------------------------------------------------------------

/// Move energy between the battery in the machine's `slot` and its buffer:
/// `charge` takes it out of the battery into the buffer (`PowerAcceptorBlockEntity.charge`),
/// else puts the buffer's into the battery (`discharge`). Answers the buffer afterwards; the
/// battery's stack is written back only when the item handler accepted a move.
///
/// `machine_cap` is upstream's `getMaxInput`/`getMaxOutput` for this side: the redstone
/// POWER_IO element makes it 0 while the element is inactive, and the move then stops at 0.
///
/// A block entity is out of the world during its own tick, so its slots have no
/// `ItemPlace::BlockEntity` then: the stack is reached through a scratch place in a
/// transaction (the `items` it is handed is the only view of its slots).
fn battery_slot_move(
    host: &mut dyn ServerHost,
    entity: &mut mod_api::ModBlockEntityView<'_>,
    slot: usize,
    buffer: i32,
    charge: bool,
    machine_cap: i32,
) -> i32 {
    let Some(stack) = entity.items.get(slot).cloned().flatten() else {
        return buffer;
    };
    let plan = |battery: i32| {
        if charge {
            charge_from_battery(
                buffer,
                FURNACE_CAPACITY,
                machine_cap,
                battery,
                BATTERY_IO_RATE,
            )
        } else {
            discharge_into_battery(
                buffer,
                machine_cap,
                battery,
                BATTERY_CAPACITY,
                BATTERY_IO_RATE,
            )
        }
    };
    let moved = host
        .transaction(|host, tx| -> Result<Option<(ItemStack, i32)>, ()> {
            let Some(place) = host.scratch_stack(tx, stack.clone()).map_err(|_| ())? else {
                return Err(());
            };
            let Some(handler) = place.capability(host, &ITEM_ENERGY) else {
                return Err(());
            };
            let battery = i32::try_from(handler.amount(host)).unwrap_or(i32::MAX);
            let asked = u32::try_from(plan(battery).moved).unwrap_or(0);
            let moved = if charge {
                handler.extract(host, tx, asked)
            } else {
                handler.insert(host, tx, asked)
            };
            let Some(changed) = host.scratch_take(tx, &place) else {
                return Err(());
            };
            Ok(Some((changed, i32::try_from(moved).unwrap_or(i32::MAX))))
        })
        .ok()
        .flatten();
    match moved {
        Some((changed, moved)) => {
            entity.items[slot] = Some(changed);
            if charge {
                buffer.saturating_add(moved)
            } else {
                buffer.saturating_sub(moved)
            }
        }
        None => buffer,
    }
}

/// The energy the item at `stack` holds, through its `horizon:item_energy` capability in a
/// scratch place (see [`battery_slot_move`] for why not a block entity place).
fn item_energy(host: &mut dyn ServerHost, stack: &ItemStack) -> Option<u32> {
    host.transaction(|host, tx| -> Result<u32, ()> {
        let Some(place) = host.scratch_stack(tx, stack.clone()).map_err(|_| ())? else {
            return Err(());
        };
        let Some(handler) = place.capability(host, &ITEM_ENERGY) else {
            return Err(());
        };
        let amount = handler.amount(host);
        let _ = host.scratch_take(tx, &place);
        Ok(amount)
    })
    .ok()
}

/// The battery slot's item and its energy, as `/techreborn info` prints it
/// (`<item>x<count>/<energy>`, or `empty`).
fn battery_text(host: &mut dyn ServerHost, entity: BlockEntityRef, slot: usize) -> String {
    match entity.item_slot(&*host, slot as u32).ok().flatten() {
        Some(stack) => {
            let text = slot_text(&*host, &stack);
            let energy = item_energy(host, &stack).unwrap_or(0);
            format!("{text}/{energy}")
        }
        None => "empty".to_owned(),
    }
}

// ---------------------------------------------------------------------------
// Redstone control (`RedstoneConfiguration`)
// ---------------------------------------------------------------------------

/// The state of `element` in the block entity's saved compound, IGNORED when unset
/// (`RedstoneConfiguration` defaults every element to IGNORED).
fn redstone_state(nbt: &Compound, element: RedstoneElement) -> RedstoneState {
    let Some(Tag::Compound(config)) = nbt.get(&KEY_REDSTONE_CONFIG.into()) else {
        return RedstoneState::Ignored;
    };
    let Some(Tag::Compound(elements)) = config.get(&KEY_REDSTONE_ELEMENTS.into()) else {
        return RedstoneState::Ignored;
    };
    match elements.get(&element.name().into()) {
        Some(Tag::String(name)) => {
            RedstoneState::parse(&name.to_string_lossy()).unwrap_or(RedstoneState::Ignored)
        }
        _ => RedstoneState::Ignored,
    }
}

/// Whether the POWER_IO element may run now: `MachineBaseBlockEntity.isActive`, read with
/// the neighbour signal of the machine's own position (`Level.hasNeighborSignal`).
fn power_io_active(host: &dyn ServerHost, pos: [i32; 3], nbt: &Compound) -> bool {
    let state = redstone_state(nbt, RedstoneElement::PowerIo);
    if state == RedstoneState::Ignored {
        return true;
    }
    let has_signal = in_place_level(host).is_some_and(|level| level.has_neighbor_signal(host, pos));
    element_active(state, has_signal)
}

/// Every element and its state as `element:STATE` pairs, as `/techreborn info` prints them.
fn redstone_text(nbt: &Compound) -> String {
    RedstoneElement::ALL
        .iter()
        .map(|element| {
            format!(
                "{}:{}",
                element.name(),
                redstone_state(nbt, *element).name()
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// `/techreborn redstone <pos> <element> <state>`: the machine GUI's redstone-config
/// setter (`SetRedstoneStatePayload`) as a command, since the port has no such screen.
/// Answers the feedback line.
fn set_redstone(host: &mut dyn ServerHost, pos: [i32; 3], element: &str, state: &str) -> String {
    let Some(element) = RedstoneElement::parse(&element.to_ascii_lowercase()) else {
        return format!(
            "unknown redstone element '{element}' (item_io|power_io|fluid_io|recipe_processing)"
        );
    };
    let Some(state) = RedstoneState::parse(state) else {
        return format!("unknown redstone state '{state}' (IGNORED|ENABLED_ON|ENABLED_OFF)");
    };
    let Some(block) = block_at(host, pos) else {
        return format!("{pos:?} is not a Tech Reborn block.");
    };
    if capacity_of(&block).is_none() {
        return format!("{pos:?} is not a Tech Reborn block.");
    }
    let Some(level) = in_place_level(host) else {
        return format!("{pos:?} is in no open level.");
    };
    let Some(entity) = host.block_entity(level, pos) else {
        return format!("{pos:?} is not a Tech Reborn block.");
    };
    let saved = entity.data(host).unwrap_or_default();
    let mut elements = match saved.get(&KEY_REDSTONE_CONFIG.into()) {
        Some(Tag::Compound(config)) => match config.get(&KEY_REDSTONE_ELEMENTS.into()) {
            Some(Tag::Compound(elements)) => elements.clone(),
            _ => Compound::new(),
        },
        _ => Compound::new(),
    };
    elements.insert(element.name().into(), Tag::String(state.name().into()));
    let mut config = Compound::new();
    config.insert(KEY_REDSTONE_ELEMENTS.into(), Tag::Compound(elements));
    let mut data = Compound::new();
    data.insert(KEY_REDSTONE_CONFIG.into(), Tag::Compound(config));
    match entity.merge_data(host, data) {
        Ok(true) => format!(
            "Tech Reborn at {pos:?}: {}={}.",
            element.name(),
            state.name()
        ),
        Ok(false) => format!(
            "Tech Reborn at {pos:?}: {} stays {}.",
            element.name(),
            state.name()
        ),
        Err(_) => format!("{pos:?} is not a Tech Reborn block."),
    }
}

/// The tab's element states as data slot values (`RedstoneState::ordinal`), in
/// [`REDSTONE_TAB_ELEMENTS`] order (item_io, power_io).
fn redstone_data(nbt: &Compound) -> [i32; 2] {
    REDSTONE_TAB_ELEMENTS.map(|element| redstone_state(nbt, element).ordinal())
}

/// Whether the open screen's redstone tab is open (client-side, as upstream's
/// `GuiBase.selectedTab`).
fn redstone_tab_open() -> bool {
    REDSTONE_TAB_OPEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// The redstone tab's press, applied: the tab toggles the panel and a state button
/// answers the menu button id its click sends (`SetRedstoneStatePayload`).
fn redstone_screen_click(event: &mod_api::ScreenClickEvent<'_>, tab: [f32; 4]) -> Option<i32> {
    use std::sync::atomic::Ordering;
    let states = event.data.get(3..).unwrap_or(&[]);
    match redstone_tab_press(event.at, states, redstone_tab_open(), tab)? {
        RedstoneTabPress::Toggle => {
            let open = redstone_tab_open();
            REDSTONE_TAB_OPEN.store(!open, Ordering::Relaxed);
            if !open {
                // One selected tab, as upstream: opening this closes the slot tab.
                SLOT_TAB_OPEN.store(false, Ordering::Relaxed);
                SLOT_TAB_SELECTED.store(usize::MAX, Ordering::Relaxed);
            }
            None
        }
        RedstoneTabPress::Button(id) => Some(id),
    }
}

/// `SetRedstoneStatePayload` on the server: the clicked element and state are
/// written into the block entity's saved configuration under upstream's
/// `redstoneConfig` -> `elements` -> `<element>` = `<STATE>` strings.
fn redstone_menu_button(_host: &mut dyn ServerHost, event: &mut mod_api::MenuButtonEvent<'_>) {
    let Some((index, state)) = redstone_button_target(event.context.id) else {
        return;
    };
    let Some(element) = REDSTONE_TAB_ELEMENTS.get(index) else {
        return;
    };
    let mut elements = match event.entity.nbt.get(&KEY_REDSTONE_CONFIG.into()) {
        Some(Tag::Compound(config)) => match config.get(&KEY_REDSTONE_ELEMENTS.into()) {
            Some(Tag::Compound(elements)) => elements.clone(),
            _ => Compound::new(),
        },
        _ => Compound::new(),
    };
    elements.insert(element.name().into(), Tag::String(state.name().into()));
    let mut config = Compound::new();
    config.insert(KEY_REDSTONE_ELEMENTS.into(), Tag::Compound(elements));
    event
        .entity
        .nbt
        .insert(KEY_REDSTONE_CONFIG.into(), Tag::Compound(config));
    // The data slot the panel draws from, set now: the next tick keeps it.
    let slot = 3 + index;
    if event.entity.data.len() > slot {
        event.entity.data[slot] = state.ordinal();
    }
}

/// The redstone tab of `RedstoneConfigGui` on the open machine screen: upstream's
/// 24 x 24 `SLOT_TAB` sprite at `leftPos - 24, topPos + 6` with the redstone icon,
/// and, when open, one row per element with its state bar.
fn draw_redstone_tab(
    host: &dyn ClientHost,
    event: &mut mod_api::ScreenDrawEvent<'_>,
    tab: [f32; 4],
) {
    let [x, y] = event.origin;
    let open = redstone_tab_open();
    // The rows' states, read before `draw` borrows the event.
    let states: Vec<RedstoneState> = (0..REDSTONE_TAB_ELEMENTS.len())
        .map(|index| {
            RedstoneState::from_ordinal(event.data.get(3 + index).copied().unwrap_or_default())
        })
        .collect();
    let draw = &mut *event.draw;
    let tab = [x + tab[0] + 2.0, y + tab[1]];
    let _ = draw.sprite(
        REDSTONE_TAB_SPRITE,
        [0.0, 0.0, REDSTONE_TAB_SIZE, REDSTONE_TAB_SIZE],
        [tab[0], tab[1], REDSTONE_TAB_SIZE, REDSTONE_TAB_SIZE],
        None,
    );
    if let Some(item) = item_key(host, "minecraft:redstone") {
        let _ = draw.item(item, [x - 19.0, y + tab[1] + 4.0], 16.0);
    }
    if !open {
        return;
    }
    for (index, element) in REDSTONE_TAB_ELEMENTS.iter().enumerate() {
        let rect = redstone_state_button(index, REDSTONE_TAB_ELEMENTS.len());
        let rect = [x + rect[0], y + rect[1], rect[2], rect[3]];
        draw.fill(rect, REDSTONE_BUTTON_FILL);
        if let Some(item) = item_key(host, element.icon()) {
            let _ = draw.item(item, [rect[0] - 20.0, rect[1]], 16.0);
        }
        draw.text(
            states[index].name(),
            [rect[0] + 4.0, rect[1] + 3.0],
            0xFFFF_FFFF,
            false,
        );
    }
}

/// The item key of `id`, if the item exists: the host resolves identifiers only
/// (`KeysHost::item_key`).
fn item_key(host: &dyn ClientHost, id: &str) -> Option<ItemKey> {
    let id = Identifier::parse(id).ok()?;
    host.item_key(&id)
}

/// The carried RebornCore tab sprite (`GuiSprites.SLOT_TAB`), renamed into this
/// mod's namespace like the other GUI sprites.
const REDSTONE_TAB_SPRITE: &str = "techreborn:gui/sprites/slot_tab";
/// `drawSlotTab`'s 24 x 24 sprite.
const REDSTONE_TAB_SIZE: f32 = 24.0;
/// `GuiBase`'s state bar fill, the not-hovered colour (`0x668b8b8b`); the hovered
/// shade is not carried (no cursor in `screen_draw`).
const REDSTONE_BUTTON_FILL: u32 = 0x668b_8b8b;

// ---------------------------------------------------------------------------
// Slot configuration (`SlotConfiguration` / `SlotConfigGui`)
// ---------------------------------------------------------------------------

/// Reset both tabs' GUI state when a machine menu opens: upstream selects one
/// tab at a time and clears the slot popup on `open`.
fn reset_tabs() {
    use std::sync::atomic::Ordering;
    REDSTONE_TAB_OPEN.store(false, Ordering::Relaxed);
    SLOT_TAB_OPEN.store(false, Ordering::Relaxed);
    SLOT_TAB_SELECTED.store(usize::MAX, Ordering::Relaxed);
}

/// The saved holder's key for `slot` (`SlotConfiguration.write`'s `slot_<i>`).
fn slot_key(slot: usize) -> Option<&'static str> {
    match slot {
        0 => Some("slot_0"),
        1 => Some("slot_1"),
        2 => Some("slot_2"),
        _ => None,
    }
}

/// The saved holder's key for `row`: upstream's `input` / `output` booleans.
fn row_key(row: usize) -> &'static str {
    if row == 0 { "input" } else { "output" }
}

/// Whether `slot`'s `row` (0 Auto Input, 1 Auto Output) is enabled in the saved
/// `slotConfig`; an unset holder reads on (the port's open default).
fn slot_lock(nbt: &Compound, slot: usize, row: usize) -> bool {
    let Some(key) = slot_key(slot) else {
        return true;
    };
    let Some(Tag::Compound(config)) = nbt.get(&KEY_SLOT_CONFIG.into()) else {
        return true;
    };
    let Some(Tag::Compound(holder)) = config.get(&key.into()) else {
        return true;
    };
    match holder.get(&row_key(row).into()) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => true,
    }
}

/// Write one automation bit under upstream's `slotConfig` -> `slot_<i>` -> key
/// shape, keeping the other slots and rows.
fn set_slot_lock(nbt: &mut Compound, slot: usize, row: usize, on: bool) {
    let Some(key) = slot_key(slot) else {
        return;
    };
    let mut config = match nbt.get(&KEY_SLOT_CONFIG.into()) {
        Some(Tag::Compound(config)) => config.clone(),
        _ => Compound::new(),
    };
    let mut holder = match config.get(&key.into()) {
        Some(Tag::Compound(holder)) => holder.clone(),
        _ => Compound::new(),
    };
    holder.insert(row_key(row).into(), Tag::Byte(if on { 1 } else { 0 }));
    config.insert(key.into(), Tag::Compound(holder));
    nbt.insert(KEY_SLOT_CONFIG.into(), Tag::Compound(config));
}

/// The lock mask the menu data slots carry, read from the saved `slotConfig`:
/// bit `slot * 2` is Auto Input, bit `slot * 2 + 1` Auto Output.
fn slot_mask(nbt: &Compound, slots: usize) -> i32 {
    let mut mask = 0;
    for slot in 0..slots {
        for row in 0..2 {
            if slot_lock(nbt, slot, row) {
                mask |= 1 << (slot * 2 + row);
            }
        }
    }
    mask
}

/// Whether the open screen's slot tab is open.
fn slot_tab_open() -> bool {
    SLOT_TAB_OPEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// The slot the slot tab's popup shows.
fn slot_tab_selected() -> Option<usize> {
    match SLOT_TAB_SELECTED.load(std::sync::atomic::Ordering::Relaxed) {
        usize::MAX => None,
        index => Some(index),
    }
}

/// The slot tab's press, applied: the tab toggles the panel (closing the redstone
/// one, as upstream has one selected tab), a slot button selects it and a toggle
/// bar answers the menu button id its press sends (`IoSavePayload`).
fn slot_config_screen_click(
    event: &mod_api::ScreenClickEvent<'_>,
    slots: usize,
    tab: [f32; 4],
) -> Option<i32> {
    use std::sync::atomic::Ordering;
    match slot_tab_press(event.at, slot_tab_open(), slot_tab_selected(), slots, tab)? {
        SlotTabPress::Toggle => {
            let open = slot_tab_open();
            SLOT_TAB_OPEN.store(!open, Ordering::Relaxed);
            if !open {
                REDSTONE_TAB_OPEN.store(false, Ordering::Relaxed);
            }
            SLOT_TAB_SELECTED.store(usize::MAX, Ordering::Relaxed);
            None
        }
        SlotTabPress::Select(index) => {
            SLOT_TAB_SELECTED.store(index, Ordering::Relaxed);
            None
        }
        SlotTabPress::Button(id) => Some(id),
    }
}

/// `IoSavePayload` on the server: the pressed slot's row flips in the saved
/// `slotConfig`, and the menu data slot the panel draws from is updated now.
fn slot_config_menu_button(event: &mut mod_api::MenuButtonEvent<'_>, slots: usize) {
    let Some((slot, row)) = slot_button_target(event.context.id, slots) else {
        return;
    };
    let on = !slot_lock(&event.entity.nbt, slot, row);
    set_slot_lock(&mut event.entity.nbt, slot, row, on);
    let mask = slot_mask(&event.entity.nbt, slots);
    if event.entity.data.len() > SLOT_CONFIG_DATA {
        event.entity.data[SLOT_CONFIG_DATA] = mask;
    }
}

/// `Container.canPlaceItem` on a mod container: a locked slot refuses every shared
/// insertion path (hoppers, droppers, `/loot insert`, the ITEMS capability); an
/// open slot keeps the container's default admission rule.
fn can_place_locked(event: &mod_api::CanPlaceItemEvent<'_>, slots: usize) -> Option<bool> {
    let slot = usize::try_from(event.slot).ok()?;
    if slot >= slots {
        return None;
    }
    (!slot_input_enabled(slot_mask(&event.entity.nbt, slots), slot)).then_some(false)
}

/// The slot tab of `SlotConfigGui` on the open machine screen: the carried tab
/// sprite below the redstone tab, and, when open, one button per machine slot
/// plus the selected slot's Auto Input / Auto Output bars.
fn draw_slot_config_tab(
    host: &dyn ClientHost,
    event: &mut mod_api::ScreenDrawEvent<'_>,
    slots: usize,
    tab: [f32; 4],
) {
    let [x, y] = event.origin;
    let open = slot_tab_open();
    let mask = event
        .data
        .get(SLOT_CONFIG_DATA)
        .copied()
        .unwrap_or_else(|| slot_config_default(slots));
    let selected = slot_tab_selected();
    let draw = &mut *event.draw;
    let tab = [x + tab[0] + 2.0, y + tab[1]];
    let _ = draw.sprite(
        REDSTONE_TAB_SPRITE,
        [0.0, 0.0, REDSTONE_TAB_SIZE, REDSTONE_TAB_SIZE],
        [tab[0], tab[1], REDSTONE_TAB_SIZE, REDSTONE_TAB_SIZE],
        None,
    );
    if let Some(item) = item_key(host, "techreborn:wrench") {
        let _ = draw.item(item, [x - 19.0, y + tab[1] + 4.0], 16.0);
    }
    if !open {
        return;
    }
    for index in 0..slots {
        let rect = slot_button(index);
        let rect = [x + rect[0], y + rect[1], rect[2], rect[3]];
        draw.fill(rect, SLOT_BUTTON_FILL);
        if selected == Some(index) {
            draw.fill(
                [rect[0] + 1.0, rect[1] + 1.0, rect[2] - 2.0, rect[3] - 2.0],
                SLOT_SELECTED_FILL,
            );
        }
        draw.text(
            &index.to_string(),
            [rect[0] + 5.0, rect[1] + 5.0],
            0xFFFF_FFFF,
            false,
        );
    }
    let Some(selected) = selected else {
        return;
    };
    for row in 0..2 {
        let rect = slot_toggle_button(row);
        let rect = [x + rect[0], y + rect[1], rect[2], rect[3]];
        let enabled = if row == 0 {
            slot_input_enabled(mask, selected)
        } else {
            slot_output_enabled(mask, selected)
        };
        draw.fill(
            rect,
            if enabled {
                SLOT_TOGGLE_ON_FILL
            } else {
                SLOT_TOGGLE_OFF_FILL
            },
        );
        draw.text(
            &format!("{} {}", row_key(row), if enabled { "ON" } else { "OFF" }),
            [rect[0] + 4.0, rect[1] + 3.0],
            0xFFFF_FFFF,
            false,
        );
    }
}

/// The slot tab's button fill and the selected-slot frame.
const SLOT_BUTTON_FILL: u32 = 0x668b_8b8b;
const SLOT_SELECTED_FILL: u32 = 0xAAFF_FFFF;
/// A toggle bar's fill: green when the bit is on, red when it is locked.
const SLOT_TOGGLE_ON_FILL: u32 = 0x6655_aa55;
const SLOT_TOGGLE_OFF_FILL: u32 = 0x66aa_5555;

// ---------------------------------------------------------------------------
// Block state, energy and level helpers
// ---------------------------------------------------------------------------

/// Write the machine's `active` state when it changed (`BlockMachineBase.setActive`).
fn set_active(host: &mut dyn ServerHost, pos: [i32; 3], active: bool) {
    let want = if active { "true" } else { "false" };
    if property_of(host, pos, "active").as_deref() != Some(want) {
        host.set_block_property(pos, "active", want);
    }
}

/// Property `key` of the block at `pos` in the level in place.
fn property_of(host: &dyn ServerHost, pos: [i32; 3], key: &str) -> Option<String> {
    let level = in_place_level(host)?;
    level.block_property(host, pos, key)
}

/// The block at `pos` in the level in place, as its id.
fn block_at(host: &dyn ServerHost, pos: [i32; 3]) -> Option<String> {
    let level = in_place_level(host)?;
    Some(level.block(host, pos)?.id(host))
}

/// The level the server ticks now: the only one whose block entities a capability reads.
fn in_place_level(host: &dyn ServerHost) -> Option<LevelRef> {
    host.levels()
        .list_levels()
        .into_iter()
        .find(|level| level.in_place(host))
}

/// The energy buffer of the block at `pos`, reached through `side`: its amount and capacity.
fn energy_of(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    side: Direction,
) -> Option<(i32, i32)> {
    let handler = level.capability(host, &ENERGY, pos, Some(side))?;
    let stored = i32::try_from(handler.amount(&mut *host)).unwrap_or(i32::MAX);
    let capacity = i32::try_from(handler.capacity(&mut *host)).unwrap_or(i32::MAX);
    Some((stored, capacity))
}

/// Move up to `limit` energy out of (a pull) or into (a push) the block at `pos` through
/// `side`, in a transaction, and answer with what really moved.
fn move_energy(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    side: Direction,
    limit: i32,
    pull: bool,
) -> i32 {
    let amount = u32::try_from(limit).unwrap_or(0);
    let moved = host
        .transaction(|host, tx| -> Result<u32, ()> {
            let Some(handler) = level.capability(&mut *host, &ENERGY, pos, Some(side)) else {
                return Ok(0);
            };
            Ok(if pull {
                handler.extract(&mut *host, tx, amount)
            } else {
                handler.insert(&mut *host, tx, amount)
            })
        })
        .unwrap_or(0);
    i32::try_from(moved).unwrap_or(i32::MAX)
}

fn neighbour(pos: [i32; 3], face: Direction) -> [i32; 3] {
    let [dx, dy, dz] = face.normal();
    [pos[0] + dx, pos[1] + dy, pos[2] + dz]
}

// ---------------------------------------------------------------------------
// The `/techreborn` harness commands
// ---------------------------------------------------------------------------

/// The buffer size of the block at `pos`, if it is one of the slice's.
fn capacity_of(block: &str) -> Option<i32> {
    match block {
        GENERATOR => Some(GENERATOR_CAPACITY),
        CABLE => Some(CABLE_CAPACITY),
        FURNACE => Some(FURNACE_CAPACITY),
        GRINDER => Some(GRINDER_CAPACITY),
        _ => None,
    }
}

/// The block's state, as `/techreborn info` prints it: the buffer, the machine state and the
/// slots, one line of `key=value` fields the harness parses.
fn readout(host: &mut dyn ServerHost, pos: [i32; 3]) -> String {
    let Some(block) = block_at(host, pos) else {
        return format!("Tech Reborn: {pos:?} is not a mod block entity.");
    };
    let Some(capacity) = capacity_of(&block) else {
        return format!("Tech Reborn: {pos:?} is a {block}.");
    };
    let Some(level) = in_place_level(host) else {
        return format!("Tech Reborn: {pos:?} is in no open level.");
    };
    let Some(entity) = host.block_entity(level, pos) else {
        return format!("Tech Reborn: {pos:?} is not a mod block entity.");
    };
    let data = entity.data(host).unwrap_or_default();
    let energy = be_int(&data, KEY_ENERGY).clamp(0, capacity);
    let (input, output) = {
        let items = &*host;
        let slot = |index: u32| {
            entity
                .item_slot(items, index)
                .ok()
                .flatten()
                .map_or_else(|| "empty".to_owned(), |stack| slot_text(items, &stack))
        };
        (slot(INPUT_SLOT as u32), slot(OUTPUT_SLOT as u32))
    };
    let battery = match block.as_str() {
        GENERATOR => battery_text(host, entity, GENERATOR_SLOTS - 1),
        FURNACE => battery_text(host, entity, FURNACE_BATTERY_SLOT),
        GRINDER => battery_text(host, entity, GRINDER_BATTERY_SLOT),
        _ => "none".to_owned(),
    };
    let slots = slots_of(&block);
    let slots_text = if slots == 0 {
        "none".to_owned()
    } else {
        slot_config_text(slot_mask(&data, slots), slots)
    };
    let upgrades = upgrades_text(host, entity, &block);
    format!(
        "Tech Reborn {block} at {pos:?}: energy={energy}/{capacity} active={} burn={}/{} cook={}/{} in={input} out={output} shock={} battery={battery} redstone={} slots={slots_text} covered={}{upgrades}",
        property_of(host, pos, "active").unwrap_or_else(|| "none".to_owned()),
        be_int(&data, KEY_BURN_TIME),
        be_int(&data, KEY_TOTAL_BURN),
        be_int(&data, KEY_COOK_TIME),
        be_int(&data, KEY_COOK_TOTAL),
        SHOCKS.load(std::sync::atomic::Ordering::Relaxed),
        redstone_text(&data),
        property_of(host, pos, "covered").unwrap_or_else(|| "none".to_owned()),
    )
}

/// The upgrade readback `/techreborn info` appends for a machine with upgrade
/// slots: ` upg=<filled slots> speed=<..> power=<..>` (`IUpgradeHandler`'s
/// multipliers from the carried overclocker). Empty for the blocks without them.
fn upgrades_text(host: &mut dyn ServerHost, entity: BlockEntityRef, block: &str) -> String {
    let first = match block {
        FURNACE | GRINDER => MENU_SLOTS,
        GENERATOR => GENERATOR_CONTAINER_SLOTS,
        _ => return String::new(),
    };
    let ids: Vec<Option<String>> = {
        let items = &*host;
        (0..UPGRADE_SLOTS)
            .map(|index| {
                entity
                    .item_slot(items, (first + index) as u32)
                    .ok()
                    .flatten()
                    .map(|stack| stack.item().id(items))
            })
            .collect()
    };
    let filled = ids.iter().filter(|id| id.is_some()).count();
    format!(" upg={filled} {}", upgrade_multipliers(&ids).text())
}

/// The slots of a block's container for the lock readout: the furnace's three,
/// the generator's two, none for the cable.
fn slots_of(block: &str) -> usize {
    match block {
        GENERATOR => GENERATOR_SLOTS,
        FURNACE => MENU_SLOTS,
        GRINDER => MENU_SLOTS,
        _ => 0,
    }
}

/// `/techreborn energy <pos> <amount>`: set a block's buffer, clamped to its capacity.
fn set_energy(host: &mut dyn ServerHost, pos: [i32; 3], amount: i32) -> String {
    let Some(block) = block_at(host, pos) else {
        return format!("{pos:?} is not a Tech Reborn block.");
    };
    let Some(capacity) = capacity_of(&block) else {
        return format!("{pos:?} is not a Tech Reborn block.");
    };
    let Some(level) = in_place_level(host) else {
        return format!("{pos:?} is in no open level.");
    };
    let Some(entity) = host.block_entity(level, pos) else {
        return format!("{pos:?} is not a Tech Reborn block.");
    };
    let amount = amount.clamp(0, capacity);
    let mut data = Compound::new();
    data.insert(KEY_ENERGY.into(), Tag::Int(amount));
    match entity.merge_data(host, data) {
        Ok(true) => format!("Tech Reborn at {pos:?}: {amount}/{capacity} E."),
        Ok(false) => format!("Tech Reborn at {pos:?}: still {amount}/{capacity} E."),
        Err(_) => format!("{pos:?} is not a Tech Reborn block."),
    }
}

fn slot_text(host: &dyn ServerHost, stack: &ItemStack) -> String {
    format!("{}x{}", stack.item().id(host), stack.count())
}

fn position_argument(value: Option<&CommandArgumentValue>) -> Option<[i32; 3]> {
    match value? {
        CommandArgumentValue::BlockPos(pos) => Some(*pos),
        _ => None,
    }
}

fn integer_argument(value: Option<&CommandArgumentValue>) -> Option<i32> {
    match value? {
        CommandArgumentValue::Integer(amount) => Some(*amount),
        _ => None,
    }
}

fn string_argument(value: Option<&CommandArgumentValue>) -> Option<&str> {
    match value? {
        CommandArgumentValue::String(text) => Some(text.as_str()),
        _ => None,
    }
}

fn feedback(host: &mut dyn ServerHost, line: &str) {
    let _ = host.commands().feedback(Text::literal(line));
}

// ---------------------------------------------------------------------------
// Saved-compound reads
// ---------------------------------------------------------------------------

fn be_int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

fn set_be_int(nbt: &mut Compound, key: &str, value: i32) {
    nbt.insert(key.into(), Tag::Int(value));
}

#[cfg(test)]
mod registration {
    use super::*;

    /// The engine refuses a package that attaches one Part type to one block twice, and
    /// [`Registrar::block_entity_part`] already puts the block half of a block-entity part on every
    /// block of its declared type (`expand_block_entity_parts`). This runs the port's own `register`
    /// through the SDK's registration path, so the assertion is the engine's own verdict: before
    /// the redundant `block_part` calls were removed it answered `Mod parts refused: … is attached
    /// to … twice`.
    #[test]
    fn the_engine_accepts_every_part_of_this_package() {
        let category = |_: &str| false;
        let position = |_: &str| None;
        let schema = mod_api::__private::RuleSchema {
            category: &category,
            position: &position,
            rule_count: 0,
        };
        let mods = vec![mod_api::ModEntry::new("techreborn", Box::new(Mod))];
        let refused =
            mod_api::__private::install_parts(&mods, &schema, |_: &DimensionSettings| false);
        assert!(
            refused.is_ok(),
            "the engine refuses this package: {refused:?}"
        );
    }
}
