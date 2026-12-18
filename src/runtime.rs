// Pure Tech Reborn slice-1 arithmetic (standalone crate lib, injected as
// `crate::game::techreborn`). No game access lives here: the solid fuel
// generator's burn, the copper cable's transfer plan and the electric
// furnace's cook step. Every number is upstream's (Tech Reborn 6.2.1,
// `src/main/java/techreborn/...`, read at commit 140bc0fc); see FINDINGS.md.
//
// The three blocks form the smallest closed energy loop Tech Reborn has:
// a generator that makes 10 E a tick out of a burnable item, a cable that
// moves at most 128 E a tick and buffers 512 E, and a machine that spends
// 1 E a tick to smelt a vanilla smelting recipe in the recipe's own ticks.
//
// Redstone control (`RedstoneConfiguration`) is the rule that gates a machine
// element: IGNORED runs regardless, ENABLED_ON only with a neighbour signal,
// ENABLED_OFF only without one.

/// `TechRebornConfig.solidFuelGeneratorMaxEnergy`'s default (`GeneratorMaxEnergy`).
pub const GENERATOR_CAPACITY: i32 = 10_000;
/// `TechRebornConfig.solidFuelGeneratorOutputAmount` (`GeneratorEnergyOutput`):
/// energy one burning tick adds.
pub const GENERATOR_OUTPUT: i32 = 10;
/// `TechRebornConfig.solidFuelGeneratorMaxOutput` (`GeneratorMaxOutput`): the
/// most one extract call takes out of the generator's buffer.
pub const GENERATOR_MAX_OUTPUT: i32 = 32;
/// `SolidFuelGeneratorBlockEntity.getItemBurnTime`: a fuel's smelting burn
/// time divided by four gives its generator burn ticks.
pub const BURN_TICKS_DIVISOR: u32 = 4;

/// `Cables.COPPER`: the transfer rate of one copper cable.
pub const CABLE_RATE: i32 = 128;
/// `CableBlockEntity`: the cable's own buffer is `transferRate * 4`.
pub const CABLE_CAPACITY: i32 = CABLE_RATE * 4;

/// `TechRebornConfig.electricFurnaceMaxEnergy` (`ElectricFurnaceMaxEnergy`).
pub const FURNACE_CAPACITY: i32 = 1_000;
/// `TechRebornConfig.electricFurnaceMaxInput` (`ElectricFurnaceInput`).
pub const FURNACE_MAX_INPUT: i32 = 32;
/// `ElectricFurnaceBlockEntity.EnergyPerTick`, times the default
/// `powerMultiplier` of 1.
pub const FURNACE_EU_PER_TICK: i32 = 1;

/// The fuel slot, as `SolidFuelGeneratorBlockEntity.getItemBurnTime` reads it:
/// the next item's smelting burn time without taking it, and the shrink that
/// takes one.
pub trait FuelSlot {
    /// The next fuel item's smelting burn time in ticks, if the slot is not empty.
    fn peek(&self) -> Option<u32>;
    /// `ItemStack.shrink(1)`, or the crafting remainder in its place.
    fn take(&mut self);
}

/// What one tick of the generator did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeneratorTick {
    /// Energy added to the buffer (`0` or [`GENERATOR_OUTPUT`]).
    pub energy_added: i32,
    /// Fuel items the tick took out of the slot.
    pub fuel_taken: u32,
}

/// The solid fuel generator's saved state, under upstream's keys (`energy`,
/// `BurnTime`, `TotalBurnTime`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Generator {
    /// Stored energy.
    pub energy: i32,
    /// Burning steps left (`BurnTime`).
    pub burn_time: i32,
    /// The steps the last loaded fuel gave (`TotalBurnTime`).
    pub total_burn: i32,
    /// The `active` block state.
    pub active: bool,
}

impl Generator {
    /// An empty generator.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The energy the buffer can still take.
    #[must_use]
    pub fn room(&self) -> i32 {
        GENERATOR_CAPACITY.saturating_sub(self.energy).max(0)
    }

    /// One server tick of `SolidFuelGeneratorBlockEntity.tick`, in its order:
    /// spend a burn step while the buffer has room for a whole one, then load
    /// the next fuel item when the steps run out (in the same tick).
    pub fn tick(&mut self, fuel: &mut impl FuelSlot) -> GeneratorTick {
        let mut tick = GeneratorTick::default();
        if self.room() >= GENERATOR_OUTPUT {
            if self.burn_time > 0 {
                self.burn_time -= 1;
                self.energy = (self.energy + GENERATOR_OUTPUT).min(GENERATOR_CAPACITY);
                tick.energy_added = GENERATOR_OUTPUT;
            }
        } else {
            self.update_state();
        }
        if self.burn_time == 0 {
            self.update_state();
            if let Some(ticks) = fuel.peek().map(burn_ticks).filter(|ticks| *ticks > 0) {
                fuel.take();
                tick.fuel_taken += 1;
                self.burn_time = ticks;
                self.total_burn = ticks;
                self.update_state();
            } else {
                self.total_burn = 0;
            }
        }
        tick
    }

    /// `updateState`: lit while steps are left and the buffer has any room.
    fn update_state(&mut self) {
        self.active = self.burn_time > 0 && self.room() > 0;
    }
}

/// The generator burn ticks one fuel item gives: `getItemBurnTime`'s
/// `burnTime / 4`, integer division as upstream's.
#[must_use]
pub fn burn_ticks(cooking_fuel_ticks: u32) -> i32 {
    (cooking_fuel_ticks / BURN_TICKS_DIVISOR) as i32
}

/// A block beside a cable, as the engine's energy helpers answer it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The face, 0..6 (`Direction`: down, up, north, south, west, east).
    pub face: u8,
    /// The block there takes energy through this side.
    pub can_insert: bool,
    /// The block there gives energy through this side.
    pub can_extract: bool,
    /// How much more energy that block takes.
    pub space: i32,
    /// How much energy that block holds.
    pub stored: i32,
}

/// What a block beside a cable is, as this port's own machines answer a
/// capability lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeighbourKind {
    /// The solid fuel generator: it only gives energy, and only while its
    /// POWER_IO element is active.
    Generator,
    /// The electric furnace: it only takes energy, and only while its
    /// POWER_IO element is active.
    Furnace,
    /// Any other block: judged by its energy capability alone.
    Other,
}

/// The `(can_insert, can_extract)` a cable reads from one neighbour.
///
/// Our machines answer from what they are, and `power_io_active` is the
/// machine's POWER_IO redstone element: `PowerAcceptorBlockEntity.getMaxInput`
/// and `getMaxExtract` answer 0 while it is inactive, so an inactive furnace
/// takes nothing and an inactive generator gives nothing.
/// Another mod's block is taken as willing wherever its energy capability has
/// room or contents (the capability has no per-side receive/extract flag at
/// this pin; the real move's answer corrects the accounting).
#[must_use]
pub fn neighbour_willingness(
    kind: NeighbourKind,
    power_io_active: bool,
    space: i32,
    stored: i32,
) -> (bool, bool) {
    match kind {
        NeighbourKind::Generator => (false, power_io_active),
        NeighbourKind::Furnace => (power_io_active, false),
        NeighbourKind::Other => (space > 0, stored > 0),
    }
}

/// One energy move a cable makes in its tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// Take `amount` from the block at `face` into the cable.
    Pull {
        /// The neighbour's face.
        face: u8,
        /// Energy moved.
        amount: i32,
    },
    /// Give `amount` from the cable to the block at `face`.
    Push {
        /// The neighbour's face.
        face: u8,
        /// Energy moved.
        amount: i32,
    },
}

/// What a cable does in one tick: its moves in order, and its energy after.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Pulls (face order), then pushes (face order).
    pub moves: Vec<Move>,
    /// The cable's energy once every move ran.
    pub energy_after: i32,
}

/// Plan one copper cable's tick, as `CableTickManager.handleCableTick` moves
/// energy for a one-cable network: pull into the buffer up to its free room,
/// then push out what it holds. Each neighbour gets at most the cable's
/// transfer rate and at most an even share of what is left to move, which is
/// upstream's `min(remaining / remainingTargets, transferRate)`.
#[must_use]
pub fn cable_plan(energy: i32, neighbours: &[Endpoint]) -> Plan {
    let mut current = clamp_energy(energy);
    let mut moves = Vec::new();
    // Pulls: what the buffer can still hold is this tick's budget.
    let mut budget = CABLE_CAPACITY - current;
    let providers: Vec<&Endpoint> = neighbours
        .iter()
        .filter(|endpoint| endpoint.can_extract && endpoint.stored > 0)
        .collect();
    for (index, endpoint) in providers.iter().enumerate() {
        let targets = (providers.len() - index) as i32;
        let asked = (budget / targets).clamp(0, CABLE_RATE);
        let moved = asked.min(endpoint.stored).max(0);
        if moved > 0 {
            current += moved;
            budget -= moved;
            moves.push(Move::Pull {
                face: endpoint.face,
                amount: moved,
            });
        }
    }
    // Pushes: what the cable holds is this tick's budget.
    let mut budget = current;
    let acceptors: Vec<&Endpoint> = neighbours
        .iter()
        .filter(|endpoint| endpoint.can_insert && endpoint.space > 0)
        .collect();
    for (index, endpoint) in acceptors.iter().enumerate() {
        let targets = (acceptors.len() - index) as i32;
        let asked = (budget / targets).clamp(0, CABLE_RATE);
        let moved = asked.min(endpoint.space).max(0);
        if moved > 0 {
            current -= moved;
            budget -= moved;
            moves.push(Move::Push {
                face: endpoint.face,
                amount: moved,
            });
        }
    }
    Plan {
        moves,
        energy_after: current,
    }
}

/// The most a planned move may really move: a pull is capped by the cable's
/// free room, a push by what the cable holds now (a neighbour may have given
/// less than the plan expected), so no energy is made from nothing.
#[must_use]
pub fn cable_move_limit(change: Move, energy: i32) -> i32 {
    let energy = energy.max(0);
    match change {
        Move::Pull { amount, .. } => amount.min(CABLE_CAPACITY.saturating_sub(energy).max(0)),
        Move::Push { amount, .. } => amount.min(energy),
    }
}

/// `energy` clamped into a cable buffer.
#[must_use]
pub fn clamp_energy(energy: i32) -> i32 {
    energy.clamp(0, CABLE_CAPACITY)
}

// ---------------------------------------------------------------------------
// The cable network
// ---------------------------------------------------------------------------

/// A neighbour of the cable network: which cable sees it, through which face,
/// and what it offers. Cables of the network are never endpoints - upstream's
/// `appendTargets` skips them - so every entry is a block outside the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolEndpoint {
    /// Index into the network's cable list.
    pub cable: usize,
    /// The cable's face towards the neighbour (vanilla direction order).
    pub face: u8,
    /// The neighbour takes energy through this side.
    pub can_insert: bool,
    /// The neighbour gives energy through this side.
    pub can_extract: bool,
    /// How much more the neighbour takes.
    pub space: i32,
    /// How much the neighbour holds.
    pub stored: i32,
}

/// One energy move the network makes in its tick: the endpoint (into the
/// endpoint slice) and how much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolMove {
    /// Index into the network's endpoint slice.
    pub endpoint: usize,
    /// Energy moved.
    pub amount: i32,
    /// A pull into the pool (`true`), or a push out of it (`false`).
    pub pull: bool,
}

/// What a cable network does in one tick: its moves in order, and its energy
/// after them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PoolPlan {
    /// Pulls (endpoint order), then pushes (endpoint order).
    pub moves: Vec<PoolMove>,
    /// The network's energy once every move ran.
    pub energy_after: i32,
}

/// The energy a network of `cables` cables can hold: each cable's buffer.
#[must_use]
pub fn pool_capacity(cables: usize) -> i32 {
    CABLE_CAPACITY.saturating_mul(i32::try_from(cables).unwrap_or(i32::MAX))
}

/// Plan one network tick, as `CableTickManager.handleCableTick` moves energy:
/// pool every cable's buffer, pull from the network's providers into the pooled
/// free room, push out of the pool, each target at most the transfer rate and
/// at most an even share of what is left - upstream's
/// `min(remaining / remainingTargets, transferRate)`.
#[must_use]
pub fn pool_plan(energies: &[i32], endpoints: &[PoolEndpoint]) -> PoolPlan {
    let capacity = pool_capacity(energies.len());
    let mut pool = energies
        .iter()
        .map(|energy| clamp_energy(*energy))
        .fold(0i32, i32::saturating_add)
        .clamp(0, capacity);
    let mut moves = Vec::new();
    // Pulls: the network's free room is the budget.
    let mut budget = capacity - pool;
    let providers: Vec<usize> = endpoints
        .iter()
        .enumerate()
        .filter(|(_, endpoint)| endpoint.can_extract && endpoint.stored > 0)
        .map(|(index, _)| index)
        .collect();
    for (index, endpoint) in providers.iter().enumerate() {
        let targets = (providers.len() - index) as i32;
        let asked = (budget / targets).clamp(0, CABLE_RATE);
        let moved = asked.min(endpoints[*endpoint].stored).max(0);
        if moved > 0 {
            pool = (pool + moved).min(capacity);
            budget -= moved;
            moves.push(PoolMove {
                endpoint: *endpoint,
                amount: moved,
                pull: true,
            });
        }
    }
    // Pushes: what the pool holds is the budget.
    let mut budget = pool;
    let acceptors: Vec<usize> = endpoints
        .iter()
        .enumerate()
        .filter(|(_, endpoint)| endpoint.can_insert && endpoint.space > 0)
        .map(|(index, _)| index)
        .collect();
    for (index, endpoint) in acceptors.iter().enumerate() {
        let targets = (acceptors.len() - index) as i32;
        let asked = (budget / targets).clamp(0, CABLE_RATE);
        let moved = asked.min(endpoints[*endpoint].space).max(0);
        if moved > 0 {
            pool -= moved;
            budget -= moved;
            moves.push(PoolMove {
                endpoint: *endpoint,
                amount: moved,
                pull: false,
            });
        }
    }
    PoolPlan {
        moves,
        energy_after: pool,
    }
}

/// Split `amount` evenly across `cables`, as upstream's loop does: each cable
/// takes what is left divided by the cables left, so the remainder goes to the
/// later cables and the shares always sum to `amount`.
#[must_use]
pub fn split_even(amount: i32, cables: usize) -> Vec<i32> {
    let mut shares = Vec::with_capacity(cables);
    let mut left = amount.max(0);
    let mut count = cables;
    for _ in 0..cables {
        if count == 0 {
            break;
        }
        let share = left / i32::try_from(count).unwrap_or(i32::MAX).max(1);
        shares.push(share);
        left -= share;
        count -= 1;
    }
    shares
}

/// The most a planned pooled move may really move: a pull is capped by the
/// network's free room, a push by what the pool holds now (a neighbour may have
/// given less than the plan expected), so no energy is made from nothing.
#[must_use]
pub fn pool_move_limit(change: PoolMove, energy: i32, capacity: i32) -> i32 {
    let energy = energy.max(0);
    if change.pull {
        change.amount.min(capacity.saturating_sub(energy).max(0))
    } else {
        change.amount.min(energy)
    }
}

// ---------------------------------------------------------------------------
// The generator's screen (`GuiGenerator` / `BuiltScreenHandler`)
// ---------------------------------------------------------------------------

/// The generator screen's width in GUI pixels (`GuiBase`'s 176).
pub const GENERATOR_SCREEN_WIDTH: f32 = 176.0;
/// The generator screen's height (`GuiBase`'s 166).
pub const GENERATOR_SCREEN_HEIGHT: f32 = 166.0;
/// The fuel slot, `fuelSlot(0, 80, 54)`.
pub const GENERATOR_FUEL_SLOT: [f32; 2] = [80.0, 54.0];
/// The battery slot, `energySlot(1, 8, 72)`.
pub const GENERATOR_BATTERY_SLOT: [f32; 2] = [8.0, 72.0];
/// The player inventory's first row and left column, `PlayerScreenHandlerBuilder
/// .inventory()` (8, 94); its hotbar is `hotbar(8, 152)`, [`HOTBAR_OFFSET`] below.
pub const GENERATOR_INVENTORY: [f32; 2] = [8.0, 94.0];
/// The hotbar's offset below the inventory's first row (`152 - 94`).
pub const HOTBAR_OFFSET: f32 = 58.0;
/// One slot's pitch in the player grid.
pub const SLOT_PITCH: f32 = 18.0;
/// The player inventory's rows above the hotbar.
pub const INVENTORY_ROWS: usize = 3;
/// The columns of the inventory rows and of the hotbar.
pub const INVENTORY_COLUMNS: usize = 9;
/// The block entity slots the generator's menu shows, container slots first.
pub const GENERATOR_CONTAINER_SLOTS: usize = 2;
/// Every block entity slot the generator's menu shows: the machine's two, then
/// the upgrade slots (`MachineBaseBlockEntity.getUpgradeSlotCount()`; the
/// generator's `createScreenHandler` calls `.blockEntity(this)`, which adds them
/// like every machine's menu builder does).
pub const GENERATOR_MENU_SLOTS: usize = GENERATOR_CONTAINER_SLOTS + UPGRADE_SLOTS;
/// The menu data slots the generator syncs: the energy, the burn steps left, the
/// last fuel's total (upstream's `syncEnergyValue` plus its two burn values), the
/// redstone tab's element states ([`REDSTONE_TAB_ELEMENTS`] order, as
/// [`RedstoneState::ordinal`]), then the slot tab's lock mask.
pub const GENERATOR_DATA_SLOTS: usize = 6;
/// The energy bar, `drawMultiEnergyBar(9, 19, ...)`: x, y, width and height.
pub const GENERATOR_ENERGY_BAR: [f32; 4] = [9.0, 19.0, 14.0, 50.0];
/// The energy bar's overlay height (`drawMultiEnergyBar`'s `barHeight`).
pub const ENERGY_BAR_FILL: f32 = 48.0;
/// The burn flame, `drawBurnBar(..., 81, 38)`: its top-left.
pub const GENERATOR_BURN_BAR: [f32; 2] = [81.0, 38.0];
/// The burn flame's side (`drawBurnBar`'s 13 x 13 blit).
pub const BURN_BAR_SIZE: f32 = 13.0;

/// Every block entity slot the generator's menu shows, in the menu's order:
/// the fuel slot, the battery slot, then the four upgrade slots. This is
/// `Screen.slots`, where `None` hides a slot; the player's 36 slots are laid
/// out by the screen's `inventory_x`/`inventory_y`, not listed here.
#[must_use]
pub fn generator_screen_slots() -> Vec<Option<[f32; 2]>> {
    let mut slots = vec![Some(GENERATOR_FUEL_SLOT), Some(GENERATOR_BATTERY_SLOT)];
    slots.extend((0..UPGRADE_SLOTS).map(|index| Some(upgrade_slot(index))));
    slots
}

/// Every slot frame the generator screen draws: the 2 container slots, then
/// the player's 27 main inventory slots and 9 hotbar slots
/// (`PlayerScreenHandlerBuilder.inventory()` and `hotbar()`).
#[must_use]
pub fn generator_frame_slots() -> Vec<[f32; 2]> {
    let mut frames = Vec::with_capacity(
        GENERATOR_CONTAINER_SLOTS + INVENTORY_ROWS * INVENTORY_COLUMNS + INVENTORY_COLUMNS,
    );
    frames.push(GENERATOR_FUEL_SLOT);
    frames.push(GENERATOR_BATTERY_SLOT);
    let [x, y] = GENERATOR_INVENTORY;
    for row in 0..INVENTORY_ROWS {
        for column in 0..INVENTORY_COLUMNS {
            frames.push([x + column as f32 * SLOT_PITCH, y + row as f32 * SLOT_PITCH]);
        }
    }
    for column in 0..INVENTORY_COLUMNS {
        frames.push([x + column as f32 * SLOT_PITCH, y + HOTBAR_OFFSET]);
    }
    frames
}

/// The lit height of the burn flame, `SolidFuelGeneratorBlockEntity
/// .getScaledBurnTime`: the share of the burn left, truncated as upstream's
/// `(int)` cast is, and none without a total burn.
#[must_use]
pub fn burn_bar_height(burn_time: i32, total_burn: i32, height: i32) -> i32 {
    if total_burn <= 0 || height <= 0 {
        return 0;
    }
    let burn = i64::from(burn_time.clamp(0, total_burn));
    (burn * i64::from(height) / i64::from(total_burn)) as i32
}

/// The filled height of the energy bar (`GuiBuilder.drawMultiEnergyBar`): the
/// stored share of the capacity, clamped to the bar.
#[must_use]
pub fn energy_bar_height(energy: i32, capacity: i32, height: i32) -> i32 {
    if capacity <= 0 || height <= 0 {
        return 0;
    }
    let energy = i64::from(energy.clamp(0, capacity));
    (energy * i64::from(height) / i64::from(capacity)) as i32
}

/// What the generator screen draws as bars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeneratorBars {
    /// The energy bar's fill, out of [`ENERGY_BAR_FILL`].
    pub energy: i32,
    /// The burn flame's lit height, out of [`BURN_BAR_SIZE`].
    pub burn: i32,
}

/// The bars from the menu's data slots, in the order the block entity syncs
/// them: `[energy, burn steps left, the last fuel's total]`. Missing slots
/// read 0.
#[must_use]
pub fn generator_bars(data: &[i32]) -> GeneratorBars {
    let value = |index: usize| data.get(index).copied().unwrap_or(0);
    GeneratorBars {
        energy: energy_bar_height(value(0), GENERATOR_CAPACITY, ENERGY_BAR_FILL as i32),
        burn: burn_bar_height(value(1), value(2), BURN_BAR_SIZE as i32),
    }
}

// ---------------------------------------------------------------------------
// The electric furnace's screen (`GuiElectricFurnace` / `BuiltScreenHandler`)
// ---------------------------------------------------------------------------

/// The electric furnace screen's width in GUI pixels (`GuiBase`'s 176).
pub const FURNACE_SCREEN_WIDTH: f32 = 176.0;
/// The electric furnace screen's height (`GuiBase`'s 166).
pub const FURNACE_SCREEN_HEIGHT: f32 = 166.0;
/// The input slot, `slot(0, 55, 45)`.
pub const FURNACE_INPUT_SLOT: [f32; 2] = [55.0, 45.0];
/// The output slot, `outputSlot(1, 101, 45)`.
pub const FURNACE_OUTPUT_SLOT: [f32; 2] = [101.0, 45.0];
/// The energy slot, `energySlot(2, 8, 72)`.
pub const FURNACE_BATTERY_SLOT: [f32; 2] = [8.0, 72.0];
/// The player inventory's first row and left column,
/// `PlayerScreenHandlerBuilder.inventory()` (8, 94).
pub const FURNACE_INVENTORY: [f32; 2] = [8.0, 94.0];
/// The block entity slots the furnace's menu shows, container slots first.
pub const FURNACE_CONTAINER_SLOTS: usize = 3;
/// Every block entity slot the furnace's menu shows: the machine's three, then
/// the upgrade slots (`MachineBaseBlockEntity.getUpgradeSlotCount()`).
pub const FURNACE_MENU_SLOTS: usize = FURNACE_CONTAINER_SLOTS + UPGRADE_SLOTS;
/// The menu data slots the furnace syncs: the energy, the cook time, its total
/// (upstream's `syncEnergyValue` plus the two `SyncedObjectTypes.INT`), the
/// redstone tab's element states ([`REDSTONE_TAB_ELEMENTS`] order, as
/// [`RedstoneState::ordinal`]), then the slot tab's lock mask.
pub const FURNACE_DATA_SLOTS: usize = 6;
/// The energy bar, `drawMultiEnergyBar(9, 19, ...)`: x, y, width and height.
pub const FURNACE_ENERGY_BAR: [f32; 4] = [9.0, 19.0, 14.0, 50.0];
/// The progress arrow, `drawProgressBar(..., 76, 48, ..., RIGHT)`: its top-left.
pub const FURNACE_PROGRESS_BAR: [f32; 2] = [76.0, 48.0];
/// The arrow's width (`ProgressDirection.RIGHT`'s 16).
pub const PROGRESS_BAR_WIDTH: f32 = 16.0;
/// The arrow's height (`ProgressDirection.RIGHT`'s 10).
pub const PROGRESS_BAR_HEIGHT: f32 = 10.0;
/// A slot frame's side (`GuiSprites.SLOT`'s 18 x 18).
pub const SLOT_FRAME_SIZE: f32 = 18.0;
/// The output slot frame's side (`GuiSprites.OUTPUT_SLOT`'s 26 x 26).
pub const OUTPUT_SLOT_SIZE: f32 = 26.0;

/// Every block entity slot the furnace's menu shows, in the menu's order:
/// the input, the output, the energy slot, then the four upgrade slots. This is
/// `Screen.slots`, where `None` hides a slot; the player's 36 slots are laid out
/// by the screen's `inventory_x`/`inventory_y`, not listed here.
#[must_use]
pub fn furnace_screen_slots() -> Vec<Option<[f32; 2]>> {
    let mut slots = vec![
        Some(FURNACE_INPUT_SLOT),
        Some(FURNACE_OUTPUT_SLOT),
        Some(FURNACE_BATTERY_SLOT),
    ];
    slots.extend((0..UPGRADE_SLOTS).map(|index| Some(upgrade_slot(index))));
    slots
}

/// The first upgrade slot's top-left: `UpgradeSlot` at x = -18, y = 12.
pub const UPGRADE_SLOT_FIRST: [f32; 2] = [-18.0, 12.0];
/// The pitch between two upgrade slots (`UpgradeSlot`'s 18).
pub const UPGRADE_SLOT_PITCH: f32 = 18.0;
/// The upgrades panel `GuiBuilder.drawUpgrades` draws at `leftPos - 24,
/// topPos + 6`: x, y, width and height of `GuiSprites.UPGRADES`.
pub const UPGRADES_PANEL: [f32; 4] = [-24.0, 6.0, 24.0, 81.0];

/// Upgrade slot `index`'s top-left, relative to the screen's top-left.
#[must_use]
pub fn upgrade_slot(index: usize) -> [f32; 2] {
    [
        UPGRADE_SLOT_FIRST[0],
        UPGRADE_SLOT_FIRST[1] + index as f32 * UPGRADE_SLOT_PITCH,
    ]
}

/// One slot frame the furnace screen draws: where its top-left goes and its
/// side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSlot {
    /// The frame's top-left, in GUI pixels.
    pub at: [f32; 2],
    /// The frame's side: [`SLOT_FRAME_SIZE`] for a slot, [`OUTPUT_SLOT_SIZE`]
    /// for the output slot.
    pub size: f32,
}

/// Every slot frame the furnace screen draws, at the top-left it is drawn at:
/// `GuiBase.drawSlot` draws an 18 x 18 frame at (x - 1, y - 1) and
/// `drawOutputSlot` a 26 x 26 one at (x - 5, y - 5). The input, output and
/// energy frames come first, then the player's 27 inventory and 9 hotbar ones.
#[must_use]
pub fn furnace_frame_slots() -> Vec<FrameSlot> {
    let slot = |at: [f32; 2]| FrameSlot {
        at: [at[0] - 1.0, at[1] - 1.0],
        size: SLOT_FRAME_SIZE,
    };
    let mut frames = Vec::with_capacity(
        FURNACE_CONTAINER_SLOTS + INVENTORY_ROWS * INVENTORY_COLUMNS + INVENTORY_COLUMNS,
    );
    frames.push(slot(FURNACE_INPUT_SLOT));
    frames.push(FrameSlot {
        at: [FURNACE_OUTPUT_SLOT[0] - 5.0, FURNACE_OUTPUT_SLOT[1] - 5.0],
        size: OUTPUT_SLOT_SIZE,
    });
    frames.push(slot(FURNACE_BATTERY_SLOT));
    let [x, y] = FURNACE_INVENTORY;
    for row in 0..INVENTORY_ROWS {
        for column in 0..INVENTORY_COLUMNS {
            frames.push(slot([
                x + column as f32 * SLOT_PITCH,
                y + row as f32 * SLOT_PITCH,
            ]));
        }
    }
    for column in 0..INVENTORY_COLUMNS {
        frames.push(slot([x + column as f32 * SLOT_PITCH, y + HOTBAR_OFFSET]));
    }
    frames
}

/// What the furnace screen draws as bars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FurnaceBars {
    /// The energy bar's fill, out of [`ENERGY_BAR_FILL`].
    pub energy: i32,
    /// The arrow's filled width, out of [`PROGRESS_BAR_WIDTH`].
    pub progress: i32,
}

/// The arrow's filled width: upstream's `getProgressScaled(100)` (the cook share
/// of its total as an integer percent) and then `drawProgressBar`'s
/// `(int) ((double) progress / (double) maxProgress * 16)`. The two truncations
/// are not one: 13 of 200 ticks is 6 %, which is 0 pixels.
#[must_use]
pub fn progress_bar_width(cook_time: i32, cook_total: i32) -> i32 {
    if cook_total <= 0 {
        return 0;
    }
    let cook = i64::from(cook_time.clamp(0, cook_total));
    let percent = cook * 100 / i64::from(cook_total);
    // Integer maths: truncating a non-negative double is what `/` does here.
    (percent * i64::from(PROGRESS_BAR_WIDTH as i32) / 100) as i32
}

/// The bars from the menu's data slots, in the order the block entity syncs
/// them: `[energy, cook time, cook total]`. Missing slots read 0.
#[must_use]
pub fn furnace_bars(data: &[i32]) -> FurnaceBars {
    let value = |index: usize| data.get(index).copied().unwrap_or(0);
    FurnaceBars {
        energy: energy_bar_height(value(0), FURNACE_CAPACITY, ENERGY_BAR_FILL as i32),
        progress: progress_bar_width(value(1), value(2)),
    }
}

/// The `facing` a machine takes when it is placed, as `BlockMachineBase`'s
/// `placer.getDirection().getOpposite()` gives it: the machine faces the
/// player, so a look along +Z (yaw 0, south) leaves it facing north.
#[must_use]
pub fn facing_for_yaw(yaw: f32) -> &'static str {
    match ((f64::from(yaw) / 90.0 + 0.5).floor() as i64 & 3) as u8 {
        0 => "north",
        1 => "east",
        2 => "south",
        _ => "west",
    }
}

/// `CableBlock.entityInside`: a bare cable holding energy hurts one living
/// entity for a single point and is emptied by it (`setEnergy(0)`).
pub const ELECTROCUTION_DAMAGE: f32 = 1.0;

/// The wooden plate (`TRContent.Plates.WOOD`) that covers a cable (`CableBlock`'s
/// `useWithoutItem`).
pub const WOOD_PLATE_ITEM: &str = "techreborn:wood_plate";
/// The wrench (`TRContent.WRENCH`) that strips a cable's cover back off.
pub const WRENCH_ITEM: &str = "techreborn:wrench";

/// What a held item does on a copper cable's `covered` state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverAction {
    /// Put the wooden plate on a bare cable (`COVERED = true`).
    PlaceCover,
    /// Strip the cover back off with the wrench (`COVERED = false`).
    RemoveCover,
}

/// What `held_item` does on a cable that is `covered`: a wooden plate covers
/// only a bare cable; a wrench removes only a cover; anything else changes
/// nothing. A covered cable never shocks.
#[must_use]
pub fn cover_action(held_item: &str, covered: bool) -> Option<CoverAction> {
    match (held_item, covered) {
        (WOOD_PLATE_ITEM, false) => Some(CoverAction::PlaceCover),
        (WRENCH_ITEM, true) => Some(CoverAction::RemoveCover),
        _ => None,
    }
}

/// Whether a cable holding `energy` shocks an entity inside it: only a bare
/// cable (not `covered`) with energy does; a cover shields it.
#[must_use]
pub fn cable_shocks(energy: i32, covered: bool) -> bool {
    !covered && energy > 0
}

/// The copper cable (`TRContent.Cables.COPPER`), the one carried block of the cable family.
pub const COPPER_CABLE: &str = "techreborn:copper_cable";

/// One of a cable's six sides, in vanilla's direction order (down, up, north,
/// south, west, east - `Direction.values()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CableFace {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl CableFace {
    /// Every face, in vanilla's direction order.
    pub const ALL: [CableFace; 6] = [
        CableFace::Down,
        CableFace::Up,
        CableFace::North,
        CableFace::South,
        CableFace::West,
        CableFace::East,
    ];

    /// The face's offset from its block.
    #[must_use]
    pub fn offset(self) -> [i32; 3] {
        match self {
            CableFace::Down => [0, -1, 0],
            CableFace::Up => [0, 1, 0],
            CableFace::North => [0, 0, -1],
            CableFace::South => [0, 0, 1],
            CableFace::West => [-1, 0, 0],
            CableFace::East => [1, 0, 0],
        }
    }

    /// The connection property's name on the pipe template (`ChorusPlantBlock`).
    #[must_use]
    pub fn property(self) -> &'static str {
        match self {
            CableFace::Down => "down",
            CableFace::Up => "up",
            CableFace::North => "north",
            CableFace::South => "south",
            CableFace::West => "west",
            CableFace::East => "east",
        }
    }
}

/// The state a copper cable takes when placed: which of its six sides join a
/// neighbour and whether it holds water.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CablePlacement {
    /// Per [`CableFace::ALL`], whether that side joins its neighbour.
    pub connections: [bool; 6],
    /// `WATERLOGGED`: the position held water and the cable keeps it.
    pub waterlogged: bool,
}

/// Whether a cable joins a neighbour, `pipe_connects`: the same block or a
/// member of the `connects_to` tag. The carried `#techreborn:cables` tag has one
/// member, the copper cable itself, so a neighbour joins exactly when it is the
/// same block.
#[must_use]
pub fn cable_connects(neighbour: Option<&str>) -> bool {
    neighbour == Some(COPPER_CABLE)
}

/// `CableBlock.getStateForPlacement` with `ChorusPlantBlock.getStateWithConnections`:
/// the cable holds the water it is placed in (`WATERLOGGED`) and joins every side
/// that holds a cable.
#[must_use]
pub fn cable_placement(water: bool, neighbours: [Option<&str>; 6]) -> CablePlacement {
    let mut connections = [false; 6];
    for (joins, neighbour) in connections.iter_mut().zip(neighbours) {
        *joins = cable_connects(neighbour);
    }
    CablePlacement {
        connections,
        waterlogged: water,
    }
}

/// What a removed cable leaves in its cell: the water it held, else nothing
/// (the engine's legacy-fluid answer does not see a mod block's `waterlogged`
/// property, measured in game, so `BlockPart::remove_block` answers for it).
#[must_use]
pub fn cable_removal(waterlogged: bool) -> Option<&'static str> {
    waterlogged.then_some("minecraft:water")
}

/// What one entity touching a cable does: the damage it takes and the cable's
/// energy afterwards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Electrocution {
    /// The damage the entity takes (`0` when it takes none).
    pub damage: f32,
    /// The cable's energy after the touch.
    pub energy_after: i32,
}

/// One entity's touch of a cable holding `energy`: a living entity is hurt for
/// [`ELECTROCUTION_DAMAGE`] and the cable is emptied; a non-living entity (or a
/// hurt the game refuses) leaves the energy where it was.
#[must_use]
pub fn electrocute(energy: i32, hurt_landed: bool) -> Electrocution {
    let energy = energy.max(0);
    if hurt_landed && energy > 0 {
        Electrocution {
            damage: ELECTROCUTION_DAMAGE,
            energy_after: 0,
        }
    } else {
        Electrocution {
            damage: 0.0,
            energy_after: energy,
        }
    }
}

// --- the battery slots (`PowerAcceptorBlockEntity.charge` / `discharge`) ---

/// The red cell battery's capacity (`TechRebornConfig.redCellBatteryMaxCharge`,
/// `BatteryItem.getEnergyCapacity`).
pub const BATTERY_CAPACITY: i32 = 10_000;
/// The battery's transfer rate both ways (`TechRebornConfig.redCellBatteryIORate`,
/// `RcEnergyTier.LOW`'s 32).
pub const BATTERY_IO_RATE: i32 = 32;

/// What one tick's battery move did: the energy moved and both sides afterwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatteryMove {
    /// Energy moved between the buffer and the battery.
    pub moved: i32,
    /// The machine buffer afterwards.
    pub buffer: i32,
    /// The battery afterwards.
    pub battery: i32,
}

/// `PowerAcceptorBlockEntity.charge(slot)`: the battery in the machine's slot gives the
/// buffer energy, at most what the buffer's free space, the machine's input cap, the
/// battery's own contents and its transfer rate allow.
#[must_use]
pub fn charge_from_battery(
    buffer: i32,
    capacity: i32,
    max_input: i32,
    battery: i32,
    battery_io: i32,
) -> BatteryMove {
    let buffer = buffer.max(0);
    let battery = battery.max(0);
    let moved = capacity
        .saturating_sub(buffer)
        .max(0)
        .min(max_input.max(0))
        .min(battery)
        .min(battery_io.max(0));
    BatteryMove {
        moved,
        buffer: buffer.saturating_add(moved),
        battery: battery - moved,
    }
}

/// `PowerAcceptorBlockEntity.discharge(slot)`: the machine's buffer fills the battery in the
/// slot, at most what the buffer holds, the machine's output cap, the battery's room and its
/// transfer rate allow.
#[must_use]
pub fn discharge_into_battery(
    buffer: i32,
    max_output: i32,
    battery: i32,
    battery_capacity: i32,
    battery_io: i32,
) -> BatteryMove {
    let buffer = buffer.max(0);
    let battery = battery.max(0);
    let moved = buffer
        .min(max_output.max(0))
        .min(battery_capacity.saturating_sub(battery).max(0))
        .min(battery_io.max(0));
    BatteryMove {
        moved,
        buffer: buffer - moved,
        battery: battery.saturating_add(moved),
    }
}

// --- redstone control (`RedstoneConfiguration`) --------------------------

/// `RedstoneConfiguration.State`: how a neighbour signal gates one machine element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RedstoneState {
    /// Runs whether or not a signal is present (the default).
    #[default]
    Ignored,
    /// Runs only while a neighbour powers the machine (`ENABLED_ON`).
    EnabledOn,
    /// Runs only while no neighbour powers the machine (`ENABLED_OFF`).
    EnabledOff,
}

impl RedstoneState {
    /// Every state, in the order the info line prints them.
    pub const ALL: [Self; 3] = [Self::Ignored, Self::EnabledOn, Self::EnabledOff];

    /// The state named `name` (case-insensitive), if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "ignored" => Some(Self::Ignored),
            "enabled_on" => Some(Self::EnabledOn),
            "enabled_off" => Some(Self::EnabledOff),
            _ => None,
        }
    }

    /// Upstream's serialized name (`StringRepresentable.getSerializedName`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Ignored => "IGNORED",
            Self::EnabledOn => "ENABLED_ON",
            Self::EnabledOff => "ENABLED_OFF",
        }
    }

    /// Where the state sits in [`Self::ALL`]: upstream's `ordinal()`, and the value the menu
    /// data slots carry to the screen.
    #[must_use]
    pub fn ordinal(self) -> i32 {
        match self {
            Self::Ignored => 0,
            Self::EnabledOn => 1,
            Self::EnabledOff => 2,
        }
    }

    /// The state at `ordinal`, IGNORED for a value outside [`Self::ALL`] (an unsynced slot
    /// reads 0).
    #[must_use]
    pub fn from_ordinal(ordinal: i32) -> Self {
        match ordinal {
            1 => Self::EnabledOn,
            2 => Self::EnabledOff,
            _ => Self::Ignored,
        }
    }
}

/// `RedstoneConfiguration.Element`: one machine function a neighbour signal can gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedstoneElement {
    /// Item automation in and out (hoppers).
    ItemIo,
    /// Energy in and out, the battery slots included.
    PowerIo,
    /// Fluid automation in and out.
    FluidIo,
    /// The machine's own recipe processing.
    RecipeProcessing,
}

impl RedstoneElement {
    /// Every element, in the order the info line prints them.
    pub const ALL: [Self; 4] = [
        Self::ItemIo,
        Self::PowerIo,
        Self::FluidIo,
        Self::RecipeProcessing,
    ];

    /// The element named `name` (upstream's serialized name), if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "item_io" => Some(Self::ItemIo),
            "power_io" => Some(Self::PowerIo),
            "fluid_io" => Some(Self::FluidIo),
            "recipe_processing" => Some(Self::RecipeProcessing),
            _ => None,
        }
    }

    /// Upstream's serialized name (`StringRepresentable.getSerializedName`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::ItemIo => "item_io",
            Self::PowerIo => "power_io",
            Self::FluidIo => "fluid_io",
            Self::RecipeProcessing => "recipe_processing",
        }
    }

    /// The item upstream draws for the element (`Element.icon()`): the tab and row icon.
    /// Tech Reborn swaps the power element's default for its own battery
    /// (`RedstoneConfiguration.powerStack`).
    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            Self::ItemIo => "minecraft:hopper",
            Self::PowerIo => "techreborn:red_cell_battery",
            Self::FluidIo => "minecraft:bucket",
            Self::RecipeProcessing => "minecraft:crafting_table",
        }
    }
}

/// `RedstoneConfiguration.isActive(element, blockEntity)`: whether the element may run
/// now. `IGNORED` runs regardless; the other two compare the state with the neighbour
/// signal the machine reads (`Level.hasNeighborSignal`).
#[must_use]
pub fn element_active(state: RedstoneState, has_redstone_power: bool) -> bool {
    match state {
        RedstoneState::Ignored => true,
        RedstoneState::EnabledOn => has_redstone_power,
        RedstoneState::EnabledOff => !has_redstone_power,
    }
}

// --- the machine screen's redstone tab (`RedstoneConfigGui`) --------------

/// The elements a machine's redstone tab lists: `MachineBaseBlockEntity.getRedstoneElements`
/// is `RedstoneConfiguration.getValidElements`, and these two machines have one item
/// container and one energy buffer - item_io then power_io, upstream's `Element.ELEMENTS`
/// order.
pub const REDSTONE_TAB_ELEMENTS: [RedstoneElement; 2] =
    [RedstoneElement::ItemIo, RedstoneElement::PowerIo];

/// The tab button's rect, relative to the screen's top-left: `GuiBuilder.drawSlotTab` draws
/// its 24 x 24 sprite at `leftPos - 24, topPos + 6`, and `GuiBase` hit-tests
/// `(-26, 6, 24, 23)`.
pub const REDSTONE_TAB_BUTTON: [f32; 4] = [-26.0, 6.0, 24.0, 23.0];

/// How far `GuiBase` pushes the tab strip down when the machine shows the
/// upgrades panel: `offset = upgrades ? 86 : 6`, so the tabs start 86 below
/// their base and the panel is above them.
pub const UPGRADES_TAB_OFFSET: f32 = 86.0;

/// `tab` moved below the upgrades panel: the furnace's tab strip.
#[must_use]
pub fn below_upgrades(tab: [f32; 4]) -> [f32; 4] {
    [tab[0], tab[1] + UPGRADES_TAB_OFFSET, tab[2], tab[3]]
}

/// The open tab's first row, relative to the screen's top-left. Upstream draws the rows at
/// (10, 100), over the player's slots; the pin sends a press over a slot to the slot, not to
/// the mod (`native_screen_press` refuses it), so the port keeps the rows above the machine
/// slots, where a press reaches `screen_click`.
pub const REDSTONE_ROWS: [f32; 2] = [15.0, 10.0];

/// A state button's size: `RedstoneConfigGui` fills `x+91, y+i*spread-2` by 63 x 15.
pub const REDSTONE_STATE_BUTTON: [f32; 2] = [63.0, 15.0];

/// The row spacing: `RedstoneConfigGui` uses 27 for three elements, 18 otherwise.
#[must_use]
pub fn redstone_row_spread(count: usize) -> f32 {
    if count == 3 { 27.0 } else { 18.0 }
}

/// Row `index`'s state button rect, relative to the screen's top-left (upstream's
/// `x+91, y+i*spread-2` with the row origin at [`REDSTONE_ROWS`]).
#[must_use]
pub fn redstone_state_button(index: usize, count: usize) -> [f32; 4] {
    [
        REDSTONE_ROWS[0] + 91.0,
        REDSTONE_ROWS[1] + index as f32 * redstone_row_spread(count) - 2.0,
        REDSTONE_STATE_BUTTON[0],
        REDSTONE_STATE_BUTTON[1],
    ]
}

/// Upstream's `withinBounds`: strictly inside the rect on both axes (the edges are out).
fn within(rect: [f32; 4], at: [f32; 2]) -> bool {
    at[0] > rect[0] && at[0] < rect[0] + rect[2] && at[1] > rect[1] && at[1] < rect[1] + rect[3]
}

/// Whether `at` is on the tab button ([`REDSTONE_TAB_BUTTON`]).
#[must_use]
pub fn redstone_tab_hit(at: [f32; 2], tab: [f32; 4]) -> bool {
    within(tab, at)
}

/// The row whose state button holds `at`, if any.
#[must_use]
pub fn redstone_state_hit(at: [f32; 2], count: usize) -> Option<usize> {
    (0..count).find(|&index| within(redstone_state_button(index, count), at))
}

/// The next state a press cycles to: `State.values()[ordinal + 1]`, wrapping
/// (`RedstoneConfigGui.click`).
#[must_use]
pub fn next_redstone_state(state: RedstoneState) -> RedstoneState {
    let count = RedstoneState::ALL.len() as i32;
    RedstoneState::from_ordinal((state.ordinal() + 1) % count)
}

/// What a press on the redstone tab area does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedstoneTabPress {
    /// Open or close the panel. Upstream keeps it in the GUI: nothing is sent.
    Toggle,
    /// The menu button id to send: the clicked element and its next state
    /// (`SetRedstoneStatePayload`).
    Button(i32),
}

/// A press at `at` (relative to the screen's top-left), with `states` the element states
/// the menu data slots carry (`states[i]` is element i's [`RedstoneState::ordinal`]) and
/// the panel `open`: the tab toggles, an open panel's state button sends the next state,
/// anything else does nothing.
#[must_use]
pub fn redstone_tab_press(
    at: [f32; 2],
    states: &[i32],
    open: bool,
    tab: [f32; 4],
) -> Option<RedstoneTabPress> {
    if redstone_tab_hit(at, tab) {
        return Some(RedstoneTabPress::Toggle);
    }
    if !open {
        return None;
    }
    let index = redstone_state_hit(at, REDSTONE_TAB_ELEMENTS.len())?;
    let state = RedstoneState::from_ordinal(states.get(index).copied().unwrap_or(0));
    Some(RedstoneTabPress::Button(redstone_button_id(
        index,
        next_redstone_state(state),
    )))
}

/// The menu button id a state press sends: one past `index * 3 + state.ordinal()`, so 0 is
/// never a row's button.
#[must_use]
pub fn redstone_button_id(index: usize, state: RedstoneState) -> i32 {
    1 + index as i32 * RedstoneState::ALL.len() as i32 + state.ordinal()
}

/// The row and state a menu button id names, if it is one of [`redstone_button_id`]'s.
#[must_use]
pub fn redstone_button_target(id: i32) -> Option<(usize, RedstoneState)> {
    let id = id.checked_sub(1).filter(|id| *id >= 0)?;
    let per_row = RedstoneState::ALL.len() as i32;
    let index = usize::try_from(id / per_row).ok()?;
    if index >= REDSTONE_TAB_ELEMENTS.len() {
        return None;
    }
    Some((index, RedstoneState::from_ordinal(id % per_row)))
}

// --- the machine screen's slot-configuration tab (`SlotConfigGui`) --------

/// The tab button's rect: the second enabled tab, `GuiBase` stacking enabled tabs
/// 24 apart below the redstone tab (the port shipped redstone first, so it keeps
/// the top slot - a tab-order deviation from upstream's Slot-first `GuiTab.TABS`).
pub const SLOT_TAB_BUTTON: [f32; 4] = [-26.0, 30.0, 24.0, 23.0];

/// The first slot button's top-left. Upstream presses the machine's real slot;
/// the pin sends a press over a slot to the slot (`native_screen_press` refuses
/// it), so the selector is drawn in the top band where a press reaches the mod -
/// the same forced layout deviation as the redstone rows.
pub const SLOT_BUTTONS: [f32; 2] = [10.0, 10.0];
/// The pitch between two slot buttons.
pub const SLOT_BUTTON_PITCH: f32 = 20.0;
/// A slot button's side.
pub const SLOT_BUTTON_SIZE: f32 = 18.0;

/// A toggle bar's size: the redstone state bar's 63 x 15.
pub const SLOT_TOGGLE_BUTTON: [f32; 2] = [63.0, 15.0];
/// The toggle bars' left edge.
pub const SLOT_TOGGLE_X: f32 = 101.0;
/// The toggle bars' row tops: Auto Input, then Auto Output.
pub const SLOT_TOGGLE_ROWS: [f32; 2] = [8.0, 26.0];

/// The bits one slot takes in the lock mask: Auto Input, then Auto Output.
pub const SLOT_BITS: u32 = 2;

/// The menu button ids' base: above the redstone tab's ids (`redstone_button_id`
/// is `1 + index * 3 + ordinal`, at most 6 for two elements), so one menu listener
/// tells the two tabs' buttons apart.
pub const SLOT_BUTTON_BASE: i32 = 100;

/// A machine's default lock mask: every slot's input and output open. Upstream's
/// `SlotConfigHolder` starts both closed, but the pin's static `ModContainer`
/// face lists are the per-side gate this substitutes for, so the port starts
/// open and a toggle only closes (a recorded deviation).
#[must_use]
pub fn slot_config_default(slots: usize) -> i32 {
    let bits = SLOT_BITS * u32::try_from(slots).unwrap_or(u32::MAX);
    if bits >= i32::BITS {
        i32::MAX
    } else {
        (1 << bits) - 1
    }
}

/// The bit of `slot`'s `row` in the lock mask, if the mask has it.
fn slot_bit(slot: usize, row: usize) -> Option<u32> {
    let bit = u32::try_from(slot)
        .ok()?
        .checked_mul(SLOT_BITS)?
        .checked_add(u32::try_from(row).ok()?)?;
    (bit < u32::BITS).then_some(bit)
}

/// Whether `slot`'s Auto Input is on in `mask` (`SlotConfigHolder.autoInput`).
#[must_use]
pub fn slot_input_enabled(mask: i32, slot: usize) -> bool {
    slot_bit(slot, 0).is_some_and(|bit| mask & (1 << bit) != 0)
}

/// Whether `slot`'s Auto Output is on in `mask` (`SlotConfigHolder.autoOutput`).
#[must_use]
pub fn slot_output_enabled(mask: i32, slot: usize) -> bool {
    slot_bit(slot, 1).is_some_and(|bit| mask & (1 << bit) != 0)
}

/// `mask` with `slot`'s `row` flipped: `SlotConfigPopupElement.updateCheckBox`
/// (`setInput(!autoInput())`, `setOutput(!autoOutput())`).
#[must_use]
pub fn toggle_slot_lock(mask: i32, slot: usize, row: usize) -> i32 {
    slot_bit(slot, row).map_or(mask, |bit| mask ^ (1 << bit))
}

/// Slot `index`'s button rect, relative to the screen's top-left.
#[must_use]
pub fn slot_button(index: usize) -> [f32; 4] {
    [
        SLOT_BUTTONS[0],
        SLOT_BUTTONS[1] + index as f32 * SLOT_BUTTON_PITCH,
        SLOT_BUTTON_SIZE,
        SLOT_BUTTON_SIZE,
    ]
}

/// Toggle `row`'s bar rect (0 Auto Input, 1 Auto Output), relative to the
/// screen's top-left.
#[must_use]
pub fn slot_toggle_button(row: usize) -> [f32; 4] {
    [
        SLOT_TOGGLE_X,
        SLOT_TOGGLE_ROWS
            .get(row)
            .copied()
            .unwrap_or(SLOT_TOGGLE_ROWS[0]),
        SLOT_TOGGLE_BUTTON[0],
        SLOT_TOGGLE_BUTTON[1],
    ]
}

/// What a press on the slot tab area does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotTabPress {
    /// Open or close the panel. Upstream keeps it in the GUI: nothing is sent.
    Toggle,
    /// Select the slot whose popup shows (upstream selects the pressed slot).
    Select(usize),
    /// The menu button id to send: the selected slot's toggled row
    /// (`IoSavePayload`).
    Button(i32),
}

/// A press at `at` (relative to the screen's top-left), with the panel `open`,
/// the `selected` slot and the machine's `slots`: the tab toggles, an open
/// panel's slot button selects it, and a toggle bar sends its row for the
/// selected slot.
#[must_use]
pub fn slot_tab_press(
    at: [f32; 2],
    open: bool,
    selected: Option<usize>,
    slots: usize,
    tab: [f32; 4],
) -> Option<SlotTabPress> {
    if within(tab, at) {
        return Some(SlotTabPress::Toggle);
    }
    if !open {
        return None;
    }
    if let Some(index) = (0..slots).find(|&index| within(slot_button(index), at)) {
        return Some(SlotTabPress::Select(index));
    }
    let selected = selected?;
    let row = (0..2).find(|&row| within(slot_toggle_button(row), at))?;
    Some(SlotTabPress::Button(slot_button_id(selected, row)))
}

/// The menu button id a toggle press sends: [`SLOT_BUTTON_BASE`] plus
/// `slot * 2 + row`, so no id collides with the redstone tab's.
#[must_use]
pub fn slot_button_id(slot: usize, row: usize) -> i32 {
    i32::try_from(slot.saturating_mul(2).saturating_add(row))
        .map_or(i32::MAX, |id| id.saturating_add(SLOT_BUTTON_BASE))
}

/// The slot and row a menu button id names, if it is one of [`slot_button_id`]'s
/// on a machine with `slots` slots.
#[must_use]
pub fn slot_button_target(id: i32, slots: usize) -> Option<(usize, usize)> {
    let id = usize::try_from(id.checked_sub(SLOT_BUTTON_BASE)?).ok()?;
    let slot = id / 2;
    (slot < slots).then_some((slot, id % 2))
}

/// The lock states as `/techreborn info` prints them: `0:in=on,out=off;1:...`.
#[must_use]
pub fn slot_config_text(mask: i32, slots: usize) -> String {
    (0..slots)
        .map(|slot| {
            format!(
                "{slot}:in={},out={}",
                on_off(slot_input_enabled(mask, slot)),
                on_off(slot_output_enabled(mask, slot))
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// `on`/`off`, the lock text's words.
fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

// --- the machine's upgrade handler (`IUpgradeable` / `IUpgradeHandler`) ---

/// The upgrade slots a machine's menu carries (`MachineBaseBlockEntity.getUpgradeSlotCount()`).
pub const UPGRADE_SLOTS: usize = 4;

/// The overclocker upgrade item (`TRContent.Upgrades.OVERCLOCKER`).
pub const OVERCLOCKER_ITEM: &str = "techreborn:overclocker_upgrade";

/// One overclocker's speed addition (`TechRebornConfig.overclockerSpeed`, 0.25).
pub const OVERCLOCKER_SPEED: f64 = 0.25;

/// One overclocker's power addition (`TechRebornConfig.overclockerPower`, 0.75):
/// `addPowerMultiplier` multiplies by `1 + amount`.
pub const OVERCLOCKER_POWER: f64 = 0.75;

/// The speed multiplier's cap (`MachineBaseBlockEntity.SPEED_CAP`).
pub const SPEED_CAP: f64 = 0.99;

/// A machine's upgrade multipliers, as `IUpgradeHandler` keeps them: the speed
/// is additive and capped, the power multiplicative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpgradeMultipliers {
    /// The speed addition (`getSpeedMultiplier`): a cook takes `1 - speed` of the recipe's ticks.
    pub speed: f64,
    /// The power factor (`getPowerMultiplier`): what one tick of work costs.
    pub power: f64,
}

impl Default for UpgradeMultipliers {
    fn default() -> Self {
        Self::none()
    }
}

impl UpgradeMultipliers {
    /// No upgrade applied: `resetSpeedMultiplier` (0) and `resetPowerMultiplier` (1).
    #[must_use]
    pub fn none() -> Self {
        Self {
            speed: 0.0,
            power: 1.0,
        }
    }

    /// `n` overclockers applied in order: `addSpeedMultiplier(0.25)` capped at
    /// [`SPEED_CAP`], `addPowerMultiplier(0.75)` multiplying by 1.75 each.
    #[must_use]
    pub fn of_overclockers(n: usize) -> Self {
        let mut multipliers = Self::none();
        for _ in 0..n {
            multipliers.speed = (multipliers.speed + OVERCLOCKER_SPEED).min(SPEED_CAP);
            multipliers.power *= 1.0 + OVERCLOCKER_POWER;
        }
        multipliers
    }

    /// `ElectricFurnaceBlockEntity.updateCurrentRecipe`'s `cookTimeTotal`:
    /// `max((int) (cookingTime * (1 - speed)), 1)`.
    #[must_use]
    pub fn cook_total(self, recipe_ticks: u32) -> i32 {
        let scaled = f64::from(recipe_ticks) * (1.0 - self.speed);
        (scaled as i32).max(1)
    }

    /// `IUpgradeHandler.getEuPerTick` on `base`: `(long) (base * power)`, truncated.
    #[must_use]
    pub fn energy_per_tick(self, base: i32) -> i32 {
        (f64::from(base) * self.power) as i32
    }

    /// The `/techreborn info` readback, two decimals.
    #[must_use]
    pub fn text(self) -> String {
        format!("speed={:.2} power={:.2}", self.speed, self.power)
    }
}

/// The upgrade multipliers of a machine whose upgrade slots hold `items` (each
/// slot's item id): only the carried overclocker counts.
#[must_use]
pub fn upgrade_multipliers(items: &[Option<String>]) -> UpgradeMultipliers {
    let overclockers = items
        .iter()
        .filter(|item| item.as_deref() == Some(OVERCLOCKER_ITEM))
        .count();
    UpgradeMultipliers::of_overclockers(overclockers)
}

/// Whether an upgrade slot takes `item`: `UpgradeSlot.mayPlace` asks
/// `stack.getItem() instanceof IUpgrade`, and the carried upgrade is the
/// overclocker.
#[must_use]
pub fn upgrade_may_place(item: &str) -> bool {
    item == OVERCLOCKER_ITEM
}

/// `TechRebornConfig.grinderMaxEnergy` (`GrinderMaxEnergy`): the grinder's buffer.
pub const GRINDER_CAPACITY: i32 = 1_000;
/// `TechRebornConfig.grinderMaxInput` (`GrinderInput`): the most one insert call takes.
pub const GRINDER_MAX_INPUT: i32 = 32;

/// The numbers a Tech Reborn machine recipe carries: its JSON's `power` (the
/// EU a tick at power multiplier 1) and `time` (the ticks at speed 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachineRecipe {
    /// The recipe's EU/t base (`RebornRecipe.power`).
    pub power: i32,
    /// The recipe's ticks (`RebornRecipe.time`).
    pub time: u32,
}

/// The grinder's saved state (`energy`; upstream's `currentTickTime` and
/// `currentNeededTicks` live as long as the block entity).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grinder {
    /// Stored energy.
    pub energy: i32,
    /// Ticks ground of the current recipe.
    pub cook_time: i32,
    /// The current recipe's total ticks.
    pub cook_total: i32,
    /// The `active` block state: a recipe is current.
    pub active: bool,
}

/// What one tick of the grinder did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GrinderStep {
    /// Energy spent this tick: `0`, or the up-to-date EU/t.
    pub energy_used: i32,
    /// Whether one input item became the output this tick.
    pub craft: bool,
}

/// One server tick of `GrinderBlockEntity.tick` (`RecipeCrafter.updateEntity`):
/// spend EU/t on progress while the recipe is current, and craft once the
/// progress reaches the (upgrade-scaled) total.
///
/// `recipe` is the matching `techreborn:grinder` recipe's numbers (`None` when
/// the input matches none), `output_fits` is `canFitOutput`: the result is
/// empty, or the same item with room for it, and `upgrades` is the machine's
/// upgrade handler: its speed shortens the cook, its power raises what a tick
/// costs.
#[must_use]
pub fn grinder_tick(
    grinder: &mut Grinder,
    has_input: bool,
    recipe: Option<MachineRecipe>,
    output_fits: bool,
    upgrades: UpgradeMultipliers,
) -> GrinderStep {
    let mut step = GrinderStep::default();
    let Some(recipe) = recipe.filter(|_| has_input && output_fits) else {
        // `resetCrafter`: no input, no matching recipe, or no room for the result.
        grinder.cook_time = 0;
        grinder.cook_total = 0;
        grinder.active = false;
        return step;
    };
    grinder.cook_total = upgrades.cook_total(recipe.time);
    grinder.active = true;
    let eu_per_tick = upgrades.energy_per_tick(recipe.power);
    if grinder.cook_time >= grinder.cook_total {
        // `completeCraft`: the output goes in and the next item starts at zero.
        step.craft = true;
        grinder.cook_time = 0;
    } else if grinder.energy >= eu_per_tick {
        // `progressCraft`: `tryUseExact` needs the whole EU/t.
        grinder.energy -= eu_per_tick;
        step.energy_used = eu_per_tick;
        grinder.cook_time += 1;
    }
    step
}

/// The electric furnace's saved state (`energy`, and upstream's `cookTime` /
/// `cookTimeTotal`, which are not saved but live as long as the entity).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Furnace {
    /// Stored energy.
    pub energy: i32,
    /// Ticks cooked of the current recipe.
    pub cook_time: i32,
    /// The current recipe's total ticks.
    pub cook_total: i32,
    /// The `active` block state: a recipe is current.
    pub active: bool,
}

/// What one tick of the furnace did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FurnaceStep {
    /// Energy spent this tick: `0`, or the up-to-date EU/t.
    pub energy_used: i32,
    /// Whether one input item becomes the output this tick.
    pub craft: bool,
}

/// One server tick of `ElectricFurnaceBlockEntity.tick`.
///
/// `recipe_ticks` is the vanilla smelting recipe's `cookingtime` for the
/// input (`None` when nothing in the slot smelts), `output_fits` is
/// `canAcceptOutput`: the result is empty, or the same item with room for it,
/// and `upgrades` is the machine's upgrade handler: its speed shortens the cook,
/// its power raises what a tick costs.
#[must_use]
pub fn furnace_tick(
    furnace: &mut Furnace,
    has_input: bool,
    recipe_ticks: Option<u32>,
    output_fits: bool,
    upgrades: UpgradeMultipliers,
) -> FurnaceStep {
    let mut step = FurnaceStep::default();
    let Some(ticks) = recipe_ticks.filter(|_| has_input && output_fits) else {
        // `resetCrafter`: no input, nothing to smelt, or no room for the result.
        furnace.cook_time = 0;
        furnace.cook_total = 0;
        furnace.active = false;
        return step;
    };
    furnace.cook_total = upgrades.cook_total(ticks);
    furnace.active = true;
    let eu_per_tick = upgrades.energy_per_tick(FURNACE_EU_PER_TICK);
    if furnace.cook_time >= furnace.cook_total {
        // The crafting tick spends nothing, and `updateCurrentRecipe` after it
        // starts the next item at zero.
        step.craft = true;
        furnace.cook_time = 0;
    } else if furnace.energy > eu_per_tick {
        furnace.energy -= eu_per_tick;
        step.energy_used = eu_per_tick;
        furnace.cook_time += 1;
    }
    step
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fuel slot over a list of smelting burn times.
    struct FakeFuel {
        items: Vec<u32>,
    }

    impl FakeFuel {
        fn of(items: &[u32]) -> Self {
            Self {
                items: items.to_vec(),
            }
        }
    }

    impl FuelSlot for FakeFuel {
        fn peek(&self) -> Option<u32> {
            self.items.first().copied()
        }

        fn take(&mut self) {
            if !self.items.is_empty() {
                self.items.remove(0);
            }
        }
    }

    #[test]
    fn one_coal_is_four_hundred_burn_ticks_of_ten_energy() {
        // Vanilla's coal `minecraft:cooking_fuel` burn_time is 1600 ticks.
        assert_eq!(burn_ticks(1600), 400);
        assert_eq!(generator_burn_total(), 4000);
    }

    /// Tick a generator through one coal's whole burn.
    fn generator_burn_total() -> i32 {
        let mut generator = Generator::new();
        let mut fuel = FakeFuel::of(&[1600]);
        for _ in 0..430 {
            generator.tick(&mut fuel);
        }
        generator.energy
    }

    #[test]
    fn a_burn_tick_adds_ten_energy_and_spends_one_step() {
        let mut generator = Generator::new();
        let mut fuel = FakeFuel::of(&[1600]);
        // The first tick takes the fuel; the second is the first burning one.
        generator.tick(&mut fuel);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick.energy_added, GENERATOR_OUTPUT);
        assert_eq!(generator.energy, GENERATOR_OUTPUT);
        assert_eq!(generator.burn_time, 399);
        assert!(generator.active);
    }

    #[test]
    fn the_first_tick_takes_the_fuel_and_makes_nothing() {
        let mut generator = Generator::new();
        let mut fuel = FakeFuel::of(&[1600]);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick.fuel_taken, 1);
        assert_eq!(tick.energy_added, 0);
        assert_eq!(generator.burn_time, 400);
        assert_eq!(generator.total_burn, 400);
        assert_eq!(generator.energy, 0);
        assert!(generator.active);
    }

    #[test]
    fn a_full_buffer_burns_nothing_and_reads_inactive() {
        let mut generator = Generator {
            energy: GENERATOR_CAPACITY,
            burn_time: 5,
            total_burn: 5,
            ..Generator::new()
        };
        let mut fuel = FakeFuel::of(&[1600]);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick, GeneratorTick::default());
        assert_eq!(generator.burn_time, 5);
        assert!(!generator.active, "no room means no burn and no light");
    }

    #[test]
    fn a_partly_full_buffer_keeps_the_light_on_without_burning() {
        // Upstream's `updateState` asks for any room, while the burn asks for a
        // whole tick's worth: the generator reads active and stalls.
        let mut generator = Generator {
            energy: GENERATOR_CAPACITY - 5,
            burn_time: 5,
            total_burn: 5,
            ..Generator::new()
        };
        let mut fuel = FakeFuel::of(&[1600]);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick.energy_added, 0);
        assert_eq!(generator.burn_time, 5);
        assert!(generator.active);
    }

    #[test]
    fn a_fuel_under_four_smelting_ticks_is_not_consumed() {
        let mut generator = Generator::new();
        let mut fuel = FakeFuel::of(&[3]);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick.fuel_taken, 0);
        assert_eq!(fuel.items, vec![3]);
        assert_eq!(generator.burn_time, 0);
        assert!(!generator.active);
    }

    #[test]
    fn the_next_fuel_loads_on_the_tick_the_last_step_burns() {
        let mut generator = Generator {
            burn_time: 1,
            total_burn: 1,
            ..Generator::new()
        };
        let mut fuel = FakeFuel::of(&[1600]);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick.energy_added, GENERATOR_OUTPUT);
        assert_eq!(tick.fuel_taken, 1, "the next item loads in the same tick");
        assert_eq!(generator.burn_time, 400);
        assert!(generator.active);
    }

    #[test]
    fn a_burning_tick_keeps_the_light_as_it_was() {
        // Upstream's `updateState` runs only when the buffer is full or the burn
        // ends; a burning tick leaves the block's ACTIVE state alone.
        let mut generator = Generator {
            active: true,
            burn_time: 5,
            total_burn: 5,
            ..Generator::new()
        };
        let mut fuel = FakeFuel::of(&[1600]);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick.energy_added, GENERATOR_OUTPUT);
        assert!(
            generator.active,
            "a burning tick must not clear the light the glue seeded from the world"
        );
    }

    #[test]
    fn no_fuel_reads_inactive() {
        let mut generator = Generator::new();
        let mut fuel = FakeFuel::of(&[]);
        let tick = generator.tick(&mut fuel);
        assert_eq!(tick, GeneratorTick::default());
        assert!(!generator.active);
    }

    /// The energy a plan pulls out of its neighbours.
    fn pulled(plan: &Plan) -> i32 {
        plan.moves
            .iter()
            .map(|m| match m {
                Move::Pull { amount, .. } => *amount,
                Move::Push { .. } => 0,
            })
            .sum()
    }

    /// The energy a plan pushes into its neighbours.
    fn pushed(plan: &Plan) -> i32 {
        plan.moves
            .iter()
            .map(|m| match m {
                Move::Push { amount, .. } => *amount,
                Move::Pull { .. } => 0,
            })
            .sum()
    }

    /// A neighbour that only gives energy (a generator: `canAcceptEnergy` is
    /// false, so its insert side moves nothing).
    fn provider(face: u8, stored: i32) -> Endpoint {
        Endpoint {
            face,
            can_insert: false,
            can_extract: true,
            space: 0,
            stored,
        }
    }

    /// A neighbour that only takes energy (a machine: `canProvideEnergy` is
    /// false, so its extract side moves nothing).
    fn acceptor(face: u8, space: i32) -> Endpoint {
        Endpoint {
            face,
            can_insert: true,
            can_extract: false,
            space,
            stored: 0,
        }
    }

    /// A neighbour that both gives and takes (a cable, or a storage unit).
    fn storage(face: u8, stored: i32, space: i32) -> Endpoint {
        Endpoint {
            face,
            can_insert: true,
            can_extract: true,
            space,
            stored,
        }
    }

    #[test]
    fn one_tick_pulls_at_most_the_transfer_rate() {
        let plan = cable_plan(0, &[provider(0, 1000)]);
        assert_eq!(
            plan.moves,
            vec![Move::Pull {
                face: 0,
                amount: 128
            }]
        );
        assert_eq!(plan.energy_after, 128);
    }

    #[test]
    fn a_pull_stops_at_the_free_room() {
        let plan = cable_plan(CABLE_CAPACITY - 10, &[provider(0, 1000)]);
        assert_eq!(
            plan.moves,
            vec![Move::Pull {
                face: 0,
                amount: 10
            }]
        );
        assert_eq!(plan.energy_after, CABLE_CAPACITY);
    }

    #[test]
    fn one_tick_pushes_at_most_the_transfer_rate() {
        let plan = cable_plan(512, &[acceptor(0, 5000)]);
        assert_eq!(
            plan.moves,
            vec![Move::Push {
                face: 0,
                amount: 128
            }]
        );
        assert_eq!(plan.energy_after, 384);
    }

    #[test]
    fn a_push_stops_at_the_neighbours_room() {
        let plan = cable_plan(512, &[acceptor(0, 30)]);
        assert_eq!(
            plan.moves,
            vec![Move::Push {
                face: 0,
                amount: 30
            }]
        );
        assert_eq!(plan.energy_after, 482);
    }

    #[test]
    fn two_providers_share_the_free_room_evenly() {
        let plan = cable_plan(0, &[provider(0, 1000), provider(1, 1000)]);
        assert_eq!(
            plan.moves,
            vec![
                Move::Pull {
                    face: 0,
                    amount: 128
                },
                Move::Pull {
                    face: 1,
                    amount: 128
                },
            ],
            "upstream divides what is left by the neighbours left"
        );
        assert_eq!(plan.energy_after, 256);
    }

    #[test]
    fn a_plan_conserves_energy() {
        let plan = cable_plan(300, &[storage(0, 400, 100), acceptor(2, 700)]);
        assert_eq!(
            plan.energy_after,
            clamp_energy(300 + pulled(&plan) - pushed(&plan))
        );
        assert_eq!(pulled(&plan), 128);
    }

    #[test]
    fn a_neighbour_that_takes_nothing_gets_no_move() {
        let mut closed = acceptor(0, 5000);
        closed.can_insert = false;
        let empty = acceptor(1, 0);
        let plan = cable_plan(64, &[closed, empty]);
        assert!(plan.moves.is_empty());
        assert_eq!(plan.energy_after, 64);
    }

    #[test]
    fn an_empty_cable_with_no_neighbours_plans_nothing() {
        let plan = cable_plan(0, &[]);
        assert!(plan.moves.is_empty());
        assert_eq!(plan.energy_after, 0);
    }

    #[test]
    fn a_move_is_capped_by_what_the_cable_really_holds() {
        // The plan expected the pull to land; the neighbour gave less.
        assert_eq!(
            cable_move_limit(
                Move::Push {
                    face: 0,
                    amount: 128
                },
                10
            ),
            10
        );
        assert_eq!(
            cable_move_limit(
                Move::Pull {
                    face: 0,
                    amount: 128
                },
                CABLE_CAPACITY - 4
            ),
            4
        );
    }

    /// A network neighbour that only gives energy (a generator).
    fn pool_provider(cable: usize, face: u8, stored: i32) -> PoolEndpoint {
        PoolEndpoint {
            cable,
            face,
            can_insert: false,
            can_extract: true,
            space: 0,
            stored,
        }
    }

    /// A network neighbour that only takes energy (a machine).
    fn pool_acceptor(cable: usize, face: u8, space: i32) -> PoolEndpoint {
        PoolEndpoint {
            cable,
            face,
            can_insert: true,
            can_extract: false,
            space,
            stored: 0,
        }
    }

    /// One cable's neighbours as a one-cable network's endpoints.
    fn as_pool(endpoints: &[Endpoint]) -> Vec<PoolEndpoint> {
        endpoints
            .iter()
            .map(|endpoint| PoolEndpoint {
                cable: 0,
                face: endpoint.face,
                can_insert: endpoint.can_insert,
                can_extract: endpoint.can_extract,
                space: endpoint.space,
                stored: endpoint.stored,
            })
            .collect()
    }

    /// A pooled plan's moves as the one-cable plan's moves.
    fn as_moves(plan: &PoolPlan, endpoints: &[PoolEndpoint]) -> Vec<Move> {
        plan.moves
            .iter()
            .map(|change| {
                let endpoint = endpoints[change.endpoint];
                if change.pull {
                    Move::Pull {
                        face: endpoint.face,
                        amount: change.amount,
                    }
                } else {
                    Move::Push {
                        face: endpoint.face,
                        amount: change.amount,
                    }
                }
            })
            .collect()
    }

    #[test]
    fn a_one_cable_network_matches_the_one_cable_plan() {
        let neighbours = [provider(0, 1000), acceptor(2, 700), storage(4, 400, 100)];
        let endpoints = as_pool(&neighbours);
        for energy in [0, 300, CABLE_CAPACITY] {
            let one = cable_plan(energy, &neighbours);
            let pooled = pool_plan(&[energy], &endpoints);
            assert_eq!(as_moves(&pooled, &endpoints), one.moves, "energy {energy}");
            assert_eq!(pooled.energy_after, one.energy_after, "energy {energy}");
        }
    }

    #[test]
    fn two_cables_pool_their_energy() {
        let plan = pool_plan(&[500, 0], &[]);
        assert_eq!(plan.energy_after, 500, "the pool is the two buffers' sum");
        assert!(
            plan.moves.is_empty(),
            "two cables exchange nothing directly"
        );
    }

    #[test]
    fn the_even_split_gives_the_remainder_to_the_later_cables() {
        assert_eq!(split_even(500, 2), vec![250, 250]);
        assert_eq!(
            split_even(501, 2),
            vec![250, 251],
            "upstream divides what is left by the cables left"
        );
        assert_eq!(split_even(10, 3), vec![3, 3, 4]);
        assert_eq!(split_even(0, 0), Vec::<i32>::new());
    }

    #[test]
    fn a_pooled_pull_uses_the_networks_free_room() {
        // Two empty cables pool 1,024 E of room, so one provider is asked once for the
        // whole network, not once per cable.
        let endpoints = [pool_provider(0, 0, 1000)];
        let plan = pool_plan(&[0, 0], &endpoints);
        assert_eq!(plan.energy_after, 128);
        // Both cables full: the network has no room and pulls nothing.
        let full = pool_plan(&[CABLE_CAPACITY, CABLE_CAPACITY], &endpoints);
        assert!(full.moves.is_empty(), "a full network has no free room");
    }

    #[test]
    fn a_pooled_push_is_even_across_the_networks_targets() {
        let endpoints = [pool_acceptor(0, 0, 1000), pool_acceptor(1, 3, 1000)];
        let plan = pool_plan(&[128, 0], &endpoints);
        assert_eq!(
            plan.moves,
            vec![
                PoolMove {
                    endpoint: 0,
                    amount: 64,
                    pull: false
                },
                PoolMove {
                    endpoint: 1,
                    amount: 64,
                    pull: false
                },
            ],
            "each target gets the same share of the pool, whichever cable it sits on"
        );
        assert_eq!(plan.energy_after, 0);
    }

    #[test]
    fn the_pool_is_clamped_to_the_networks_capacity() {
        assert_eq!(pool_capacity(2), 2 * CABLE_CAPACITY);
        let plan = pool_plan(&[600, 600], &[]);
        assert_eq!(plan.energy_after, CABLE_CAPACITY * 2);
    }

    #[test]
    fn a_pool_move_is_capped_by_what_the_network_really_holds() {
        let push = PoolMove {
            endpoint: 0,
            amount: 128,
            pull: false,
        };
        let pull = PoolMove {
            endpoint: 0,
            amount: 128,
            pull: true,
        };
        assert_eq!(pool_move_limit(push, 10, 1024), 10);
        assert_eq!(pool_move_limit(pull, 1020, 1024), 4);
        assert_eq!(pool_move_limit(pull, 0, 1024), 128);
    }

    /// A furnace holding `energy` with no cook in progress.
    fn furnace(energy: i32) -> Furnace {
        Furnace {
            energy,
            ..Furnace::default()
        }
    }

    #[test]
    fn a_placed_machine_faces_the_player() {
        // A look along +Z is yaw 0 (south); the machine's front ends up north.
        assert_eq!(facing_for_yaw(0.0), "north");
        assert_eq!(facing_for_yaw(90.0), "east");
        assert_eq!(facing_for_yaw(180.0), "south");
        assert_eq!(facing_for_yaw(-90.0), "west");
        // The quadrant, not the exact angle, decides.
        assert_eq!(facing_for_yaw(44.0), "north");
        assert_eq!(facing_for_yaw(46.0), "east");
    }

    #[test]
    fn a_smelting_tick_spends_one_energy_and_advances_one_tick() {
        let mut furnace = furnace(1000);
        let step = furnace_tick(
            &mut furnace,
            true,
            Some(200),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step.energy_used, FURNACE_EU_PER_TICK);
        assert_eq!(furnace.energy, 999);
        assert_eq!(furnace.cook_time, 1);
        assert_eq!(furnace.cook_total, 200);
        assert!(furnace.active);
    }

    #[test]
    fn one_energy_in_the_buffer_is_not_enough() {
        // `if (getStored() > getEuPerTick(EnergyPerTick))` — strictly greater.
        let mut furnace = furnace(1);
        let step = furnace_tick(
            &mut furnace,
            true,
            Some(200),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step.energy_used, 0);
        assert_eq!(furnace.energy, 1);
        assert_eq!(furnace.cook_time, 0);
    }

    #[test]
    fn the_output_appears_on_the_tick_after_the_cook_completes() {
        let mut furnace = furnace(1000);
        for _ in 0..200 {
            let step = furnace_tick(
                &mut furnace,
                true,
                Some(200),
                true,
                UpgradeMultipliers::none(),
            );
            assert!(!step.craft);
        }
        assert_eq!(furnace.cook_time, 200);
        let step = furnace_tick(
            &mut furnace,
            true,
            Some(200),
            true,
            UpgradeMultipliers::none(),
        );
        assert!(step.craft);
        assert_eq!(step.energy_used, 0, "the crafting tick spends nothing");
        assert_eq!(furnace.cook_time, 0, "the next item starts at zero");
        assert_eq!(furnace.energy, 800, "200 ticks of cooking cost 200 energy");
    }

    #[test]
    fn no_recipe_means_no_progress() {
        let mut furnace = furnace(1000);
        let step = furnace_tick(&mut furnace, true, None, true, UpgradeMultipliers::none());
        assert_eq!(step, FurnaceStep::default());
        assert_eq!(furnace.energy, 1000);
        assert_eq!(furnace.cook_time, 0);
        assert!(!furnace.active);
    }

    #[test]
    fn a_full_output_slot_stops_the_cook() {
        let mut furnace = furnace(1000);
        let step = furnace_tick(
            &mut furnace,
            true,
            Some(200),
            false,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step, FurnaceStep::default());
        assert_eq!(furnace.energy, 1000);
        assert!(!furnace.active);
    }

    #[test]
    fn an_empty_input_slot_resets_the_cook() {
        let mut furnace = Furnace {
            energy: 1000,
            cook_time: 120,
            cook_total: 200,
            active: true,
        };
        let step = furnace_tick(
            &mut furnace,
            false,
            Some(200),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step, FurnaceStep::default());
        assert_eq!(furnace.cook_time, 0);
        assert_eq!(furnace.cook_total, 0);
        assert!(!furnace.active);
    }

    #[test]
    fn a_partial_cook_keeps_its_progress_when_energy_returns() {
        let mut furnace = furnace(0);
        let _ = furnace_tick(
            &mut furnace,
            true,
            Some(200),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(furnace.cook_time, 0);
        assert!(furnace.active, "the recipe stays current without energy");
        furnace.energy = 2;
        let step = furnace_tick(
            &mut furnace,
            true,
            Some(200),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step.energy_used, 1);
        assert_eq!(furnace.cook_time, 1);
    }

    // --- the machine's upgrade handler (`IUpgradeable` / `IUpgradeHandler`) --

    #[test]
    fn an_overclocker_adds_a_quarter_speed_and_multiplies_power() {
        // `TechRebornConfig.overclockerSpeed` 0.25, `overclockerPower` 0.75:
        // speed is additive, power multiplies by 1 + 0.75.
        let one = UpgradeMultipliers::of_overclockers(1);
        assert_eq!(one.speed, 0.25);
        assert_eq!(one.power, 1.75);
        let two = UpgradeMultipliers::of_overclockers(2);
        assert_eq!(two.speed, 0.5);
        assert_eq!(two.power, 1.75 * 1.75);
    }

    #[test]
    fn the_speed_multiplier_caps_at_ninety_nine_percent() {
        // `MachineBaseBlockEntity.SPEED_CAP`; 0.25 * 4 would be 1.0.
        assert_eq!(UpgradeMultipliers::of_overclockers(4).speed, SPEED_CAP);
    }

    #[test]
    fn no_upgrade_is_no_speed_and_unit_power() {
        let none = UpgradeMultipliers::none();
        assert_eq!(none.speed, 0.0);
        assert_eq!(none.power, 1.0);
        assert_eq!(upgrade_multipliers(&[]), none);
        assert_eq!(upgrade_multipliers(&[None, None]), none);
    }

    #[test]
    fn only_overclockers_in_the_upgrade_slots_count() {
        let items = [
            Some(OVERCLOCKER_ITEM.to_owned()),
            Some("techreborn:wrench".to_owned()),
            Some(OVERCLOCKER_ITEM.to_owned()),
            None,
        ];
        assert_eq!(
            upgrade_multipliers(&items),
            UpgradeMultipliers::of_overclockers(2)
        );
    }

    #[test]
    fn an_overclocker_shortens_the_cook_total() {
        // `cookTimeTotal = max((int) (cookingTime * (1 - speed)), 1)`.
        let none = UpgradeMultipliers::none();
        assert_eq!(none.cook_total(200), 200);
        assert_eq!(UpgradeMultipliers::of_overclockers(1).cook_total(200), 150);
        assert_eq!(UpgradeMultipliers::of_overclockers(2).cook_total(200), 100);
        assert_eq!(UpgradeMultipliers::of_overclockers(4).cook_total(200), 2);
        assert_eq!(
            UpgradeMultipliers::of_overclockers(4).cook_total(1),
            1,
            "never zero"
        );
    }

    #[test]
    fn an_overclocker_costs_more_energy_a_tick() {
        // `getEuPerTick(base) = (long) (base * power)`, truncated.
        let none = UpgradeMultipliers::none();
        assert_eq!(none.energy_per_tick(FURNACE_EU_PER_TICK), 1);
        // One overclocker is 1.75 E a tick, truncated to 1: the furnace's 1 E base
        // hides a single overclocker's cost, upstream's `(long)` cast included.
        assert_eq!(UpgradeMultipliers::of_overclockers(1).energy_per_tick(1), 1);
        assert_eq!(UpgradeMultipliers::of_overclockers(2).energy_per_tick(1), 3);
        assert_eq!(UpgradeMultipliers::of_overclockers(4).energy_per_tick(1), 9);
    }

    #[test]
    fn the_upgrade_text_reads_speed_and_power() {
        // `/techreborn info`'s readback, two decimals.
        assert_eq!(UpgradeMultipliers::none().text(), "speed=0.00 power=1.00");
        assert_eq!(
            UpgradeMultipliers::of_overclockers(2).text(),
            "speed=0.50 power=3.06"
        );
    }

    #[test]
    fn two_overclockers_cook_raw_iron_in_half_the_ticks_for_three_energy_a_tick() {
        let overclocked = UpgradeMultipliers::of_overclockers(2);
        let mut upgraded = furnace(1000);
        for _ in 0..100 {
            let _ = furnace_tick(&mut upgraded, true, Some(200), true, overclocked);
        }
        assert_eq!(upgraded.cook_time, 100);
        assert_eq!(upgraded.energy, 700, "100 ticks at 3 E");
        let step = furnace_tick(&mut upgraded, true, Some(200), true, overclocked);
        assert!(step.craft, "the 101st tick smelts");
        // The control: the same ticks with no upgrade.
        let mut control = furnace(1000);
        for _ in 0..101 {
            let _ = furnace_tick(
                &mut control,
                true,
                Some(200),
                true,
                UpgradeMultipliers::none(),
            );
        }
        assert_eq!(control.cook_time, 101);
        assert_eq!(control.energy, 899);
    }

    // --- cable electrocution (`CableBlock.entityInside`) -------------------

    #[test]
    fn a_charged_cable_shocks_a_hurt_entity_for_one_and_empties() {
        let shock = electrocute(500, true);
        assert_eq!(shock.damage, ELECTROCUTION_DAMAGE);
        assert_eq!(shock.damage, 1.0);
        assert_eq!(
            shock.energy_after, 0,
            "upstream empties the cable on the shock"
        );
    }

    #[test]
    fn an_empty_cable_shocks_nothing() {
        let shock = electrocute(0, true);
        assert_eq!(shock.damage, 0.0);
        assert_eq!(shock.energy_after, 0);
    }

    #[test]
    fn a_touch_that_deals_no_damage_keeps_the_energy() {
        // A non-living entity, or a hurt the game refused: no shock, no drain.
        let shock = electrocute(500, false);
        assert_eq!(shock.damage, 0.0);
        assert_eq!(shock.energy_after, 500);
    }

    // --- the cable's waterlogged state (`CableBlock` + `SimpleWaterloggedBlock`) ---

    /// A neighbour of one face: a copper cable when `join`, something else otherwise.
    fn neighbour(join: bool) -> Option<&'static str> {
        join.then_some(COPPER_CABLE)
    }

    #[test]
    fn a_cable_placed_in_water_holds_the_water() {
        let placement = cable_placement(true, [None; 6]);
        assert!(
            placement.waterlogged,
            "a cable placed into water is waterlogged"
        );
        assert_eq!(
            placement.connections, [false; 6],
            "an isolated cable joins nothing"
        );
    }

    #[test]
    fn a_cable_placed_on_dry_stone_is_not_waterlogged() {
        assert!(!cable_placement(false, [None; 6]).waterlogged);
    }

    #[test]
    fn water_changes_no_connection() {
        let neighbours = [
            neighbour(true),
            None,
            neighbour(true),
            None,
            None,
            neighbour(true),
        ];
        assert_eq!(
            cable_placement(true, neighbours).connections,
            cable_placement(false, neighbours).connections
        );
    }

    #[test]
    fn a_waterlogged_cable_gives_its_water_back() {
        assert_eq!(cable_removal(true), Some("minecraft:water"));
    }

    #[test]
    fn a_dry_cable_leaves_nothing() {
        assert_eq!(cable_removal(false), None);
    }

    #[test]
    fn a_cable_joins_its_own_block_and_nothing_else() {
        let alone = cable_placement(false, [neighbour(true), None, None, None, None, None]);
        assert_eq!(alone.connections, [true, false, false, false, false, false]);
        let stranger = cable_placement(
            false,
            [Some("minecraft:stone"), None, None, None, None, None],
        );
        assert_eq!(
            stranger.connections, [false; 6],
            "stone is not in the cable's carried #techreborn:cables tag"
        );
    }

    #[test]
    fn every_face_joins_its_own_neighbour() {
        for face in 0..CableFace::ALL.len() {
            let mut neighbours = [None; 6];
            neighbours[face] = neighbour(true);
            let mut expected = [false; 6];
            expected[face] = true;
            assert_eq!(
                cable_placement(false, neighbours).connections,
                expected,
                "face {face} ({:?}) must be the only one joined",
                CableFace::ALL[face]
            );
        }
    }

    // --- battery slots (`PowerAcceptorBlockEntity.charge` / `discharge`) ---

    #[test]
    fn a_battery_charges_the_furnace_buffer_up_to_its_input_cap() {
        // 1,000 E buffer with room, a 32 E/t input cap and a battery holding energy:
        // one tick moves exactly the input cap.
        let moved = charge_from_battery(800, FURNACE_CAPACITY, 32, 500, 32);
        assert_eq!(moved.moved, 32);
        assert_eq!(moved.buffer, 832);
        assert_eq!(moved.battery, 468);
    }

    #[test]
    fn a_charge_stops_at_the_battery_it_holds() {
        let moved = charge_from_battery(800, FURNACE_CAPACITY, 32, 5, 32);
        assert_eq!(moved.moved, 5);
        assert_eq!(moved.buffer, 805);
        assert_eq!(moved.battery, 0);
    }

    #[test]
    fn a_charge_stops_at_the_battery_io_rate() {
        let moved = charge_from_battery(800, FURNACE_CAPACITY, 32, 500, 10);
        assert_eq!(moved.moved, 10);
    }

    #[test]
    fn a_full_buffer_charges_nothing() {
        let moved = charge_from_battery(1_000, FURNACE_CAPACITY, 32, 500, 32);
        assert_eq!(moved.moved, 0);
        assert_eq!(moved.buffer, 1_000);
        assert_eq!(moved.battery, 500);
    }

    #[test]
    fn a_generator_discharges_into_the_battery_up_to_its_output_cap() {
        // A 32 E/t output cap and an empty battery: one tick moves the cap out of
        // the buffer into the battery.
        let moved = discharge_into_battery(500, GENERATOR_MAX_OUTPUT, 0, BATTERY_CAPACITY, 32);
        assert_eq!(moved.moved, 32);
        assert_eq!(moved.buffer, 468);
        assert_eq!(moved.battery, 32);
    }

    #[test]
    fn a_discharge_stops_at_the_battery_room() {
        let moved = discharge_into_battery(
            500,
            GENERATOR_MAX_OUTPUT,
            BATTERY_CAPACITY - 10,
            BATTERY_CAPACITY,
            32,
        );
        assert_eq!(moved.moved, 10);
        assert_eq!(moved.battery, BATTERY_CAPACITY);
    }

    #[test]
    fn a_discharge_stops_at_the_buffer_it_holds() {
        let moved = discharge_into_battery(7, GENERATOR_MAX_OUTPUT, 0, BATTERY_CAPACITY, 32);
        assert_eq!(moved.moved, 7);
        assert_eq!(moved.buffer, 0);
        assert_eq!(moved.battery, 7);
    }

    #[test]
    fn a_battery_move_conserves_energy() {
        let charged = charge_from_battery(123, FURNACE_CAPACITY, 32, 456, 32);
        assert_eq!(charged.buffer + charged.battery, 123 + 456);
        let discharged =
            discharge_into_battery(123, GENERATOR_MAX_OUTPUT, 456, BATTERY_CAPACITY, 32);
        assert_eq!(discharged.buffer + discharged.battery, 123 + 456);
    }

    #[test]
    fn negative_numbers_move_nothing() {
        assert_eq!(charge_from_battery(-5, 0, 32, -5, 32).moved, 0);
        assert_eq!(discharge_into_battery(-5, 32, -5, 0, 32).moved, 0);
    }

    // --- redstone control (`RedstoneConfiguration`) -----------------------

    #[test]
    fn a_redstone_state_parses_the_upstream_names() {
        assert_eq!(
            RedstoneState::parse("IGNORED"),
            Some(RedstoneState::Ignored)
        );
        assert_eq!(
            RedstoneState::parse("enabled_on"),
            Some(RedstoneState::EnabledOn)
        );
        assert_eq!(
            RedstoneState::parse("Enabled_Off"),
            Some(RedstoneState::EnabledOff)
        );
        assert_eq!(
            RedstoneState::parse("low"),
            None,
            "upstream has no 'low' mode"
        );
    }

    #[test]
    fn a_redstone_state_prints_the_upstream_names() {
        assert_eq!(RedstoneState::Ignored.name(), "IGNORED");
        assert_eq!(RedstoneState::EnabledOn.name(), "ENABLED_ON");
        assert_eq!(RedstoneState::EnabledOff.name(), "ENABLED_OFF");
    }

    #[test]
    fn a_redstone_element_parses_the_upstream_names() {
        assert_eq!(
            RedstoneElement::parse("item_io"),
            Some(RedstoneElement::ItemIo)
        );
        assert_eq!(
            RedstoneElement::parse("power_io"),
            Some(RedstoneElement::PowerIo)
        );
        assert_eq!(
            RedstoneElement::parse("fluid_io"),
            Some(RedstoneElement::FluidIo)
        );
        assert_eq!(
            RedstoneElement::parse("recipe_processing"),
            Some(RedstoneElement::RecipeProcessing)
        );
        assert_eq!(RedstoneElement::parse("power"), None);
    }

    #[test]
    fn an_ignored_element_runs_with_or_without_a_signal() {
        // `RedstoneConfiguration.isActive`: IGNORED answers true before the signal is read.
        assert!(element_active(RedstoneState::Ignored, false));
        assert!(element_active(RedstoneState::Ignored, true));
    }

    #[test]
    fn an_enabled_on_element_runs_only_with_a_signal() {
        assert!(element_active(RedstoneState::EnabledOn, true));
        assert!(!element_active(RedstoneState::EnabledOn, false));
    }

    #[test]
    fn an_enabled_off_element_runs_only_without_a_signal() {
        assert!(element_active(RedstoneState::EnabledOff, false));
        assert!(!element_active(RedstoneState::EnabledOff, true));
    }

    #[test]
    fn an_inactive_power_io_caps_the_charge_at_zero() {
        // `PowerAcceptorBlockEntity.getMaxInput` answers 0 while POWER_IO is inactive, so
        // `charge(2)` moves nothing: the buffer and the battery stay as they were.
        let open =
            charge_from_battery(0, FURNACE_CAPACITY, FURNACE_MAX_INPUT, 800, BATTERY_IO_RATE);
        let gated = charge_from_battery(0, FURNACE_CAPACITY, 0, 800, BATTERY_IO_RATE);
        assert_eq!(open.moved, 32);
        assert_eq!(gated.moved, 0);
        assert_eq!(gated.buffer, 0);
        assert_eq!(gated.battery, 800);
    }

    #[test]
    fn an_inactive_power_io_caps_the_discharge_at_zero() {
        let open = discharge_into_battery(
            1000,
            GENERATOR_MAX_OUTPUT,
            0,
            BATTERY_CAPACITY,
            BATTERY_IO_RATE,
        );
        let gated = discharge_into_battery(1000, 0, 0, BATTERY_CAPACITY, BATTERY_IO_RATE);
        assert_eq!(open.moved, 32);
        assert_eq!(gated.moved, 0);
        assert_eq!(gated.buffer, 1000);
        assert_eq!(gated.battery, 0);
    }

    // --- the cable's willingness to move with a machine face --------------

    #[test]
    fn a_furnace_takes_energy_only_while_its_power_io_is_active() {
        assert_eq!(
            neighbour_willingness(NeighbourKind::Furnace, true, 900, 0),
            (true, false),
            "an active furnace takes through its input faces and gives nothing"
        );
        assert_eq!(
            neighbour_willingness(NeighbourKind::Furnace, false, 900, 0),
            (false, false),
            "PowerAcceptorBlockEntity.getMaxInput answers 0 while POWER_IO is inactive"
        );
    }

    #[test]
    fn a_generator_gives_energy_and_never_takes() {
        assert_eq!(
            neighbour_willingness(NeighbourKind::Generator, true, 0, 500),
            (false, true)
        );
    }

    #[test]
    fn a_generator_gives_energy_only_while_its_power_io_is_active() {
        assert_eq!(
            neighbour_willingness(NeighbourKind::Generator, false, 0, 500),
            (false, false),
            "SimpleSidedEnergyContainer.getMaxExtract answers 0 while POWER_IO is inactive"
        );
        assert_eq!(
            neighbour_willingness(NeighbourKind::Generator, true, 0, 500),
            (false, true),
            "an active generator is a pull source as before"
        );
    }

    #[test]
    fn a_gated_generator_is_not_a_pull_source() {
        let endpoint = |power_io_active: bool| {
            let (can_insert, can_extract) =
                neighbour_willingness(NeighbourKind::Generator, power_io_active, 0, 500);
            Endpoint {
                face: 0,
                can_insert,
                can_extract,
                space: 0,
                stored: 500,
            }
        };
        let plan = cable_plan(0, &[endpoint(false)]);
        assert!(
            plan.moves.is_empty(),
            "a gated generator is not a pull source"
        );
        assert_eq!(plan.energy_after, 0);
        // DIFFERENTIAL: the same generator with POWER_IO active fills the cable.
        let plan = cable_plan(0, &[endpoint(true)]);
        assert_eq!(
            plan.moves,
            vec![Move::Pull {
                face: 0,
                amount: 128
            }]
        );
        assert_eq!(plan.energy_after, 128);
    }

    #[test]
    fn another_blocks_willingness_is_its_room_and_contents() {
        assert_eq!(
            neighbour_willingness(NeighbourKind::Other, true, 10, 0),
            (true, false)
        );
        assert_eq!(
            neighbour_willingness(NeighbourKind::Other, true, 0, 10),
            (false, true)
        );
        assert_eq!(
            neighbour_willingness(NeighbourKind::Other, true, 0, 0),
            (false, false)
        );
    }

    #[test]
    fn a_gated_furnace_gets_no_push_from_the_cable() {
        let (can_insert, can_extract) =
            neighbour_willingness(NeighbourKind::Furnace, false, 900, 0);
        let endpoint = Endpoint {
            face: 0,
            can_insert,
            can_extract,
            space: 900,
            stored: 0,
        };
        let plan = cable_plan(500, &[endpoint]);
        assert!(
            plan.moves.is_empty(),
            "a gated furnace is not a push target"
        );
        assert_eq!(plan.energy_after, 500);
    }

    #[test]
    fn a_wooden_plate_covers_only_a_bare_cable() {
        assert_eq!(
            cover_action(WOOD_PLATE_ITEM, false),
            Some(CoverAction::PlaceCover),
            "the wooden plate covers a bare cable"
        );
        assert_eq!(
            cover_action(WOOD_PLATE_ITEM, true),
            None,
            "an already covered cable takes no second plate"
        );
    }

    #[test]
    fn a_wrench_removes_only_a_cover() {
        assert_eq!(
            cover_action(WRENCH_ITEM, true),
            Some(CoverAction::RemoveCover),
            "a wrench strips a covered cable back to bare"
        );
        assert_eq!(
            cover_action(WRENCH_ITEM, false),
            None,
            "a wrench on a bare cable removes no cover"
        );
    }

    #[test]
    fn an_unknown_item_changes_no_cover() {
        assert_eq!(cover_action("minecraft:stick", false), None);
        assert_eq!(cover_action("minecraft:stick", true), None);
        assert_eq!(cover_action("", false), None);
    }

    #[test]
    fn a_covered_cable_does_not_shock() {
        assert!(
            !cable_shocks(500, true),
            "a covered cable holding 500 E does not shock"
        );
        assert!(
            cable_shocks(500, false),
            "a bare cable holding 500 E shocks"
        );
        assert!(
            !cable_shocks(0, false),
            "an empty bare cable does not shock"
        );
        assert!(
            !cable_shocks(0, true),
            "an empty covered cable does not shock"
        );
    }

    // --- the generator's screen (`GuiGenerator` / `BuiltScreenHandler`) ---

    #[test]
    fn the_generator_screen_lists_its_container_and_upgrade_slots() {
        let slots = generator_screen_slots();
        assert_eq!(
            slots[..GENERATOR_CONTAINER_SLOTS],
            [Some(GENERATOR_FUEL_SLOT), Some(GENERATOR_BATTERY_SLOT)],
            "one Screen.slots entry per block entity slot, the fuel slot then the battery slot"
        );
        assert_eq!(
            slots[GENERATOR_CONTAINER_SLOTS..].to_vec(),
            (0..UPGRADE_SLOTS)
                .map(|index| Some(upgrade_slot(index)))
                .collect::<Vec<_>>(),
            "then the four upgrade slots at UpgradeSlot's -18, 12 + 18i"
        );
        assert_eq!(slots.len(), GENERATOR_MENU_SLOTS);
        assert_eq!(
            GENERATOR_MENU_SLOTS, 6,
            "the machine's 2 slots + getUpgradeSlotCount() 4"
        );
    }

    #[test]
    fn both_machine_screens_carry_the_same_upgrade_column() {
        // The same `UpgradeSlot`s at x = -18, y = 12 + 18i go into every machine
        // menu (`BlockEntityScreenHandlerBuilder.upgradeSlots`), so the two
        // screens list the same four positions after their own machine slots.
        let furnace = furnace_screen_slots();
        let generator = generator_screen_slots();
        for index in 0..UPGRADE_SLOTS {
            assert_eq!(
                generator[GENERATOR_CONTAINER_SLOTS + index],
                furnace[FURNACE_CONTAINER_SLOTS + index],
                "upgrade slot {index} is at the same place on both screens"
            );
            assert_eq!(
                generator[GENERATOR_CONTAINER_SLOTS + index],
                Some(upgrade_slot(index))
            );
        }
    }

    #[test]
    fn only_an_upgrade_item_may_go_in_an_upgrade_slot() {
        // `UpgradeSlot.mayPlace` asks `stack.getItem() instanceof IUpgrade`; the
        // carried upgrade is the overclocker.
        assert!(upgrade_may_place(OVERCLOCKER_ITEM));
        assert!(!upgrade_may_place("minecraft:dirt"));
        assert!(!upgrade_may_place("techreborn:red_cell_battery"));
        assert!(!upgrade_may_place("techreborn:copper_cable"));
    }

    #[test]
    fn the_generator_frames_span_the_upstream_grid() {
        let frames = generator_frame_slots();
        assert_eq!(
            frames.len(),
            GENERATOR_CONTAINER_SLOTS + 36,
            "2 block slots + the player's 36"
        );
        assert_eq!(
            frames[0], GENERATOR_FUEL_SLOT,
            "the fuel slot (fuelSlot(0, 80, 54))"
        );
        assert_eq!(
            frames[1], GENERATOR_BATTERY_SLOT,
            "the battery slot (energySlot(1, 8, 72))"
        );
        assert_eq!(
            frames[2],
            [8.0, 94.0],
            "the player inventory starts at PlayerScreenHandlerBuilder.inventory()"
        );
        assert_eq!(
            frames[29],
            [8.0, 152.0],
            "the hotbar starts 58 below at hotbar(8, 152)"
        );
        assert_eq!(
            frames[2 + 26],
            [8.0 + 8.0 * 18.0, 94.0 + 2.0 * 18.0],
            "the last main-inventory slot"
        );
        assert_eq!(
            frames[29 + 8],
            [8.0 + 8.0 * 18.0, 152.0],
            "the last hotbar slot"
        );
    }

    #[test]
    fn the_burn_flame_lights_the_share_of_the_burn_left() {
        assert_eq!(burn_bar_height(400, 400, 13), 13);
        assert_eq!(burn_bar_height(100, 400, 13), 3);
        assert_eq!(burn_bar_height(0, 400, 13), 0);
        assert_eq!(burn_bar_height(100, 0, 13), 0, "no total burn, no flame");
        assert_eq!(burn_bar_height(500, 400, 13), 13, "clamped to the flame");
    }

    #[test]
    fn the_energy_bar_fills_from_the_bottom() {
        assert_eq!(energy_bar_height(0, GENERATOR_CAPACITY, 48), 0);
        assert_eq!(energy_bar_height(5_000, GENERATOR_CAPACITY, 48), 24);
        assert_eq!(
            energy_bar_height(GENERATOR_CAPACITY, GENERATOR_CAPACITY, 48),
            48
        );
        assert_eq!(energy_bar_height(20_000, GENERATOR_CAPACITY, 48), 48);
        assert_eq!(energy_bar_height(500, 0, 48), 0);
    }

    #[test]
    fn the_menu_data_is_energy_then_burn_then_total() {
        let bars = generator_bars(&[5_000, 100, 400]);
        assert_eq!(bars.energy, 24);
        assert_eq!(bars.burn, 3);
        let empty = generator_bars(&[]);
        assert_eq!((empty.energy, empty.burn), (0, 0));
    }

    // --- the electric furnace's screen (`GuiElectricFurnace` / `BuiltScreenHandler`) ---

    #[test]
    fn the_furnace_screen_lists_its_container_and_upgrade_slots() {
        let slots = furnace_screen_slots();
        assert_eq!(
            slots[..3],
            [
                Some(FURNACE_INPUT_SLOT),
                Some(FURNACE_OUTPUT_SLOT),
                Some(FURNACE_BATTERY_SLOT)
            ],
            "one Screen.slots entry per block entity slot: input, output then the energy slot"
        );
        assert_eq!(
            slots[3..].to_vec(),
            (0..UPGRADE_SLOTS)
                .map(|index| Some(upgrade_slot(index)))
                .collect::<Vec<_>>(),
            "then the four upgrade slots at UpgradeSlot's -18, 12 + 18i"
        );
        assert_eq!(slots.len(), FURNACE_MENU_SLOTS);
        assert_eq!(FURNACE_CONTAINER_SLOTS, 3, "RebornInventory(3)");
        assert_eq!(UPGRADE_SLOTS, 4, "getUpgradeSlotCount()");
    }

    #[test]
    fn the_furnace_frames_span_the_upstream_grid() {
        let frames = furnace_frame_slots();
        assert_eq!(
            frames.len(),
            FURNACE_CONTAINER_SLOTS + 36,
            "3 block slots + the player's 36"
        );
        assert_eq!(
            frames[0],
            FrameSlot {
                at: [54.0, 44.0],
                size: 18.0
            },
            "the input slot (slot(0, 55, 45)) drawn at (x - 1, y - 1)"
        );
        assert_eq!(
            frames[1],
            FrameSlot {
                at: [96.0, 40.0],
                size: OUTPUT_SLOT_SIZE
            },
            "the output slot (outputSlot(1, 101, 45)) drawn 26 wide at (x - 5, y - 5)"
        );
        assert_eq!(
            frames[2],
            FrameSlot {
                at: [7.0, 71.0],
                size: 18.0
            },
            "the energy slot (energySlot(2, 8, 72))"
        );
        assert_eq!(
            frames[3],
            FrameSlot {
                at: [7.0, 93.0],
                size: 18.0
            },
            "the player inventory starts at inventory() (8, 94) drawn at -1"
        );
        assert_eq!(
            frames[3 + 26],
            FrameSlot {
                at: [7.0 + 8.0 * 18.0, 93.0 + 2.0 * 18.0],
                size: 18.0
            },
            "the last main-inventory frame"
        );
        assert_eq!(
            frames[30],
            FrameSlot {
                at: [7.0, 151.0],
                size: 18.0
            },
            "the hotbar starts 58 below at hotbar(8, 152) drawn at -1"
        );
        assert_eq!(
            frames[30 + 8],
            FrameSlot {
                at: [7.0 + 8.0 * 18.0, 151.0],
                size: 18.0
            },
            "the last hotbar frame"
        );
    }

    #[test]
    fn the_progress_arrow_fills_by_upstreams_two_step_truncation() {
        assert_eq!(progress_bar_width(0, 200), 0);
        assert_eq!(progress_bar_width(50, 200), 4);
        assert_eq!(progress_bar_width(100, 200), 8);
        assert_eq!(progress_bar_width(200, 200), 16);
        assert_eq!(progress_bar_width(400, 200), 16, "clamped to the arrow");
        assert_eq!(progress_bar_width(100, 0), 0, "no recipe, no arrow");
        assert_eq!(
            progress_bar_width(13, 200),
            0,
            "getProgressScaled(100) truncates first: 13/200 is 6 %, which is 0 pixels (13/200 of the arrow would be 1)"
        );
    }

    #[test]
    fn the_furnace_bars_read_energy_cook_and_total() {
        let bars = furnace_bars(&[500, 100, 200]);
        assert_eq!(
            bars.energy, 24,
            "500 of 1,000 E is half of the 48-pixel bar"
        );
        assert_eq!(
            bars.progress, 8,
            "100 of 200 cook is half of the 16-pixel arrow"
        );
        let empty = furnace_bars(&[]);
        assert_eq!((empty.energy, empty.progress), (0, 0));
        assert_eq!(
            FURNACE_DATA_SLOTS, 6,
            "energy + cookTime + cookTimeTotal + the redstone tab's two element states + the slot tab's lock mask"
        );
    }

    // --- the machine screen's redstone tab (`RedstoneConfigGui`) ----------

    #[test]
    fn a_press_on_the_tab_toggles_the_panel() {
        let centre = [
            REDSTONE_TAB_BUTTON[0] + REDSTONE_TAB_BUTTON[2] / 2.0,
            REDSTONE_TAB_BUTTON[1] + REDSTONE_TAB_BUTTON[3] / 2.0,
        ];
        assert_eq!(
            redstone_tab_press(centre, &[], false, REDSTONE_TAB_BUTTON),
            Some(RedstoneTabPress::Toggle)
        );
        assert_eq!(
            redstone_tab_press(centre, &[], true, REDSTONE_TAB_BUTTON),
            Some(RedstoneTabPress::Toggle)
        );
        assert_eq!(
            redstone_tab_press([0.0, 0.0], &[], true, REDSTONE_TAB_BUTTON),
            None,
            "the panel's own corner is not the tab"
        );
    }

    #[test]
    fn a_state_button_press_sends_the_next_state() {
        // The two element ordinals, as the menu data slots carry them: item_io, power_io.
        let states = [0, 1]; // power_io = ENABLED_ON
        let button = redstone_state_button(1, 2);
        let at = [button[0] + button[2] / 2.0, button[1] + button[3] / 2.0];
        let Some(RedstoneTabPress::Button(id)) =
            redstone_tab_press(at, &states, true, REDSTONE_TAB_BUTTON)
        else {
            panic!("the power_io row did not answer a menu button");
        };
        assert_eq!(
            redstone_button_target(id),
            Some((1, RedstoneState::EnabledOff)),
            "ENABLED_ON cycles to ENABLED_OFF on row 1"
        );
    }

    #[test]
    fn a_state_button_press_while_the_tab_is_closed_does_nothing() {
        let button = redstone_state_button(1, 2);
        let at = [button[0] + button[2] / 2.0, button[1] + button[3] / 2.0];
        assert_eq!(
            redstone_tab_press(at, &[0, 0], false, REDSTONE_TAB_BUTTON),
            None
        );
    }

    #[test]
    fn a_press_between_the_rows_does_nothing() {
        let row0 = redstone_state_button(0, 2);
        let row1 = redstone_state_button(1, 2);
        let gap = [row0[0] + row0[2] / 2.0, (row0[1] + row0[3] + row1[1]) / 2.0];
        assert_eq!(
            redstone_tab_press(gap, &[0, 0], true, REDSTONE_TAB_BUTTON),
            None
        );
    }

    #[test]
    fn the_tab_strip_starts_below_the_upgrades_panel() {
        // `GuiBase`: `offset = upgrades ? 86 : 6` - with the panel the tabs move
        // down, clear of the panel's slots (a press over a slot never reaches the mod).
        let redstone = below_upgrades(REDSTONE_TAB_BUTTON);
        assert_eq!(redstone, [-26.0, 92.0, 24.0, 23.0]);
        assert_eq!(below_upgrades(SLOT_TAB_BUTTON), [-26.0, 116.0, 24.0, 23.0]);
        assert!(UPGRADES_PANEL[1] + UPGRADES_PANEL[3] <= redstone[1]);
        assert!(upgrade_slot(UPGRADE_SLOTS - 1)[1] + SLOT_FRAME_SIZE <= redstone[1]);
        // A press on the panel's slot band is not on the shifted tab.
        assert!(!redstone_tab_hit([-14.0, 20.0], redstone));
        assert!(redstone_tab_hit([-14.0, 104.0], redstone));
    }

    #[test]
    fn the_state_cycle_is_ignored_on_off_ignored() {
        assert_eq!(
            next_redstone_state(RedstoneState::Ignored),
            RedstoneState::EnabledOn
        );
        assert_eq!(
            next_redstone_state(RedstoneState::EnabledOn),
            RedstoneState::EnabledOff
        );
        assert_eq!(
            next_redstone_state(RedstoneState::EnabledOff),
            RedstoneState::Ignored
        );
    }

    #[test]
    fn the_menu_button_id_round_trips_every_row_and_state() {
        for index in 0..REDSTONE_TAB_ELEMENTS.len() {
            for state in RedstoneState::ALL {
                assert_eq!(
                    redstone_button_target(redstone_button_id(index, state)),
                    Some((index, state))
                );
            }
        }
        assert_eq!(redstone_button_target(0), None, "0 is no row's button");
        assert_eq!(redstone_button_target(-1), None);
        assert_eq!(redstone_button_target(i32::MAX), None);
    }

    #[test]
    fn the_rows_are_eighteen_apart_unless_there_are_three() {
        let two = [redstone_state_button(0, 2), redstone_state_button(1, 2)];
        assert_eq!(two[1][1] - two[0][1], 18.0);
        let three = [redstone_state_button(0, 3), redstone_state_button(1, 3)];
        assert_eq!(three[1][1] - three[0][1], 27.0);
    }

    #[test]
    fn the_tab_lists_item_io_then_power_io_with_their_icons() {
        assert_eq!(
            REDSTONE_TAB_ELEMENTS,
            [RedstoneElement::ItemIo, RedstoneElement::PowerIo]
        );
        assert_eq!(RedstoneElement::ItemIo.icon(), "minecraft:hopper");
        assert_eq!(
            RedstoneElement::PowerIo.icon(),
            "techreborn:red_cell_battery"
        );
    }

    #[test]
    fn a_state_ordinal_round_trips_through_the_data_slots() {
        for (i, state) in RedstoneState::ALL.iter().enumerate() {
            assert_eq!(state.ordinal(), i as i32);
            assert_eq!(RedstoneState::from_ordinal(i as i32), *state);
        }
        assert_eq!(
            RedstoneState::from_ordinal(99),
            RedstoneState::Ignored,
            "an unsynced slot reads IGNORED"
        );
        assert_eq!(RedstoneState::from_ordinal(-1), RedstoneState::Ignored);
    }

    // --- the machine screen's slot-configuration tab (`SlotConfigGui`) -----

    // --- the machine screen's slot-configuration tab (`SlotConfigGui`) -----

    #[test]
    fn a_press_on_the_slot_tab_toggles_its_panel() {
        let centre = [
            SLOT_TAB_BUTTON[0] + SLOT_TAB_BUTTON[2] / 2.0,
            SLOT_TAB_BUTTON[1] + SLOT_TAB_BUTTON[3] / 2.0,
        ];
        assert_eq!(
            slot_tab_press(centre, false, None, 3, SLOT_TAB_BUTTON),
            Some(SlotTabPress::Toggle)
        );
        assert_eq!(
            slot_tab_press(centre, true, Some(0), 3, SLOT_TAB_BUTTON),
            Some(SlotTabPress::Toggle)
        );
        const {
            assert!(
                SLOT_TAB_BUTTON[1] >= REDSTONE_TAB_BUTTON[1] + REDSTONE_TAB_BUTTON[3],
                "the two tabs stack without overlapping"
            );
        }
    }

    #[test]
    fn a_slot_button_selects_that_slot_only_while_open() {
        let button = slot_button(1);
        let at = [button[0] + button[2] / 2.0, button[1] + button[3] / 2.0];
        assert_eq!(
            slot_tab_press(at, true, None, 3, SLOT_TAB_BUTTON),
            Some(SlotTabPress::Select(1))
        );
        assert_eq!(
            slot_tab_press(at, false, None, 3, SLOT_TAB_BUTTON),
            None,
            "a closed panel has no slot buttons"
        );
        assert_eq!(
            slot_tab_press(at, true, None, 1, SLOT_TAB_BUTTON),
            None,
            "slot 1 is not on a one-slot machine"
        );
    }

    #[test]
    fn a_toggle_bar_sends_its_row_for_the_selected_slot() {
        let bar = slot_toggle_button(1);
        let at = [bar[0] + bar[2] / 2.0, bar[1] + bar[3] / 2.0];
        let Some(SlotTabPress::Button(id)) = slot_tab_press(at, true, Some(2), 3, SLOT_TAB_BUTTON)
        else {
            panic!("the output toggle did not answer a menu button");
        };
        assert_eq!(slot_button_target(id, 3), Some((2, 1)), "slot 2's output");
        assert_eq!(
            slot_tab_press(at, true, None, 3, SLOT_TAB_BUTTON),
            None,
            "no slot selected, no toggle"
        );
    }

    #[test]
    fn the_lock_mask_round_trips_every_slot_and_row() {
        let open = slot_config_default(3);
        assert!(
            slot_input_enabled(open, 0) && slot_output_enabled(open, 2),
            "every slot starts open"
        );
        let locked = toggle_slot_lock(open, 1, 0);
        assert!(!slot_input_enabled(locked, 1), "slot 1's input locked");
        assert!(slot_output_enabled(locked, 1), "only the input row flipped");
        assert!(
            slot_input_enabled(locked, 0) && slot_input_enabled(locked, 2),
            "only slot 1 flipped"
        );
        assert_eq!(
            toggle_slot_lock(locked, 1, 0),
            open,
            "twice is the original"
        );
        assert_eq!(slot_config_default(0), 0);
    }

    #[test]
    fn the_slot_button_id_round_trips() {
        for slot in 0..3 {
            for row in 0..2 {
                assert_eq!(
                    slot_button_target(slot_button_id(slot, row), 3),
                    Some((slot, row))
                );
            }
        }
        assert_eq!(
            slot_button_target(slot_button_id(3, 0), 3),
            None,
            "a fourth slot is not on a three-slot machine"
        );
        assert_eq!(slot_button_target(0, 3), None, "0 is no button");
        assert_eq!(slot_button_target(-1, 3), None);
        assert_eq!(slot_button_target(i32::MAX, 3), None);
    }

    #[test]
    fn the_lock_text_names_every_slot() {
        let mask = toggle_slot_lock(slot_config_default(3), 0, 0);
        assert_eq!(
            slot_config_text(mask, 3),
            "0:in=off,out=on;1:in=on,out=on;2:in=on,out=on"
        );
    }

    // --- the grinder (`GrinderBlockEntity` / `RecipeCrafter`) --------------

    /// The coal recipe the jar carries (`data/techreborn/recipe/grinder/coal_dust.json`).
    fn coal_recipe() -> MachineRecipe {
        MachineRecipe {
            power: 2,
            time: 230,
        }
    }

    /// A grinder with the given saved state and a current recipe.
    fn grinder_with(energy: i32, cook_time: i32, cook_total: i32) -> Grinder {
        Grinder {
            energy,
            cook_time,
            cook_total,
            active: true,
        }
    }

    #[test]
    fn the_grinder_spends_its_recipe_power_every_tick() {
        let mut grinder = grinder_with(1_000, 0, 0);
        let step = grinder_tick(
            &mut grinder,
            true,
            Some(coal_recipe()),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step.energy_used, 2, "recipe power 2 at power 1.0");
        assert_eq!(grinder.energy, 998);
        assert_eq!(grinder.cook_total, 230);
        assert_eq!(grinder.cook_time, 1);
        assert!(grinder.active, "a current recipe reads active");
        assert!(!step.craft);
    }

    #[test]
    fn two_overclockers_halve_the_grinder_total_and_triple_its_cost() {
        let mut grinder = grinder_with(1_000, 0, 0);
        let step = grinder_tick(
            &mut grinder,
            true,
            Some(coal_recipe()),
            true,
            UpgradeMultipliers::of_overclockers(2),
        );
        assert_eq!(grinder.cook_total, 115, "230 x (1 - 0.50)");
        assert_eq!(step.energy_used, 6, "(long) (2 x 3.0625)");
        assert_eq!(grinder.energy, 994);
    }

    #[test]
    fn a_grinder_without_input_resets_its_progress() {
        let mut grinder = grinder_with(500, 50, 230);
        let step = grinder_tick(
            &mut grinder,
            false,
            Some(coal_recipe()),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step, GrinderStep::default());
        assert_eq!(grinder.cook_time, 0);
        assert_eq!(grinder.cook_total, 0);
        assert!(!grinder.active);
        assert_eq!(grinder.energy, 500, "a reset spends nothing");
    }

    #[test]
    fn a_grinder_with_a_full_output_never_crafts() {
        let mut grinder = grinder_with(1_000, 229, 230);
        let step = grinder_tick(
            &mut grinder,
            true,
            Some(coal_recipe()),
            false,
            UpgradeMultipliers::none(),
        );
        assert!(!step.craft);
        assert_eq!(grinder.cook_time, 0, "reset, not a craft");
        assert_eq!(grinder.energy, 1_000);
    }

    #[test]
    fn the_grinder_crafts_on_the_tick_after_its_last_progress_tick() {
        let mut grinder = grinder_with(10, 229, 230);
        let step = grinder_tick(
            &mut grinder,
            true,
            Some(coal_recipe()),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step.energy_used, 2);
        assert_eq!(grinder.cook_time, 230, "the last progress tick");
        assert!(!step.craft);
        let step = grinder_tick(
            &mut grinder,
            true,
            Some(coal_recipe()),
            true,
            UpgradeMultipliers::none(),
        );
        assert!(step.craft, "the next tick makes the output");
        assert_eq!(step.energy_used, 0, "the crafting tick spends nothing");
        assert_eq!(grinder.cook_time, 0, "a new cook starts at zero");
        assert_eq!(grinder.energy, 8);
    }

    #[test]
    fn a_grinder_without_energy_makes_no_progress() {
        let mut grinder = grinder_with(1, 0, 0);
        let step = grinder_tick(
            &mut grinder,
            true,
            Some(coal_recipe()),
            true,
            UpgradeMultipliers::none(),
        );
        assert_eq!(step.energy_used, 0, "1 E cannot pay 2 E a tick");
        assert_eq!(grinder.cook_time, 0);
        assert_eq!(grinder.energy, 1);
        assert_eq!(grinder.cook_total, 230, "the recipe is still known");
    }
}
