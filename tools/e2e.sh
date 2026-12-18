#!/usr/bin/env bash
# In-game check for Tech Reborn slice 1: a solid fuel generator makes energy out of a burnable
# item, the copper cable carries it, and the electric furnace smelts a vanilla recipe with it.
#
# Every mod command is typed with `ctl chat "/cmd"` because `ctl command` runs the console path
# and bypasses the mod's `run_mod_command` hook.
#
# Since the SDK migration (2026-11-18) the mod is one flat `.hmod` (`horizon-mod.toml`,
# `src/`, `assets/`, `data/`) that the launcher compiles into the game, so this script needs a
# game the launcher built with it:
#
#   horizon-launcher native-build external/techreborn --instance <instance> --trust-native-code
#   GAME=<that horizon-client> tools/e2e.sh
#
# There is no `--dev-mod` leg any more: the content (blocks, items, models, textures, loot
# tables, lang) is inside the same package as the code. The retired 0.1.0 `.hnmod` run, with an
# embedded-content control leg, is kept under `ports/_shared/evidence/techreborn/retired-*/`.
#
# The End, in the void at x=200 (away from the central island, its dragon egg and the ambient
# item entities of a generated level). The stone floor is at y=100 and every block stands on
# y=101, spaced 4 apart in z so a block never sits between the player and the next target face.
#
# Default run:
#  P  a machine placed from its item faces the placer (the state carries the
#     quadrant of the player's yaw, as `BlockMachineBase.setPlacedBy` sets it);
#  A  a generator is empty and inactive;
#  B  a non-fuel item in the fuel slot makes no energy and is not used up;
#  C  one coal is 1,600 smelting ticks / 4 = 400 burn steps x 10 E = 4,000 E,
#     after which the generator is empty of steps and inactive;
#  D  CONTROL: a furnace with raw iron and no energy idles: no cook, no output;
#  E  a furnace given 1,000 E smelts one raw iron in the recipe's 200 ticks for
#     exactly 200 E (the output is an iron ingot, the buffer 800);
#  F  generator -> cable -> furnace: one iron ingot is smelted and the three
#     buffers hold exactly 4,000 - 200 = 3,800 E (energy is moved, not made);
#  G  DIFFERENTIAL: a generator beside a furnace with no cable between them
#     makes energy that never arrives: the furnace stays empty and idle.
#  K  redstone control (`RedstoneConfiguration`): with POWER_IO set, a lever
#     beside the furnace decides whether the battery slot charges the buffer
#     (ENABLED_ON charges only while powered, ENABLED_OFF only while not,
#     IGNORED always) — each gated case asserts buffer+battery unchanged.
#  L  POWER_IO on the furnace's energy face: a cable beside the furnace pushes
#     into it only while POWER_IO is active (ENABLED_OFF with the lever powered
#     transfers 0 E; with the lever off the furnace gains exactly what the
#     cable loses).
#  M  POWER_IO on the generator's energy face (the extract half): a cable beside
#     the generator pulls from it only while POWER_IO is active (ENABLED_OFF
#     with the lever powered pulls 0 E over 20 ticks; with the lever off the
#     cable gains exactly what the generator loses).
#  N  the cable's covered state and the wrench: a wooden plate covers a bare
#     cable (one plate in survival); a covered charged cable with the player
#     inside neither hurts nor loses its 500 E, a bare cable in the same spot
#     shocks (health -1, cable 0) — the differential — and a wrench strips the
#     cover back to bare so the same cable shocks again.
#  O  the cable's waterlogged state: a cable placed into a water source holds
#     the water (waterlogged=true) while the same placement on dry stone reads
#     waterlogged=false (the differential); breaking the waterlogged cable
#     leaves the water source back, breaking the dry one leaves air.
#  Q  a cable network pools its energy: two adjacent cables holding 500 E in
#     total read the same buffer on both (the even split), a lone cable keeps
#     its 500 E (control), and a generator feeding a two-cable line with one
#     empty furnace beside each cable charges both furnaces with every buffer
#     conserved.
#  R  the generator's GUI: right-clicking it opens the Tech Reborn menu (title
#     Generator, 6 container slots + the player's 36), a coal clicked from the
#     hotbar into the fuel slot starts the burn, and the same right-click on a
#     vanilla furnace opens the vanilla 3-slot menu instead (the differential).
#     The click path is the window's, so the run launches --offscreen and takes
#     one screenshot of the open generator screen into $SHOT_DIR.
#  W  the generator's upgrade panel: its menu carries the four upgrade slots
#     (6 container slots), a dirt click into one is refused while two
#     overclockers are accepted, /techreborn info reads the multipliers, and the
#     burn still makes exactly 10 E a step (the overclocker is inert on a
#     generator, as upstream). One screenshot of the panel.
#  X  the grinder: its own menu (7 container slots) opens, a dirt click into an
#     upgrade slot is refused while two overclockers are accepted, and the
#     jar's own techreborn:grinder recipes run through the registered recipe
#     type: one coal becomes one coal dust, spending exactly EU/t x ticks out
#     of the 1,000 E buffer; one iron ore (a #tag ingredient) becomes two raw
#     iron; with the two overclockers the cook total halves and EU/t triples.
#     One screenshot of the grinder screen.
#  S  the electric furnace's GUI: right-clicking it opens its own menu (title
#     Electric Furnace, 7 container slots + the player's 36), a raw iron clicked
#     from the hotbar into the input cooks with energy (the buffer drops, the
#     output slot fills), and a vanilla furnace beside it opens the vanilla menu
#     (the differential). One screenshot of the open furnace screen.
#  T  the machine screen's redstone tab: a press on the tab opens the panel, a
#     press on the power_io row sends its next state (screen_click ->
#     menu_button) and the saved config reads power_io ENABLED_ON while item_io
#     stays IGNORED; a press with the tab closed changes nothing (the
#     differential); the tab-set state gates the battery charge with the lever.
#     One screenshot of the open tab.
#
# SELFTEST=1 flips C's 4,000 assertion, H's health, J's battery, L's gated
# cable, M's gated cable, N's covered cable, O's waterlogged reads, Q's
# even split and R's, S's, T's, V's, W's and X's menu/tab/upgrade identity
# (they must FAIL), proving the scenario can fail.
set -Eeuo pipefail
export LC_ALL=C
[ -z "${TR_DEBUG:-}" ] || set -x

CLONE=${CLONE:-$(cd "$(dirname "$0")/../../.." && pwd)}
# The port root is the directory holding tools/: external/techreborn under the
# campaign, the checkout root in a hosted workspace (gh-slice.sh copies the
# port tree to the repo root, so the old $CLONE/external/techreborn path does
# not exist there).
PORT=$(cd "$(dirname "$0")/.." && pwd)
CTL=${CTL:-}
GAME=${GAME:-}
RES=${RES:-${HORIZON_RES:-/home/adlf/Desktop/horizon/.local/horizon-client/26.3}}
SOCK=${SOCK:-/tmp/opencode/techreborn-e2e.sock}
SELFTEST=${SELFTEST:-0}
KEEP=${KEEP:-0}
WORLD=TechRebornE2E
# Where the arena stands: the End's void, far from the central island.
X0=200
SX=$((X0 + 2))
GENERATOR=techreborn:solid_fuel_generator
CABLE=techreborn:copper_cable
FURNACE=techreborn:electric_furnace
GRINDER=techreborn:grinder

command -v jq >/dev/null || { echo "missing jq (every assertion parses a ctl reply)" >&2; exit 1; }
[ -n "$CTL" ] || {
    echo "CTL is unset: eval \"\$(ports/tools/launcher-game.sh env techreborn)\"" >&2
    exit 1
}
[ -x "$CTL" ] || { echo "missing horizon-ctl: $CTL" >&2; exit 1; }
[ -n "$GAME" ] || {
    echo "GAME is unset: the SDK package is compiled into the game by the launcher." >&2
    echo "  ports/tools/launcher-game.sh build techreborn --port external/techreborn" >&2
    echo "  eval \"\$(ports/tools/launcher-game.sh env techreborn)\"" >&2
    exit 1
}
[ -x "$GAME" ] || { echo "missing horizon-client: $GAME" >&2; exit 1; }
[ -d "$RES/assets" ] || { echo "missing prepared resources: $RES" >&2; exit 1; }

SCRATCH=$(mktemp -d /tmp/opencode/techreborn-home.XXXXXX)
export HORIZON_HOME=$SCRATCH/game
export HORIZON_LAUNCHER_HOME=$SCRATCH/launcher
export XDG_DATA_HOME=$SCRATCH/data
export XDG_CONFIG_HOME=$SCRATCH/config
export HORIZON_NO_AUDIO=1
mkdir -p "$(dirname "$SOCK")" "$XDG_CONFIG_HOME"
rm -f "$SOCK"

ctl() { "$CTL" --socket "$SOCK" "$@"; }
say() { ctl chat "/$1" >/dev/null; }
fail() { echo "FAIL: $*" >&2; ctl logs --lines 60 >&2 || true; exit 1; }
on_error() { echo "FAIL: line $1: '$2' exited $?" >&2; ctl logs --lines 40 >&2 || true; }
trap 'on_error "$LINENO" "$BASH_COMMAND"' ERR

cleanup() {
    local status=$?
    ctl quit >/dev/null 2>&1 || true
    sleep 1
    if [ "$KEEP" = 1 ]; then
        echo "kept scratch: $SCRATCH" >&2
    else
        rm -rf "$SCRATCH" 2>/dev/null || true
    fi
    # Last line of every run: `check-e2e-logs.py` reads it as the verdict.
    echo "EXIT:$status"
}
trap cleanup EXIT

launch() { # launch [WORLD]
    local world=${1:-$WORLD}
    rm -f "$SOCK"
    cd "$SCRATCH"
    # --offscreen, not --headless: phase R clicks a menu slot, and the control
    # client's click path needs a renderer (`gui_origin`), which --offscreen
    # provides without a window; it also lets `ctl screenshot` capture the GUI.
    "$CTL" --socket "$SOCK" launch --game "$GAME" --world "$world" --seed 20261105 --creative \
        --offscreen --wait --resources "$RES" >/dev/null
    ctl wait-ready 120 >/dev/null
    ctl wait 40 >/dev/null
}

block_name() { ctl block "$1" "$2" "$3" | jq -r '.block // empty'; }
block_state() { ctl block "$1" "$2" "$3" | jq -r '.state // empty'; }
state_field() { tr ',' '\n' <<<"$1" | grep -m1 -o "$2=[^],]*" | cut -d= -f2; }

# The End's void at X0: a stone floor and clear air above it. The player is
# teleported first, so the chunks the fills touch are loaded.
arena() {
    ctl command "execute in minecraft:the_end run tp @s $X0.5 104 0.5" >/dev/null
    local loaded=false
    for _ in $(seq 1 120); do
        ctl wait 5 >/dev/null
        if [ "$(ctl block "$X0" 100 0 | jq -r '.loaded // false')" = true ] \
            && [ "$(ctl block "$((X0 - 2))" 100 -52 | jq -r '.loaded // false')" = true ] \
            && [ "$(ctl block "$((X0 + 4))" 100 60 | jq -r '.loaded // false')" = true ]; then
            loaded=true
            break
        fi
    done
    [ "$loaded" = true ] || fail "the End arena chunk never loaded"
    ctl command "execute in minecraft:the_end run fill $((X0 - 2)) 100 -52 $((X0 + 4)) 100 60 minecraft:stone" >/dev/null
    ctl wait 6 >/dev/null
    ctl command "execute in minecraft:the_end run fill $((X0 - 2)) 101 -52 $((X0 + 4)) 108 60 minecraft:air" >/dev/null
    ctl wait 6 >/dev/null
    ctl command "execute in minecraft:the_end run kill @e[type=!player]" >/dev/null
    # No wandering enderman may touch a cable: a shock empties it, and the energy
    # balance below counts every buffer.
    ctl command "gamerule spawn_mobs false" >/dev/null
    ctl command "execute in minecraft:the_end run tp @s $X0.5 101 0.5" >/dev/null
    ctl wait 20
    [ "$(block_name "$X0" 100 0)" = "minecraft:stone" ] || fail "the arena floor is not stone"
    [ "$(block_name "$X0" 101 0)" = "minecraft:air" ] || fail "the arena air above the floor is not air"
}

# `/techreborn info X Y Z`: the line, then the parsed fields in ENERGY,
# CAPACITY, ACTIVE, BURN, BURN_TOTAL, COOK, COOK_TOTAL, INPUT, OUTPUT, TIME.
info() { # info X Y Z
    say "techreborn info $1 $2 $3"
    ctl wait 12 >/dev/null
    # The block id before `at` tells the info line from a command's own feedback
    # ("Tech Reborn at [x, y, z]: …").
    INFO_LINE=$(ctl messages 12 | jq -r '.chat[]' | grep -m1 -E 'Tech Reborn \S+ at \[' || true)
    [ -n "$INFO_LINE" ] || fail "no /techreborn info reply"
    eval "$(python3 "$PORT/tools/parse_info.py" "$INFO_LINE")"
    [ "${ok:-0}" = 1 ] || fail "the info line did not parse: $INFO_LINE"
    echo "  $INFO_LINE" >&2
}

expect_energy() { [ "$ENERGY" = "$1" ] || fail "the block holds $ENERGY E, expected $1"; }
expect_active() { [ "$ACTIVE" = "$1" ] || fail "the block reads active=$ACTIVE, expected $1"; }

# A block placed with `setblock`, read back to prove the id resolved.
place() { # place X Y Z ID
    ctl command "execute in minecraft:the_end run setblock $1 $2 $3 $4" >/dev/null || true
    ctl wait 4 >/dev/null
    local name
    name=$(block_name "$1" "$2" "$3")
    [ "$name" = "$4" ] || fail "the block at $1,$2,$3 is '$name', expected $4"
}

# `ctl container X Y Z ITEM COUNT` fills the block entity's first empty slot.
give_to() { # give_to X Y Z ITEM [COUNT]
    ctl container "$1" "$2" "$3" "$4" "${5:-1}" >/dev/null
    ctl wait 6 >/dev/null
}

echo "== launch (The End arena, the one package carries content and code) =="
launch
arena

ctl command "item replace entity @s hotbar.0 with $GENERATOR 1" >/dev/null
ctl command "item replace entity @s hotbar.1 with $CABLE 1" >/dev/null
ctl command "item replace entity @s hotbar.2 with $FURNACE 1" >/dev/null
ctl command "item replace entity @s hotbar.3 with techreborn:wood_plate 1" >/dev/null
ctl command "item replace entity @s hotbar.4 with techreborn:wrench 1" >/dev/null
ctl wait 4 >/dev/null
ctl inventory | jq -e --arg g "$GENERATOR" --arg c "$CABLE" --arg f "$FURNACE" \
    '[.hotbar[], .main[] | .item] | (index($g) != null) and (index($c) != null) and (index($f) != null) and (index("techreborn:wood_plate") != null) and (index("techreborn:wrench") != null)' >/dev/null \
    || fail "the items did not register: $(ctl inventory | jq -c '{hotbar,main}')"
echo "  the generator, cable, furnace, wooden plate and wrench items registered"

echo "== P: a machine placed from its item faces the placer =="
# `BlockMachineBase.setPlacedBy`: facing = `placer.getDirection().getOpposite()`.
# Standing west of the block and looking east at it, the front ends up west.
place_facing() { # place_facing X Z FROM_DX FROM_DZ EXPECTED
    local x=$1 z=$2 dx=$3 dz=$4 expected=$5
    ctl command "execute in minecraft:the_end run tp @s $((x + dx)).5 101 $((z + dz)).5" >/dev/null
    ctl wait 6 >/dev/null
    ctl look-at-block "$x" 100 "$z" up >/dev/null
    ctl wait 2 >/dev/null
    ctl command "item replace entity @s hotbar.0 with $GENERATOR 1" >/dev/null
    ctl select 1 >/dev/null
    ctl place "$x" 101 "$z" --item "$GENERATOR" >/dev/null
    ctl wait 6 >/dev/null
    local placed facing
    placed=$(block_state "$x" 101 "$z")
    [ "$(block_name "$x" 101 "$z")" = "$GENERATOR" ] || fail "the generator did not place at $x,101,$z: $placed"
    facing=$(state_field "$placed" facing)
    [ "$facing" = "$expected" ] || fail "the generator at $x,101,$z faces '$facing', expected $expected ($placed)"
    [ "$(state_field "$placed" active)" = "false" ] || fail "a fresh generator reads active: $placed"
    echo "  placed from [$dx, $dz] looking at it: facing $facing, $placed"
}
place_facing "$SX" 0 -2 0 west
place_facing "$SX" -8 2 0 east
place_facing "$SX" -12 0 -2 north

echo "== A: a generator is empty and inactive =="
place "$SX" 101 4 "$GENERATOR"
info "$SX" 101 4
expect_energy 0
expect_active false
[ "$CAPACITY" = 10000 ] || fail "the generator's buffer is $CAPACITY E, expected 10,000"
[ "$INPUT" = empty ] || fail "a fresh generator holds $INPUT"

echo "== B: a non-fuel item in the fuel slot makes no energy and is kept =="
give_to "$SX" 101 4 minecraft:dirt
info "$SX" 101 4
[ "$INPUT" = "minecraft:dirtx1" ] || fail "the fuel slot holds $INPUT, expected one dirt"
ctl wait 40 >/dev/null
info "$SX" 101 4
expect_energy 0
[ "$INPUT" = "minecraft:dirtx1" ] || fail "the dirt was used up: $INPUT"
expect_active false
echo "  still $ENERGY E after 40 ticks, fuel $INPUT"

echo "== C: one coal is 400 burn steps, exactly 4,000 E =="
place "$SX" 101 -4 "$GENERATOR"
give_to "$SX" 101 -4 minecraft:coal
ctl wait 460 >/dev/null
info "$SX" 101 -4
if [ "$SELFTEST" = 1 ]; then
    # The inverted assertion is checked at the end, together with H's, so a
    # selftest run reaches the new phase instead of stopping here.
    C_ENERGY=$ENERGY
else
    expect_energy 4000
fi
[ "$BURN" = 0 ] || fail "the coal has $BURN steps left, expected 0"
[ "$BURN_TOTAL" = 0 ] || fail "the burn total is $BURN_TOTAL, expected 0 once the fuel is spent"
expect_active false
[ "$INPUT" = empty ] || fail "the fuel slot still holds $INPUT"
echo "  one coal: $ENERGY E, $BURN/$BURN_TOTAL steps, active=$ACTIVE"

echo "== D: control — a furnace with no energy idles =="
place "$SX" 101 8 "$FURNACE"
give_to "$SX" 101 8 minecraft:raw_iron
ctl wait 120 >/dev/null
info "$SX" 101 8
expect_energy 0
# Upstream reads `active` as "a recipe is current", not "burning": the recipe
# and its 200 ticks are known the moment the input arrives, so `active=true`
# here is faithful. Nothing cooks without energy.
[ "$COOK_TOTAL" = 200 ] || fail "the unpowered furnace's recipe total is $COOK_TOTAL, expected the recipe's 200 ticks"
[ "$COOK" = 0 ] || fail "the unpowered furnace cooked $COOK ticks"
[ "$OUTPUT" = empty ] || fail "the unpowered furnace produced $OUTPUT"
ctl wait 100 >/dev/null
info "$SX" 101 8
[ "$COOK" = 0 ] || fail "the unpowered furnace reached cook $COOK after another 100 ticks"
[ "$OUTPUT" = empty ] || fail "the unpowered furnace produced $OUTPUT"
ctl container "$SX" 101 8 | jq -e '.slots[1] == null' >/dev/null \
    || fail "the unpowered furnace's output slot is not empty"
echo "  raw iron with no energy: cook $COOK/$COOK_TOTAL after 220 ticks, out $OUTPUT"

echo "== E: 1,000 E smelts one raw iron in the recipe's 200 ticks for 200 E =="
say "techreborn energy $SX 101 8 1000"
ctl wait 12 >/dev/null
info "$SX" 101 8
START=$ENERGY
[ "$START" -le 1000 ] && [ "$START" -ge 980 ] || fail "the harness set $START E, expected about 1,000"
ctl wait 240 >/dev/null
info "$SX" 101 8
[ "$OUTPUT" = "minecraft:iron_ingotx1" ] || fail "the furnace produced $OUTPUT, expected one iron ingot"
[ "$INPUT" = empty ] || fail "the furnace still holds $INPUT in its input slot"
expect_energy 800
expect_active false
ctl container "$SX" 101 8 | jq -e '.slots[1].item == "minecraft:iron_ingot"' >/dev/null \
    || fail "the output slot does not hold an iron ingot: $(ctl container "$SX" 101 8 | jq -c .slots)"
echo "  one iron ingot, $START -> $ENERGY E (200 ticks at 1 E a tick)"

echo "== F: generator -> cable -> furnace smelts, and the energy balances =="
place "$SX" 101 12 "$GENERATOR"
place "$SX" 101 13 "$CABLE"
place "$SX" 101 14 "$FURNACE"
give_to "$SX" 101 14 minecraft:raw_iron
give_to "$SX" 101 12 minecraft:coal
ctl wait 560 >/dev/null
info "$SX" 101 14
[ "$OUTPUT" = "minecraft:iron_ingotx1" ] || fail "the cable did not feed the furnace: out $OUTPUT"
FURNACE_E=$ENERGY
info "$SX" 101 12
GENERATOR_E=$ENERGY
info "$SX" 101 13
CABLE_E=$ENERGY
TOTAL=$((GENERATOR_E + CABLE_E + FURNACE_E))
# One coal is 4,000 E and one iron ingot costs 200: 3,800 is left in the three
# buffers, wherever the split fell. Energy is moved, never made.
[ "$TOTAL" -eq 3800 ] || fail "the three buffers hold $TOTAL E ($GENERATOR_E + $CABLE_E + $FURNACE_E), expected 3,800 (4,000 - 200)"
echo "  one iron ingot: generator $GENERATOR_E + cable $CABLE_E + furnace $FURNACE_E = $TOTAL E"

echo "== G: differential — no cable, no energy arrives =="
place "$SX" 101 18 "$GENERATOR"
place "$SX" 101 19 "$FURNACE"
give_to "$SX" 101 19 minecraft:raw_iron
give_to "$SX" 101 18 minecraft:coal
ctl wait 300 >/dev/null
info "$SX" 101 18
GENERATOR_E=$ENERGY
[ "$GENERATOR_E" -gt 2000 ] || fail "the lone generator made $GENERATOR_E E in 300 ticks, expected more than 2,000"
info "$SX" 101 19
expect_energy 0
[ "$OUTPUT" = empty ] || fail "the furnace smelted $OUTPUT without a cable"
echo "  generator $GENERATOR_E E beside a furnace holding $ENERGY E: nothing crossed without the cable"

# The player's own health, as `ctl state` reports it (health may print 20 or 20.0).
health() { ctl state | jq -r '.player.health'; }
same_number() { awk -v a="$1" -v b="$2" 'BEGIN { exit !(a + 0 == b + 0) }'; }

echo "== H: a charged cable shocks a living entity and is emptied =="
# `CableBlock.entityInside` + `CableBlockEntity.setEnergy(0)`: the copper cable
# is bare (`canKill`), so a living entity inside a cable that holds energy takes
# one electric-shock damage and the cable is emptied.
place "$SX" 101 -16 "$CABLE"
say "techreborn energy $SX 101 -16 500"
ctl wait 12 >/dev/null
info "$SX" 101 -16
[ "$ENERGY" = 500 ] || fail "the harness set $ENERGY E, expected 500"
ctl command "gamemode survival @s" >/dev/null
# The shock's damage type has effects=burning; fire resistance isolates the 1 damage.
ctl command "effect give @s minecraft:fire_resistance 30 0" >/dev/null
# Natural regeneration would heal the 1 point back before the read (the player is at full food).
ctl command "gamerule natural_health_regeneration false" >/dev/null
ctl wait 4 >/dev/null
H_BEFORE=$(health)
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -15.5" >/dev/null
ctl wait 20 >/dev/null
H_HEALTH=$(health)
info "$SX" 101 -16
echo "  health $H_BEFORE -> $H_HEALTH, cable $ENERGY E"
[ "$ENERGY" = 0 ] || fail "the charged cable kept $ENERGY E after the shock"
H_EXPECTED=$(awk -v h="$H_BEFORE" 'BEGIN { print h - 1 }')
same_number "$H_HEALTH" "$H_EXPECTED" || fail "the shock took $H_BEFORE -> $H_HEALTH health, expected exactly one point"
# DIFFERENTIAL: the same touch on an empty cable changes nothing.
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -9.5" >/dev/null
ctl wait 10 >/dev/null
H_BEFORE=$(health)
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -15.5" >/dev/null
ctl wait 20 >/dev/null
H_AFTER=$(health)
same_number "$H_AFTER" "$H_BEFORE" || fail "an empty cable still hurt: $H_BEFORE -> $H_AFTER"
ctl command "gamemode creative @s" >/dev/null
ctl command "effect clear @s" >/dev/null || true
ctl command "gamerule natural_health_regeneration true" >/dev/null
echo "  an empty cable left health at $H_AFTER"

echo "== I: the generator's battery slot takes the buffer's charge =="
# `PowerAcceptorBlockEntity.discharge(1)`: the machine's buffer fills the battery in
# slot 1, at most 32 E a tick (`BatteryItem`'s rate).
place "$SX" 101 16 "$GENERATOR"
say "techreborn energy $SX 101 16 1000"
ctl wait 12 >/dev/null
info "$SX" 101 16
I_START=$ENERGY
[ "$I_START" = 1000 ] || fail "the harness set $I_START E, expected 1,000"
# `item replace block` targets a declared container slot; `ctl container` fills the
# first empty one, which is the fuel slot here.
ctl command "item replace block $SX 101 16 container.1 with techreborn:red_cell_battery 1" >/dev/null
ctl wait 30 >/dev/null
info "$SX" 101 16
I_ENERGY=$ENERGY
I_BATTERY=${BATTERY##*/}
[ "$BATTERY" != empty ] || fail "the battery slot is empty after the replace"
[ "$I_BATTERY" -gt 0 ] || fail "the battery holds $I_BATTERY E, expected a charge"
[ $((I_BATTERY + I_ENERGY)) -eq "$I_START" ] || fail "the battery holds $I_BATTERY E and the buffer $I_ENERGY E, expected them to add up to $I_START (the buffer's loss is the battery's gain)"
echo "  buffer $I_START -> $I_ENERGY E, battery $I_BATTERY E (charged by exactly the buffer it lost)"
# CONTROL: the same buffer with no battery in the slot is unchanged.
place "$SX" 101 20 "$GENERATOR"
say "techreborn energy $SX 101 20 1000"
ctl wait 12 >/dev/null
ctl wait 30 >/dev/null
info "$SX" 101 20
expect_energy 1000
echo "  an empty battery slot left the buffer at $ENERGY E"

echo "== J: the furnace's battery slot charges the buffer =="
# `PowerAcceptorBlockEntity.charge(2)`: the battery in slot 2 gives the machine's
# buffer energy before the recipe logic runs.
place "$SX" 101 -20 "$FURNACE"
# A battery that already holds energy: its registered component in the item argument.
# The furnace charges from it at once, so the assertion is the sum, not the first read.
ctl command "item replace block $SX 101 -20 container.2 with techreborn:red_cell_battery[techreborn:energy=800] 1" >/dev/null
ctl wait 30 >/dev/null
info "$SX" 101 -20
J_ENERGY=$ENERGY
J_BATTERY=${BATTERY##*/}
[ "$BATTERY" != empty ] || fail "the battery slot is empty after the replace"
[ "$J_ENERGY" -gt 0 ] || fail "the furnace buffer stayed at $J_ENERGY E with a charged battery"
[ "$J_BATTERY" -lt 800 ] || fail "the battery holds $J_BATTERY E, expected less than the 800 E it was given"
[ $((J_ENERGY + J_BATTERY)) -eq 800 ] || fail "the battery holds $J_BATTERY E and the buffer $J_ENERGY E, expected them to add up to 800 (the battery's loss is the buffer's gain)"
echo "  buffer 0 -> $J_ENERGY E, battery 800 -> $J_BATTERY E (the battery's loss is the buffer's gain)"
# CONTROL: an empty battery in the same slot gives nothing.
place "$SX" 101 -18 "$FURNACE"
ctl command "item replace block $SX 101 -18 container.2 with techreborn:red_cell_battery 1" >/dev/null
ctl wait 30 >/dev/null
info "$SX" 101 -18
expect_energy 0
echo "  an empty battery left the buffer at $ENERGY E"

echo "== K: redstone control gates POWER_IO with a lever =="
# Upstream `RedstoneConfiguration.isActive`: IGNORED runs always, ENABLED_ON only while
# a neighbour powers the machine, ENABLED_OFF only while none does.
# `PowerAcceptorBlockEntity.getMaxInput`/`getMaxOutput` answer 0 while POWER_IO is
# inactive, so the furnace's `charge(2)` moves nothing: buffer and battery unchanged.
lever() { # lever X Y Z powered
    ctl command "execute in minecraft:the_end run setblock $1 $2 $3 minecraft:lever[face=floor,facing=north,powered=$4]" >/dev/null
    ctl wait 4 >/dev/null
}
redstone_mode() { # redstone_mode X Y Z ELEMENT STATE
    say "techreborn redstone $1 $2 $3 $4 $5"
    ctl wait 8 >/dev/null
}
# A furnace with its lever and mode set BEFORE the battery goes in: the gate is
# already in force when the battery arrives, so a gated case starts from 0 E.
furnace_with_battery() { # furnace_with_battery Z LEVER_POWERED ELEMENT STATE
    place "$SX" 101 "$1" "$FURNACE"
    lever "$SX" 101 $(($1 - 1)) "$2"
    redstone_mode "$SX" 101 "$1" "$3" "$4"
    ctl command "item replace block $SX 101 $1 container.2 with techreborn:red_cell_battery[techreborn:energy=800] 1" >/dev/null
    ctl wait 6 >/dev/null
}

# K1: ENABLED_ON is gated while the lever is off, and charges once it is on.
furnace_with_battery -24 false power_io enabled_on
info "$SX" 101 -24
case ",$REDSTONE," in *",power_io:ENABLED_ON,"*) ;; *) fail "the info line reads redstone=$REDSTONE, expected power_io:ENABLED_ON" ;; esac
ctl wait 20 >/dev/null
info "$SX" 101 -24
K1_GATED_ENERGY=$ENERGY
K1_GATED_BATTERY=${BATTERY##*/}
[ "$K1_GATED_ENERGY" = 0 ] || fail "the gated furnace charged to $K1_GATED_ENERGY E with the lever off"
[ "$K1_GATED_BATTERY" = 800 ] || fail "the gated furnace's battery moved to $K1_GATED_BATTERY E"
lever "$SX" 101 -25 true
ctl wait 20 >/dev/null
info "$SX" 101 -24
K1_ON_ENERGY=$ENERGY
K1_ON_BATTERY=${BATTERY##*/}
[ "$K1_ON_ENERGY" -gt 0 ] || fail "the powered furnace charged nothing ($K1_ON_ENERGY E)"
[ $((K1_ON_ENERGY + K1_ON_BATTERY)) -eq 800 ] || fail "buffer $K1_ON_ENERGY + battery $K1_ON_BATTERY do not add up to 800"
echo "  ENABLED_ON: lever off -> $K1_GATED_ENERGY E (battery $K1_GATED_BATTERY); lever on -> $K1_ON_ENERGY E (battery $K1_ON_BATTERY)"

# K2: ENABLED_OFF is the inverse: gated while powered, charges when the lever is off.
furnace_with_battery -28 true power_io enabled_off
ctl wait 20 >/dev/null
info "$SX" 101 -28
K2_GATED_ENERGY=$ENERGY
K2_GATED_BATTERY=${BATTERY##*/}
[ "$K2_GATED_ENERGY" = 0 ] || fail "the ENABLED_OFF furnace charged to $K2_GATED_ENERGY E with the lever on"
[ "$K2_GATED_BATTERY" = 800 ] || fail "the ENABLED_OFF furnace's battery moved to $K2_GATED_BATTERY E"
lever "$SX" 101 -29 false
ctl wait 20 >/dev/null
info "$SX" 101 -28
[ "$ENERGY" -gt 0 ] || fail "the unpowered ENABLED_OFF furnace charged nothing ($ENERGY E)"
echo "  ENABLED_OFF: lever on -> $K2_GATED_ENERGY E (battery $K2_GATED_BATTERY); lever off -> $ENERGY E (battery ${BATTERY##*/})"

# K3: CONTROL — IGNORED charges with the lever on: the lever alone gates nothing.
furnace_with_battery -32 true power_io ignored
ctl wait 20 >/dev/null
info "$SX" 101 -32
[ "$ENERGY" -gt 0 ] || fail "the IGNORED furnace charged nothing with the lever on ($ENERGY E)"
echo "  IGNORED: lever on -> $ENERGY E (battery ${BATTERY##*/})"

# The setter refuses what upstream has no name for.
say "techreborn redstone $SX 101 -32 bogus ignored"
ctl wait 8 >/dev/null
ctl messages 8 | jq -r '.chat[]' | grep -q "unknown redstone element" \
    || fail "an unknown redstone element was not refused: $(ctl messages 8 | jq -c .chat)"

echo "== L: POWER_IO gates a cable's push into the furnace =="
# Upstream `SimpleSidedEnergyContainer.getMaxInsert` answers 0 while POWER_IO is
# inactive, so an insert from a cable moves nothing. The furnace's declared
# buffer is a fixed declaration at this pin (recorded in notes.md) and both ends
# of this pair are this port's own code, so the cable makes the decision:
# can_insert is false while the element is inactive.
place "$SX" 101 -36 "$FURNACE"
place "$SX" 101 -37 "$CABLE"
lever "$SX" 101 -35 true
redstone_mode "$SX" 101 -36 power_io enabled_off
say "techreborn energy $SX 101 -37 500"
ctl wait 12 >/dev/null
info "$SX" 101 -37
[ "$ENERGY" = 500 ] || fail "the harness set $ENERGY E in the cable, expected 500"
ctl wait 20 >/dev/null
info "$SX" 101 -36
L_GATED_FURNACE=$ENERGY
info "$SX" 101 -37
L_GATED_CABLE=$ENERGY
if [ "$SELFTEST" = 1 ]; then
    # The inverted assertion is checked at the end, like C's, H's and J's.
    :
else
    [ "$L_GATED_FURNACE" = 0 ] || fail "the gated furnace took $L_GATED_FURNACE E (POWER_IO ENABLED_OFF with the lever powered)"
    [ "$L_GATED_CABLE" = 500 ] || fail "the gated cable moved to $L_GATED_CABLE E, expected 500"
fi
# DIFFERENTIAL: the same pair with the lever off lets POWER_IO run: the furnace
# gains exactly what the cable loses.
lever "$SX" 101 -35 false
ctl wait 20 >/dev/null
info "$SX" 101 -36
L_ON_FURNACE=$ENERGY
info "$SX" 101 -37
L_ON_CABLE=$ENERGY
[ "$L_ON_FURNACE" -gt 0 ] || fail "the un-gated furnace took nothing ($L_ON_FURNACE E)"
[ $((L_ON_FURNACE + L_ON_CABLE)) -eq 500 ] || fail "cable $L_ON_CABLE E + furnace $L_ON_FURNACE E do not add up to 500"
echo "  gated: cable $L_GATED_CABLE E -> furnace $L_GATED_FURNACE E; lever off: cable $L_ON_CABLE E -> furnace $L_ON_FURNACE E"

echo "== M: POWER_IO gates a cable's pull from the generator =="
# Upstream `SimpleSidedEnergyContainer.getMaxExtract` answers 0 while POWER_IO is
# inactive, so an extract from a cable moves nothing. The generator's declared
# buffer is a fixed declaration at this pin (recorded in notes.md) and both ends
# of this pair are this port's own code, so the cable makes the decision:
# can_extract is false while the element is inactive.
place "$SX" 101 -40 "$GENERATOR"
place "$SX" 101 -41 "$CABLE"
lever "$SX" 101 -39 true
redstone_mode "$SX" 101 -40 power_io enabled_off
say "techreborn energy $SX 101 -40 500"
ctl wait 12 >/dev/null
info "$SX" 101 -40
[ "$ENERGY" = 500 ] || fail "the harness set $ENERGY E in the generator, expected 500"
ctl wait 20 >/dev/null
info "$SX" 101 -40
M_GATED_GENERATOR=$ENERGY
info "$SX" 101 -41
M_GATED_CABLE=$ENERGY
if [ "$SELFTEST" = 1 ]; then
    # The inverted assertion is checked at the end, like C's, H's, J's and L's.
    :
else
    [ "$M_GATED_CABLE" = 0 ] || fail "the gated cable pulled $M_GATED_CABLE E (POWER_IO ENABLED_OFF with the lever powered)"
    [ "$M_GATED_GENERATOR" = 500 ] || fail "the gated generator moved to $M_GATED_GENERATOR E, expected 500"
fi
# DIFFERENTIAL: the same pair with the lever off lets POWER_IO run: the cable
# gains exactly what the generator loses.
lever "$SX" 101 -39 false
ctl wait 20 >/dev/null
info "$SX" 101 -41
M_ON_CABLE=$ENERGY
info "$SX" 101 -40
M_ON_GENERATOR=$ENERGY
[ "$M_ON_CABLE" -gt 0 ] || fail "the un-gated cable pulled nothing ($M_ON_CABLE E)"
[ $((M_ON_GENERATOR + M_ON_CABLE)) -eq 500 ] || fail "generator $M_ON_GENERATOR E + cable $M_ON_CABLE E do not add up to 500"
echo "  gated: generator $M_GATED_GENERATOR E -> cable $M_GATED_CABLE E; lever off: generator $M_ON_GENERATOR E -> cable $M_ON_CABLE E"

echo "== N: a wooden-plate cover shields a charged cable, a wrench strips it =="
# `CableBlock`: COVERED is a boolean state; the wooden plate covers a bare cable
# (one plate in survival), a wrench removes the cover and drops the wooden plate
# back, and only a bare cable shocks. (Upstream defect fixed: CableBlock.java:166
# gates covering on !type.canKill while copper is canKill=true, and entityInside
# ignored COVERED; the port lets the plate cover the carried copper cable and
# makes a covered cable non-shocking.)
place "$SX" 101 -46 "$CABLE"
N_STATE=$(block_state "$SX" 101 -46)
[ "$(state_field "$N_STATE" covered)" = "false" ] || fail "a fresh cable reads covered=$(state_field "$N_STATE" covered), expected false ($N_STATE)"
say "techreborn energy $SX 101 -46 500"
ctl wait 12 >/dev/null
info "$SX" 101 -46
[ "$ENERGY" = 500 ] || fail "the harness set $ENERGY E in the cable, expected 500"
[ "$COVERED" = "false" ] || fail "the info line reads covered=$COVERED, expected false"
ctl command "gamemode survival @s" >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -44.5" >/dev/null
ctl command "item replace entity @s hotbar.3 with techreborn:wood_plate 2" >/dev/null
ctl wait 6 >/dev/null
ctl select 4 >/dev/null
ctl wait 3 >/dev/null
ctl look-at-block "$SX" 101 -46 up >/dev/null
ctl wait 2 >/dev/null
ctl interact "$SX" 101 -46 >/dev/null 2>&1 || true
ctl wait 6 >/dev/null
N_STATE=$(block_state "$SX" 101 -46)
[ "$(state_field "$N_STATE" covered)" = "true" ] || fail "the wooden plate did not cover the cable: $N_STATE"
N_PLATES=$(ctl inventory | jq -r '.held.count // 0')
[ "$N_PLATES" = 1 ] || fail "the wooden plate stack holds $N_PLATES, expected 1 after one cover in survival"
info "$SX" 101 -46
[ "$COVERED" = "true" ] || fail "the covered cable's info line reads covered=$COVERED, expected true"
# The player inside the covered charged cable: health and the 500 E stay put.
ctl command "effect give @s minecraft:fire_resistance 30 0" >/dev/null
ctl command "gamerule natural_health_regeneration false" >/dev/null
ctl wait 4 >/dev/null
N_BEFORE=$(health)
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -45.5" >/dev/null
ctl wait 20 >/dev/null
N_COVERED_HEALTH=$(health)
info "$SX" 101 -46
N_COVERED_ENERGY=$ENERGY
echo "  covered: health $N_BEFORE -> $N_COVERED_HEALTH, cable $N_COVERED_ENERGY E"
same_number "$N_COVERED_HEALTH" "$N_BEFORE" || fail "the covered cable hurt the player: $N_BEFORE -> $N_COVERED_HEALTH"
[ "$N_COVERED_ENERGY" = 500 ] || fail "the covered cable kept $N_COVERED_ENERGY E, expected 500"
# DIFFERENTIAL: a bare cable in the same spot shocks for one point and empties.
place "$SX" 101 -50 "$CABLE"
say "techreborn energy $SX 101 -50 500"
ctl wait 12 >/dev/null
info "$SX" 101 -50
[ "$ENERGY" = 500 ] || fail "the harness set $ENERGY E in the bare cable, expected 500"
N_BARE_BEFORE=$(health)
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -49.5" >/dev/null
ctl wait 20 >/dev/null
N_BARE_HEALTH=$(health)
info "$SX" 101 -50
N_BARE_ENERGY=$ENERGY
N_BARE_EXPECTED=$(awk -v h="$N_BARE_BEFORE" 'BEGIN { print h - 1 }')
echo "  bare: health $N_BARE_BEFORE -> $N_BARE_HEALTH, cable $N_BARE_ENERGY E"
[ "$N_BARE_ENERGY" = 0 ] || fail "the bare cable kept $N_BARE_ENERGY E after the shock"
same_number "$N_BARE_HEALTH" "$N_BARE_EXPECTED" || fail "the bare cable took $N_BARE_BEFORE -> $N_BARE_HEALTH health, expected exactly one point"
# Wrench the covered cable back to bare: the same block still holds 500 E and
# now shocks again.
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -44.5" >/dev/null
ctl command "item replace entity @s hotbar.4 with techreborn:wrench 1" >/dev/null
ctl wait 6 >/dev/null
ctl select 5 >/dev/null
ctl wait 3 >/dev/null
ctl look-at-block "$SX" 101 -46 up >/dev/null
ctl wait 2 >/dev/null
ctl interact "$SX" 101 -46 >/dev/null 2>&1 || true
ctl wait 6 >/dev/null
N_STATE=$(block_state "$SX" 101 -46)
[ "$(state_field "$N_STATE" covered)" = "false" ] || fail "the wrench did not strip the cover: $N_STATE"
info "$SX" 101 -46
[ "$COVERED" = "false" ] || fail "the wrenched cable's info line reads covered=$COVERED, expected false"
[ "$ENERGY" = 500 ] || fail "the cable moved to $ENERGY E while being wrenched, expected 500"
N_WRENCH_BEFORE=$(health)
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -45.5" >/dev/null
ctl wait 20 >/dev/null
N_WRENCH_HEALTH=$(health)
info "$SX" 101 -46
N_WRENCH_ENERGY=$ENERGY
N_WRENCH_EXPECTED=$(awk -v h="$N_WRENCH_BEFORE" 'BEGIN { print h - 1 }')
echo "  wrenched back to bare: health $N_WRENCH_BEFORE -> $N_WRENCH_HEALTH, cable $N_WRENCH_ENERGY E"
[ "$N_WRENCH_ENERGY" = 0 ] || fail "the wrenched cable kept $N_WRENCH_ENERGY E after the shock"
same_number "$N_WRENCH_HEALTH" "$N_WRENCH_EXPECTED" || fail "the wrenched cable took $N_WRENCH_BEFORE -> $N_WRENCH_HEALTH health, expected exactly one point"
ctl command "gamemode creative @s" >/dev/null
ctl command "effect clear @s" >/dev/null || true
ctl command "gamerule natural_health_regeneration true" >/dev/null
echo "  a wooden-plate cover shields, a wrench strips it, and the bare cable shocks again"

echo "== O: a cable placed into water holds it; on dry stone it does not =="
# `CableBlock.getStateForPlacement`: WATERLOGGED = the position's fluid is water.
# The engine's pipe placement never writes it, so the cable's own
# state_for_placement rebuilds the six connections and sets waterlogged.
ctl command "execute in minecraft:the_end run setblock $SX 101 -8 minecraft:water" >/dev/null
ctl wait 4 >/dev/null
[ "$(block_name "$SX" 101 -8)" = "minecraft:water" ] || fail "the water source at $SX,101,-8 did not set"
# No look-at-block on the water: a fluid has no visible face to aim at; `place`
# clicks the solid neighbour below the target itself. Stand clear of the target
# cell (z -7.5 would floor into -8, the cell being placed into) and re-fill the
# cable slot (an earlier survival phase may have consumed it).
ctl command "item replace entity @s hotbar.1 with $CABLE 1" >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -6.5" >/dev/null
ctl wait 2 >/dev/null
O_PLACE=$(ctl place "$SX" 101 -8 --item "$CABLE" 2>&1) || fail "placing the cable into water failed: $O_PLACE"
ctl wait 6 >/dev/null
O_WET_STATE=$(block_state "$SX" 101 -8)
[ "$(block_name "$SX" 101 -8)" = "$CABLE" ] || fail "the cable did not place into the water: $O_WET_STATE"
O_WET=$(state_field "$O_WET_STATE" waterlogged)
[ "$O_WET" = "true" ] || fail "a cable placed into water reads waterlogged=$O_WET, expected true ($O_WET_STATE)"
echo "  in water: $O_WET_STATE"
# Breaking a waterlogged cable leaves its water behind (`Level.destroyBlock`
# sets the fluid's legacy block); read the state again right before the break so
# a state reset cannot be mistaken for a removal defect.
O_WET_AT_BREAK=$(block_state "$SX" 101 -8)
[ "$(state_field "$O_WET_AT_BREAK" waterlogged)" = "true" ] || fail "the waterlogged cable lost its water before the break: $O_WET_AT_BREAK"
ctl break "$SX" 101 -8 >/dev/null
ctl wait 6 >/dev/null
O_BROKEN_WET=$(block_name "$SX" 101 -8)
[ "$O_BROKEN_WET" = "minecraft:water" ] || fail "breaking the waterlogged cable left '$O_BROKEN_WET', expected the water source back"
# DIFFERENTIAL: the same placement on dry stone is not waterlogged, and its
# break leaves air. The dry spot is far from the water source (out of its
# 7-block flow), so only the cable decides.
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 -28.5" >/dev/null
ctl wait 2 >/dev/null
O_DRY_PLACE=$(ctl place "$SX" 101 -30 --item "$CABLE" 2>&1) || fail "placing the cable on dry stone failed: $O_DRY_PLACE"
ctl wait 6 >/dev/null
O_DRY_STATE=$(block_state "$SX" 101 -30)
[ "$(block_name "$SX" 101 -30)" = "$CABLE" ] || fail "the cable did not place on dry stone: $O_DRY_STATE"
O_DRY=$(state_field "$O_DRY_STATE" waterlogged)
[ "$O_DRY" = "false" ] || fail "a cable placed on dry stone reads waterlogged=$O_DRY, expected false ($O_DRY_STATE)"
echo "  on stone: $O_DRY_STATE"
ctl break "$SX" 101 -30 >/dev/null
ctl wait 6 >/dev/null
O_BROKEN_DRY=$(block_name "$SX" 101 -30)
[ "$O_BROKEN_DRY" = "minecraft:air" ] || fail "breaking the dry cable left '$O_BROKEN_DRY', expected air"
echo "  broken: the water is back where the cable held it, air where it was dry"

echo "== Q: a two-cable network pools its energy and splits it evenly =="
# `CableTickManager`: the BFS gathers every same-rate cable, pools their energy
# and splits what is left evenly. The one-hot relay this port had left the near
# cable holding most of it; a pooled network reads the same on both.
place "$SX" 101 24 "$CABLE"
place "$SX" 101 25 "$CABLE"
say "techreborn energy $SX 101 24 500"
ctl wait 12 >/dev/null
info "$SX" 101 24
Q_NEAR=$ENERGY
info "$SX" 101 25
Q_FAR=$ENERGY
echo "  two cables: $Q_NEAR E / $Q_FAR E (500 E set on the first)"
[ $((Q_NEAR + Q_FAR)) -eq 500 ] || fail "the two cables hold $((Q_NEAR + Q_FAR)) E, expected the 500 E that was set"
if [ "$SELFTEST" = 1 ]; then
    # The inverted equality is checked at the end, like C's, H's and J's.
    :
else
    [ "$Q_NEAR" = "$Q_FAR" ] || fail "the two cables hold $Q_NEAR / $Q_FAR E, expected the even split (the network did not pool)"
fi
# CONTROL: one cable alone keeps its 500 E - the split makes and voids nothing.
place "$SX" 101 30 "$CABLE"
say "techreborn energy $SX 101 30 500"
ctl wait 12 >/dev/null
info "$SX" 101 30
expect_energy 500
echo "  a lone cable keeps $ENERGY E"

echo "== Q: a generator feeds a two-cable line and the network charges both furnaces =="
place "$SX" 101 34 "$GENERATOR"
place "$SX" 101 35 "$CABLE"
place "$SX" 101 36 "$CABLE"
place "$((SX + 1))" 101 35 "$FURNACE"
place "$((SX + 1))" 101 36 "$FURNACE"
say "techreborn energy $SX 101 34 2000"
ctl wait 120 >/dev/null
info "$SX" 101 34
Q_GENERATOR=$ENERGY
info "$SX" 101 35
Q_CABLE1=$ENERGY
info "$SX" 101 36
Q_CABLE2=$ENERGY
info "$((SX + 1))" 101 35
Q_FURNACE1=$ENERGY
info "$((SX + 1))" 101 36
Q_FURNACE2=$ENERGY
Q_TOTAL=$((Q_GENERATOR + Q_CABLE1 + Q_CABLE2 + Q_FURNACE1 + Q_FURNACE2))
echo "  generator $Q_GENERATOR + cables $Q_CABLE1/$Q_CABLE2 + furnaces $Q_FURNACE1/$Q_FURNACE2 = $Q_TOTAL E"
[ "$Q_TOTAL" -eq 2000 ] || fail "the five buffers hold $Q_TOTAL E, expected the 2,000 E that was set (energy is moved, not made)"
[ "$Q_FURNACE1" -gt 0 ] || fail "the furnace beside the first cable took nothing ($Q_FURNACE1 E)"
[ "$Q_FURNACE2" -gt 0 ] || fail "the furnace beside the second cable took nothing ($Q_FURNACE2 E)"
[ "$Q_FURNACE1" = "$Q_FURNACE2" ] || fail "the two furnaces hold $Q_FURNACE1 / $Q_FURNACE2 E, expected the pooled even split"

echo "== R: the generator's GUI opens, and a clicked coal starts the burn =="
# `GuiGenerator` + `BuiltScreenHandler`: the generator's own menu (2 slots)
# opens on right-click, and the vanilla furnace's 3-slot menu opens instead
# beside it - the differential. The click path is the window's, so this run is
# --offscreen (the launch above).
R_GEN_Z=44
R_FURNACE_Z=50
place "$SX" 101 "$R_GEN_Z" "$GENERATOR"
place "$SX" 101 "$R_FURNACE_Z" "minecraft:furnace"
# Coal in hotbar.7 (slot 7); hotbar.8 stays empty so the right-click is bare.
ctl command "item replace entity @s hotbar.7 with minecraft:coal 2" >/dev/null
ctl command "item replace entity @s hotbar.8 with air" >/dev/null
ctl wait 4 >/dev/null
ctl command "gamemode survival @s" >/dev/null
ctl wait 2 >/dev/null
ctl select 9 >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((R_GEN_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$R_GEN_Z" up >/dev/null
ctl wait 2 >/dev/null
R_INTERACT=$(ctl interact "$SX" 101 "$R_GEN_Z" 2>&1) || true
echo "  interact: $R_INTERACT"
ctl wait 10 >/dev/null
R_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$R_SCREEN" >/dev/null || fail "no container screen after right-clicking the generator: $R_SCREEN"
R_TITLE=$(jq -r '[.title[]?.text] | join("")' <<<"$R_SCREEN")
R_SLOTS=$(jq -r '.slots | length' <<<"$R_SCREEN")
R_CONTAINER=$(jq -r '[.slots[] | select(.slot >= 300)] | length' <<<"$R_SCREEN")
echo "  right-clicked generator: screen '$R_TITLE', $R_SLOTS slots ($R_CONTAINER container)"
R_OURS=no
if [ "$R_TITLE" = Generator ] && [ "$R_SLOTS" = 42 ] && [ "$R_CONTAINER" = 6 ]; then
    R_OURS=yes
fi
if [ "$SELFTEST" = 1 ]; then
    # The inverted menu identity is checked at the end, with C's and H's.
    :
else
    [ "$R_OURS" = yes ] || fail "the generator's right-click opened '$R_TITLE' with $R_SLOTS slots ($R_CONTAINER container), expected the Tech Reborn menu (Generator, 42 = 6 + 36)"
fi
R_FUEL=$(jq -r '.slots[] | select(.slot == 300) | .item // "null"' <<<"$R_SCREEN")
R_BATTERY=$(jq -r '.slots[] | select(.slot == 301) | .item // "null"' <<<"$R_SCREEN")
[ "$R_FUEL" = null ] || fail "the generator's fuel slot starts with $R_FUEL"
[ "$R_BATTERY" = null ] || fail "the generator's battery slot starts with $R_BATTERY"
# The coal from the hotbar (slot 7) into the fuel slot (container slot 0 = 300).
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 300 >/dev/null
ctl wait 20 >/dev/null
R_CLICKED=$(ctl screen | jq -r '.slots[] | select(.slot == 300) | "\(.item)x\(.count)"')
echo "  fuel slot after the click: $R_CLICKED"
case "$R_CLICKED" in
    minecraft:coalx*) ;;
    *) fail "the fuel slot holds '$R_CLICKED' after the click, expected the coal" ;;
esac
info "$SX" 101 "$R_GEN_Z"
R_BURN=$BURN
R_TOTAL=$BURN_TOTAL
R_ACTIVE=$ACTIVE
R_ENERGY=$ENERGY
[ "$R_TOTAL" = 400 ] || fail "the generator's burn total is $R_TOTAL, expected 400 (one coal)"
[ "$R_BURN" -gt 0 ] || fail "the generator is not burning after the clicked coal ($R_BURN steps left)"
[ "$R_ACTIVE" = true ] || fail "the generator reads active=$R_ACTIVE while burning"
[ "$R_ENERGY" -gt 0 ] || fail "the burning generator made no energy ($R_ENERGY E)"
echo "  after the click: burn $R_BURN/$R_TOTAL, active=$R_ACTIVE, $R_ENERGY E"
# One frame of the open GUI after the click, for the read-open check (hosted: the
# e2e-shots artifact): the Tech Reborn panel, the coal in the fuel slot, the lit
# flame and the energy bar.
SHOTS=${SHOT_DIR:-$SCRATCH/shots}
mkdir -p "$SHOTS"
if [ "$SELFTEST" = 1 ]; then
    R_SHOT="$SHOTS/R-generator-menu-selftest.png"
else
    R_SHOT="$SHOTS/R-generator-menu.png"
fi
ctl screenshot "$R_SHOT" >/dev/null
ctl wait 2 >/dev/null
[ -f "$R_SHOT" ] || fail "the screenshot of the generator screen was not written: $R_SHOT"
R_SHOT_SHA=$(sha256sum "$R_SHOT" | cut -d' ' -f1)
echo "  screenshot: $R_SHOT sha256 $R_SHOT_SHA"
ctl close >/dev/null 2>&1 || true
ctl wait 6 >/dev/null
# CONTROL: the same right-click on a vanilla furnace opens the vanilla menu.
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((R_FURNACE_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$R_FURNACE_Z" up >/dev/null
ctl wait 2 >/dev/null
R_FURNACE_INTERACT=$(ctl interact "$SX" 101 "$R_FURNACE_Z" 2>&1) || true
echo "  interact: $R_FURNACE_INTERACT"
ctl wait 10 >/dev/null
R_FURNACE_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$R_FURNACE_SCREEN" >/dev/null || fail "no container screen after right-clicking the vanilla furnace: $R_FURNACE_SCREEN"
R_FURNACE_TITLE=$(jq -r '[.title[]?.text] | join("")' <<<"$R_FURNACE_SCREEN")
R_FURNACE_SLOTS=$(jq -r '.slots | length' <<<"$R_FURNACE_SCREEN")
R_FURNACE_CONTAINER=$(jq -r '[.slots[] | select(.slot >= 300)] | length' <<<"$R_FURNACE_SCREEN")
echo "  right-clicked vanilla furnace: screen '$R_FURNACE_TITLE', $R_FURNACE_SLOTS slots ($R_FURNACE_CONTAINER container)"
[ "$R_FURNACE_TITLE" = Furnace ] || fail "the vanilla furnace's right-click opened '$R_FURNACE_TITLE', expected the vanilla Furnace menu"
[ "$R_FURNACE_CONTAINER" = 3 ] || fail "the vanilla furnace's menu has $R_FURNACE_CONTAINER container slots, expected 3"
ctl close >/dev/null 2>&1 || true
ctl command "gamemode creative @s" >/dev/null
ctl wait 4 >/dev/null

echo "== S: the electric furnace's GUI opens, and a clicked input cooks with energy =="
# `GuiElectricFurnace` + `BuiltScreenHandler`: the furnace's own menu (3 slots)
# opens on right-click, with its energy bar and progress arrow; the vanilla
# furnace beside it opens the vanilla 3-slot menu - the differential. The click
# path is the window's, so this run is --offscreen (the launch above).
S_FURNACE_Z=54
S_VANILLA_Z=58
place "$SX" 101 "$S_FURNACE_Z" "$FURNACE"
place "$SX" 101 "$S_VANILLA_Z" "minecraft:furnace"
# Raw iron in hotbar.7 (slot 7); hotbar.8 stays empty so the right-click is bare.
ctl command "item replace entity @s hotbar.7 with minecraft:raw_iron 1" >/dev/null
ctl command "item replace entity @s hotbar.8 with air" >/dev/null
ctl wait 4 >/dev/null
ctl command "gamemode survival @s" >/dev/null
ctl wait 2 >/dev/null
ctl select 9 >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((S_FURNACE_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$S_FURNACE_Z" up >/dev/null
ctl wait 2 >/dev/null
S_INTERACT=$(ctl interact "$SX" 101 "$S_FURNACE_Z" 2>&1) || true
echo "  interact: $S_INTERACT"
ctl wait 10 >/dev/null
S_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$S_SCREEN" >/dev/null || fail "no container screen after right-clicking the electric furnace: $S_SCREEN"
S_TITLE=$(jq -r '[.title[]?.text] | join("")' <<<"$S_SCREEN")
S_SLOTS=$(jq -r '.slots | length' <<<"$S_SCREEN")
S_CONTAINER=$(jq -r '[.slots[] | select(.slot >= 300)] | length' <<<"$S_SCREEN")
echo "  right-clicked electric furnace: screen '$S_TITLE', $S_SLOTS slots ($S_CONTAINER container)"
S_OURS=no
if [ "$S_TITLE" = "Electric Furnace" ] && [ "$S_SLOTS" = 43 ] && [ "$S_CONTAINER" = 7 ]; then
    S_OURS=yes
fi
if [ "$SELFTEST" = 1 ]; then
    # The inverted menu identity is checked at the end.
    :
else
    [ "$S_OURS" = yes ] || fail "the electric furnace's right-click opened '$S_TITLE' with $S_SLOTS slots ($S_CONTAINER container), expected the Tech Reborn menu (Electric Furnace, 43 = 7 + 36)"
fi
# The raw iron from the hotbar (slot 7) into the input (container slot 0 = 300).
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 300 >/dev/null
ctl wait 10 >/dev/null
S_INPUT=$(ctl screen | jq -r '.slots[] | select(.slot == 300) | "\(.item)x\(.count)"')
echo "  input slot after the click: $S_INPUT"
case "$S_INPUT" in
    minecraft:raw_ironx*) ;;
    *) fail "the input slot holds '$S_INPUT' after the click, expected the raw iron" ;;
esac
# Power it so the arrow and the energy bar have something to show.
say "techreborn energy $SX 101 $S_FURNACE_Z 1000"
ctl wait 12 >/dev/null
ctl wait 120 >/dev/null
info "$SX" 101 "$S_FURNACE_Z"
S_COOK=$COOK
S_TOTAL=$COOK_TOTAL
S_ACTIVE=$ACTIVE
S_ENERGY=$ENERGY
[ "$S_TOTAL" = 200 ] || fail "the furnace's cook total is $S_TOTAL, expected 200 (raw iron)"
[ "$S_COOK" -gt 0 ] || fail "the furnace is not cooking after the clicked raw iron ($S_COOK ticks)"
[ "$S_ACTIVE" = true ] || fail "the furnace reads active=$S_ACTIVE while cooking"
[ "$S_ENERGY" -lt 1000 ] || fail "the cooking furnace spent no energy ($S_ENERGY E)"
echo "  after the click: cook $S_COOK/$S_TOTAL, active=$S_ACTIVE, $S_ENERGY E"
# One frame of the open GUI after the click, for the read-open check (hosted:
# the e2e-shots artifact): the panel, the frames, the energy bar and the partly
# filled arrow.
SHOTS=${SHOT_DIR:-$SCRATCH/shots}
mkdir -p "$SHOTS"
if [ "$SELFTEST" = 1 ]; then
    S_SHOT="$SHOTS/S-electric-furnace-menu-selftest.png"
else
    S_SHOT="$SHOTS/S-electric-furnace-menu.png"
fi
ctl screenshot "$S_SHOT" >/dev/null
ctl wait 2 >/dev/null
[ -f "$S_SHOT" ] || fail "the screenshot of the electric furnace screen was not written: $S_SHOT"
S_SHOT_SHA=$(sha256sum "$S_SHOT" | cut -d' ' -f1)
echo "  screenshot: $S_SHOT sha256 $S_SHOT_SHA"
# The cook finishes: the output slot gets the iron ingot and the buffer drops.
ctl wait 240 >/dev/null
info "$SX" 101 "$S_FURNACE_Z"
S_OUTPUT=$OUTPUT
S_DONE_ENERGY=$ENERGY
[ "$S_OUTPUT" = "minecraft:iron_ingotx1" ] || fail "the furnace produced $S_OUTPUT, expected one iron ingot"
[ "$S_DONE_ENERGY" -lt "$S_ENERGY" ] || fail "the furnace's buffer did not drop ($S_ENERGY -> $S_DONE_ENERGY E)"
echo "  the cook finished: out $S_OUTPUT, $S_ENERGY -> $S_DONE_ENERGY E"
ctl close >/dev/null 2>&1 || true
ctl wait 6 >/dev/null
# CONTROL: the same right-click on a vanilla furnace opens the vanilla menu.
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((S_VANILLA_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$S_VANILLA_Z" up >/dev/null
ctl wait 2 >/dev/null
S_VANILLA_INTERACT=$(ctl interact "$SX" 101 "$S_VANILLA_Z" 2>&1) || true
echo "  interact: $S_VANILLA_INTERACT"
ctl wait 10 >/dev/null
S_VANILLA_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$S_VANILLA_SCREEN" >/dev/null || fail "no container screen after right-clicking the vanilla furnace: $S_VANILLA_SCREEN"
S_VANILLA_TITLE=$(jq -r '[.title[]?.text] | join("")' <<<"$S_VANILLA_SCREEN")
S_VANILLA_CONTAINER=$(jq -r '[.slots[] | select(.slot >= 300)] | length' <<<"$S_VANILLA_SCREEN")
echo "  right-clicked vanilla furnace: screen '$S_VANILLA_TITLE', $S_VANILLA_CONTAINER container slots"
[ "$S_VANILLA_TITLE" = Furnace ] || fail "the vanilla furnace's right-click opened '$S_VANILLA_TITLE', expected the vanilla Furnace menu"
[ "$S_VANILLA_CONTAINER" = 3 ] || fail "the vanilla furnace's menu has $S_VANILLA_CONTAINER container slots, expected 3"
ctl close >/dev/null 2>&1 || true
ctl command "gamemode creative @s" >/dev/null
ctl wait 4 >/dev/null

echo "== T: the machine screen's redstone tab cycles the config that gates the machine =="
# `RedstoneConfigGui`: the tab at the screen's left edge opens the panel; a
# press on a row's state bar cycles IGNORED -> ENABLED_ON -> ENABLED_OFF and
# sends `SetRedstoneStatePayload` (the pin's screen_click -> menu_button). The
# pin sends a press over a slot to the slot, so the rows sit above the slots.
T_FURNACE_Z=40
place "$SX" 101 "$T_FURNACE_Z" "$FURNACE"
# The lever on the far side: the player stands at z-2 to right-click the furnace.
lever "$SX" 101 $((T_FURNACE_Z + 1)) false
ctl command "item replace entity @s hotbar.7 with air" >/dev/null
ctl command "item replace entity @s hotbar.8 with air" >/dev/null
ctl wait 4 >/dev/null
ctl command "gamemode survival @s" >/dev/null
ctl wait 2 >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((T_FURNACE_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$T_FURNACE_Z" up >/dev/null
ctl wait 2 >/dev/null
T_INTERACT=$(ctl interact "$SX" 101 "$T_FURNACE_Z" 2>&1) || true
echo "  interact: $T_INTERACT"
ctl wait 10 >/dev/null
T_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$T_SCREEN" >/dev/null || fail "no container screen after right-clicking the furnace for the redstone tab: $T_SCREEN"
# The panel origin: the 176x166 screen centred in the reported GUI.
T_UI=$(ctl ui)
T_W=$(jq -r '.gui_size[0] | floor' <<<"$T_UI")
T_H=$(jq -r '.gui_size[1] | floor' <<<"$T_UI")
case "$T_W$T_H" in ''|*[!0-9]*) fail "no GUI size to place the redstone tab: $T_UI" ;; esac
GOX=$(( (T_W - 176) / 2 ))
GOY=$(( (T_H - 166) / 2 ))
echo "  gui ${T_W}x${T_H}: panel origin $GOX,$GOY"
# The tab's centre (a 24 x 24 sprite at leftPos - 24, topPos + 6 + 86: the
# upgrades panel pushes the tab strip down, `GuiBase`'s offset) and the
# power_io row's state bar centre (row 1 of 2: 18 apart, 63 x 15 at +91).
T_TAB_X=$(( GOX - 14 ))
T_TAB_Y=$(( GOY + 103 ))
T_ROW1_X=$(( GOX + 137 ))
T_ROW1_Y=$(( GOY + 33 ))
# DIFFERENTIAL: the same press with the tab closed changes nothing.
ctl click-at "$T_ROW1_X" "$T_ROW1_Y" >/dev/null
ctl wait 8 >/dev/null
info "$SX" 101 "$T_FURNACE_Z"
T_CLOSED=$REDSTONE
case ",$T_CLOSED," in
    *",power_io:IGNORED,"*) ;;
    *) fail "a press on the closed tab's row changed the config: $T_CLOSED" ;;
esac
# Open the tab, then cycle power_io once (IGNORED -> ENABLED_ON).
ctl click-at "$T_TAB_X" "$T_TAB_Y" >/dev/null
ctl wait 6 >/dev/null
ctl click-at "$T_ROW1_X" "$T_ROW1_Y" >/dev/null
ctl wait 10 >/dev/null
T_NBT=$(ctl command "data get block $SX 101 $T_FURNACE_Z redstoneConfig.elements.power_io" 2>&1 || true)
echo "  data get: $T_NBT"
case "$T_NBT" in
    *ENABLED_ON*) ;;
    *) fail "the saved config does not read power_io ENABLED_ON: $T_NBT" ;;
esac
info "$SX" 101 "$T_FURNACE_Z"
T_OPEN=$REDSTONE
T_OURS=no
case ",$T_OPEN," in
    *",power_io:ENABLED_ON,"*) T_OURS=yes ;;
esac
case ",$T_OPEN," in
    *",item_io:IGNORED,"*) ;;
    *) fail "the power_io row press moved item_io too: $T_OPEN" ;;
esac
if [ "$SELFTEST" = 1 ]; then
    # The inverted tab identity is checked at the end.
    :
else
    [ "$T_OURS" = yes ] || fail "the redstone tab left power_io at '${T_OPEN:-?}', expected ENABLED_ON after one press (from IGNORED)"
fi
# One frame of the open tab, for the read-open check (hosted: e2e-shots).
if [ "$SELFTEST" = 1 ]; then
    T_SHOT="$SHOTS/T-redstone-tab-selftest.png"
else
    T_SHOT="$SHOTS/T-redstone-tab.png"
fi
ctl screenshot "$T_SHOT" >/dev/null
ctl wait 2 >/dev/null
[ -f "$T_SHOT" ] || fail "the screenshot of the redstone tab was not written: $T_SHOT"
T_SHOT_SHA=$(sha256sum "$T_SHOT" | cut -d' ' -f1)
echo "  screenshot: $T_SHOT sha256 $T_SHOT_SHA"
# The GUI-set state gates the machine: ENABLED_ON with the lever off charges
# nothing from the battery; powering the lever lets it charge.
ctl command "item replace block $SX 101 $T_FURNACE_Z container.2 with techreborn:red_cell_battery[techreborn:energy=800] 1" >/dev/null
ctl wait 20 >/dev/null
info "$SX" 101 "$T_FURNACE_Z"
T_GATED_ENERGY=$ENERGY
T_GATED_BATTERY=${BATTERY##*/}
[ "$T_GATED_ENERGY" = 0 ] || fail "the ENABLED_ON furnace charged to $T_GATED_ENERGY E with the lever off"
[ "$T_GATED_BATTERY" = 800 ] || fail "the ENABLED_ON furnace's battery moved to $T_GATED_BATTERY E"
lever "$SX" 101 $((T_FURNACE_Z + 1)) true
ctl wait 20 >/dev/null
info "$SX" 101 "$T_FURNACE_Z"
[ "$ENERGY" -gt 0 ] || fail "the lever-powered furnace charged nothing ($ENERGY E) after the tab set ENABLED_ON"
echo "  the tab-set ENABLED_ON gates the charge: lever off -> $T_GATED_ENERGY E (battery $T_GATED_BATTERY); lever on -> $ENERGY E (battery ${BATTERY##*/})"
ctl close >/dev/null 2>&1 || true
ctl command "gamemode creative @s" >/dev/null
ctl wait 4 >/dev/null

echo "== U: the machine screen's slot tab locks a container slot =="
# `SlotConfigGui` + `SlotConfiguration`: the tab below the redstone tab opens the
# slot panel; a slot button selects a slot and the Auto Input bar toggles its
# saved `slotConfig.slot_<i>.input`. A locked input slot refuses the shared
# insertion path (`Container.canPlaceItem` -> the part's `can_place_item`):
# `/loot insert` moves nothing, and moves the item once the toggle is pressed back.
U_FURNACE_Z=44
place "$SX" 101 "$U_FURNACE_Z" "$FURNACE"
ctl command "item replace entity @s hotbar.7 with air" >/dev/null
ctl command "item replace entity @s hotbar.8 with air" >/dev/null
ctl wait 4 >/dev/null
ctl command "gamemode survival @s" >/dev/null
ctl wait 2 >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((U_FURNACE_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$U_FURNACE_Z" up >/dev/null
ctl wait 2 >/dev/null
U_INTERACT=$(ctl interact "$SX" 101 "$U_FURNACE_Z" 2>&1) || true
echo "  interact: $U_INTERACT"
ctl wait 10 >/dev/null
U_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$U_SCREEN" >/dev/null || fail "no container screen after right-clicking the furnace for the slot tab: $U_SCREEN"
U_UI=$(ctl ui)
U_W=$(jq -r '.gui_size[0] | floor' <<<"$U_UI")
U_H=$(jq -r '.gui_size[1] | floor' <<<"$U_UI")
case "$U_W$U_H" in ''|*[!0-9]*) fail "no GUI size to place the slot tab: $U_UI" ;; esac
UOX=$(( (U_W - 176) / 2 ))
UOY=$(( (U_H - 166) / 2 ))
echo "  gui ${U_W}x${U_H}: panel origin $UOX,$UOY"
# The slot tab's centre (24 x 24 at leftPos - 24, topPos + 30 + 86, below the
# upgrades panel), slot 0's button (18 x 18 at 10, 10) and the Auto Input
# bar's centre (63 x 15 at 101, 8).
U_TAB_X=$(( UOX - 14 ))
U_TAB_Y=$(( UOY + 127 ))
U_SLOT_X=$(( UOX + 19 ))
U_SLOT_Y=$(( UOY + 19 ))
U_IN_X=$(( UOX + 132 ))
U_IN_Y=$(( UOY + 15 ))
# DIFFERENTIAL: the same toggle press with the tab closed changes nothing.
ctl click-at "$U_IN_X" "$U_IN_Y" >/dev/null
ctl wait 8 >/dev/null
U_NBT=$(ctl command "data get block $SX 101 $U_FURNACE_Z slotConfig.slot_0.input" 2>&1 || true)
echo "  data get (tab closed): $U_NBT"
case "$U_NBT" in
    *"0b"*|*"1b"*) fail "a press on the closed slot tab changed the config: $U_NBT" ;;
esac
# Open the tab, select slot 0, lock its input.
ctl click-at "$U_TAB_X" "$U_TAB_Y" >/dev/null
ctl wait 6 >/dev/null
ctl click-at "$U_SLOT_X" "$U_SLOT_Y" >/dev/null
ctl wait 6 >/dev/null
ctl click-at "$U_IN_X" "$U_IN_Y" >/dev/null
ctl wait 10 >/dev/null
U_LOCK_NBT=$(ctl command "data get block $SX 101 $U_FURNACE_Z slotConfig.slot_0.input" 2>&1 || true)
echo "  data get (input locked): $U_LOCK_NBT"
case "$U_LOCK_NBT" in
    *"0b"*) ;;
    *) fail "the saved input lock does not read 0b: $U_LOCK_NBT" ;;
esac
info "$SX" 101 "$U_FURNACE_Z"
U_SLOTS=$SLOTS
U_OURS=no
case ",$U_SLOTS," in
    *"0:in=off"*) U_OURS=yes ;;
esac
if [ "$SELFTEST" = 1 ]; then
    # The inverted lock identity is checked at the end.
    :
else
    [ "$U_OURS" = yes ] || fail "the info line reads slots=$U_SLOTS, expected slot 0's input off after one press"
fi
# The shared insertion path (`/loot insert` asks can_place_item) moves nothing.
ctl command "loot insert $SX 101 $U_FURNACE_Z loot techreborn:blocks/electric_furnace" >/dev/null
ctl wait 8 >/dev/null
info "$SX" 101 "$U_FURNACE_Z"
U_LOCKED_IN=$INPUT
if [ "$SELFTEST" = 1 ]; then
    :
else
    [ "$U_LOCKED_IN" = empty ] || fail "the locked input took $U_LOCKED_IN"
fi
echo "  the locked input slot holds $U_LOCKED_IN"
# Unlock and insert again: the same path moves the item.
ctl click-at "$U_IN_X" "$U_IN_Y" >/dev/null
ctl wait 10 >/dev/null
ctl command "loot insert $SX 101 $U_FURNACE_Z loot techreborn:blocks/electric_furnace" >/dev/null
ctl wait 8 >/dev/null
info "$SX" 101 "$U_FURNACE_Z"
U_OPEN_IN=$INPUT
if [ "$SELFTEST" = 1 ]; then
    :
else
    [ "$U_OPEN_IN" != empty ] || fail "the unlocked input slot still refused the insert"
fi
echo "  the unlocked input slot holds $U_OPEN_IN"
# One frame of the open slot tab, for the read-open check (hosted: e2e-shots).
if [ "$SELFTEST" = 1 ]; then
    U_SHOT="$SHOTS/U-slot-tab-selftest.png"
else
    U_SHOT="$SHOTS/U-slot-tab.png"
fi
ctl screenshot "$U_SHOT" >/dev/null
ctl wait 2 >/dev/null
[ -f "$U_SHOT" ] || fail "the screenshot of the slot tab was not written: $U_SHOT"
U_SHOT_SHA=$(sha256sum "$U_SHOT" | cut -d' ' -f1)
echo "  screenshot: $U_SHOT sha256 $U_SHOT_SHA"
ctl close >/dev/null 2>&1 || true
ctl command "gamemode creative @s" >/dev/null
ctl wait 4 >/dev/null

echo "== V: the furnace's upgrade slots speed the cook at more energy a tick =="
# `IUpgradeHandler` (`MachineBaseBlockEntity`): each overclocker adds 0.25 speed
# (capped at 0.99) and multiplies power by 1.75; `cookTimeTotal = max((int)
# (cookingTime * (1 - speed)), 1)` and EU/t = (long) (1 * power). The four upgrade
# slots are part of the machine menu and `UpgradeSlot.mayPlace` refuses a
# non-upgrade item there (`menu_slot_rules`).
V_FURNACE_Z=28
V_CONTROL_Z=48
place "$SX" 101 "$V_FURNACE_Z" "$FURNACE"
place "$SX" 101 "$V_CONTROL_Z" "$FURNACE"
ctl command "item replace entity @s hotbar.7 with techreborn:overclocker_upgrade 1" >/dev/null
ctl command "item replace entity @s hotbar.8 with minecraft:dirt 1" >/dev/null
ctl wait 4 >/dev/null
ctl command "gamemode survival @s" >/dev/null
ctl wait 2 >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((V_FURNACE_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$V_FURNACE_Z" up >/dev/null
ctl wait 2 >/dev/null
V_INTERACT=$(ctl interact "$SX" 101 "$V_FURNACE_Z" 2>&1) || true
echo "  interact: $V_INTERACT"
ctl wait 10 >/dev/null
V_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$V_SCREEN" >/dev/null || fail "no container screen after right-clicking the furnace for the upgrade slots: $V_SCREEN"
V_SLOTS=$(jq -r '.slots | length' <<<"$V_SCREEN")
V_CONTAINER=$(jq -r '[.slots[] | select(.slot >= 300)] | length' <<<"$V_SCREEN")
echo "  the furnace menu: $V_SLOTS slots ($V_CONTAINER container)"
[ "$V_SLOTS" = 43 ] || fail "the furnace menu has $V_SLOTS slots, expected 43 (7 container + 36)"
[ "$V_CONTAINER" = 7 ] || fail "the furnace menu has $V_CONTAINER container slots, expected 7 (3 machine + 4 upgrade)"
# DIFFERENTIAL: an upgrade slot refuses a non-upgrade item (UpgradeSlot.mayPlace).
ctl click-slot 8 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 303 >/dev/null
ctl wait 6 >/dev/null
V_DIRT=$(ctl screen | jq -r '.slots[] | select(.slot == 303) | .item // "null"')
[ "$V_DIRT" = null ] || fail "the upgrade slot took '$V_DIRT', expected the dirt refused"
echo "  a dirt click into upgrade slot 0 was refused"
ctl click-slot 8 >/dev/null
ctl wait 4 >/dev/null
# Two overclockers into two upgrade slots, through the menu.
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 303 >/dev/null
ctl wait 4 >/dev/null
ctl command "item replace entity @s hotbar.7 with techreborn:overclocker_upgrade 1" >/dev/null
ctl wait 3 >/dev/null
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 304 >/dev/null
ctl wait 6 >/dev/null
V_UPG0=$(ctl screen | jq -r '.slots[] | select(.slot == 303) | "\(.item)x\(.count)"')
V_UPG1=$(ctl screen | jq -r '.slots[] | select(.slot == 304) | "\(.item)x\(.count)"')
echo "  upgrade slots: $V_UPG0 / $V_UPG1"
[ "$V_UPG0" = "techreborn:overclocker_upgradex1" ] || fail "upgrade slot 0 holds '$V_UPG0'"
[ "$V_UPG1" = "techreborn:overclocker_upgradex1" ] || fail "upgrade slot 1 holds '$V_UPG1'"
# One frame of the open machine screen with the upgrades panel and its items.
SHOTS=${SHOT_DIR:-$SCRATCH/shots}
mkdir -p "$SHOTS"
if [ "$SELFTEST" = 1 ]; then
    V_SHOT="$SHOTS/V-upgrade-panel-selftest.png"
else
    V_SHOT="$SHOTS/V-upgrade-panel.png"
fi
ctl screenshot "$V_SHOT" >/dev/null
ctl wait 2 >/dev/null
[ -f "$V_SHOT" ] || fail "the screenshot of the upgrade panel was not written: $V_SHOT"
V_SHOT_SHA=$(sha256sum "$V_SHOT" | cut -d' ' -f1)
echo "  screenshot: $V_SHOT sha256 $V_SHOT_SHA"
ctl close >/dev/null 2>&1 || true
ctl command "gamemode creative @s" >/dev/null
ctl wait 4 >/dev/null
# The multipliers and the scaled cook total, from /techreborn info.
ctl command "item replace block $SX 101 $V_FURNACE_Z container.0 with minecraft:raw_iron 1" >/dev/null
say "techreborn energy $SX 101 $V_FURNACE_Z 1000"
ctl wait 12 >/dev/null
info "$SX" 101 "$V_FURNACE_Z"
V_TOTAL=$COOK_TOTAL
V_COOK0=$COOK
V_ENERGY0=$ENERGY
V_UPG=$UPGRADES
V_SPEED=$SPEED
V_POWER=$POWER
echo "  upgraded: cook $V_COOK0/$V_TOTAL, $V_ENERGY0 E, upg=$V_UPG $V_SPEED $V_POWER"
if [ "$SELFTEST" = 1 ]; then
    # The inverted multiplier readback is checked at the end.
    :
else
    [ "$V_UPG" = 2 ] || fail "the info line reads upg=$V_UPG, expected 2"
    [ "$V_SPEED" = 0.50 ] || fail "the info line reads speed=$V_SPEED, expected 0.50"
    [ "$V_POWER" = 3.06 ] || fail "the info line reads power=$V_POWER, expected 3.06"
    [ "$V_TOTAL" = 100 ] || fail "the upgraded furnace's cook total is $V_TOTAL, expected 100 (half of 200)"
    [ "$V_ENERGY0" = $((1000 - 3 * V_COOK0)) ] || fail "the upgraded furnace holds $V_ENERGY0 E after $V_COOK0 cook ticks, expected 3 E a tick"
fi
ctl wait 40 >/dev/null
info "$SX" 101 "$V_FURNACE_Z"
if [ "$SELFTEST" = 1 ]; then
    :
else
    [ $((V_ENERGY0 - ENERGY)) = $((3 * (COOK - V_COOK0))) ] || fail "the upgraded furnace spent $((V_ENERGY0 - ENERGY)) E over $((COOK - V_COOK0)) cook ticks, expected 3 E a tick"
fi
# The same wall time finishes the upgraded cook (100 ticks) but not the 200-tick control.
ctl wait 70 >/dev/null
info "$SX" 101 "$V_FURNACE_Z"
V_OUT=$OUTPUT
V_ENERGY_END=$ENERGY
echo "  upgraded after 122+ ticks: out $V_OUT, $V_ENERGY_END E"
if [ "$SELFTEST" = 1 ]; then
    :
else
    [ "$V_OUT" = "minecraft:iron_ingotx1" ] || fail "the upgraded furnace produced '$V_OUT', expected an iron ingot"
    [ "$V_ENERGY_END" = 700 ] || fail "the upgraded furnace holds $V_ENERGY_END E, expected 700 (100 ticks at 3 E)"
fi
# CONTROL: the same input and energy with no upgrade cooks at 1 E a tick, 200 total.
ctl command "item replace block $SX 101 $V_CONTROL_Z container.0 with minecraft:raw_iron 1" >/dev/null
say "techreborn energy $SX 101 $V_CONTROL_Z 1000"
ctl wait 12 >/dev/null
info "$SX" 101 "$V_CONTROL_Z"
C_TOTAL=$COOK_TOTAL
C_COOK0=$COOK
C_ENERGY0=$ENERGY
[ "$C_TOTAL" = 200 ] || fail "the control's cook total is $C_TOTAL, expected 200"
[ "$C_ENERGY0" = $((1000 - C_COOK0)) ] || fail "the control holds $C_ENERGY0 E after $C_COOK0 cook ticks, expected 1 E a tick"
ctl wait 40 >/dev/null
info "$SX" 101 "$V_CONTROL_Z"
[ $((C_ENERGY0 - ENERGY)) = $((COOK - C_COOK0)) ] || fail "the control spent $((C_ENERGY0 - ENERGY)) E over $((COOK - C_COOK0)) cook ticks, expected 1 E a tick"
echo "  control: cook $COOK/$C_TOTAL, $ENERGY E (1 E a tick)"

echo "== W: the generator's upgrade slots take the overclocker, with no effect on the burn =="
# `IUpgradeable` on the generator (`MachineBaseBlockEntity`): its menu builder
# (`.blockEntity(this)`) adds the four `UpgradeSlot`s at x = -18, y = 12 + 18i and
# `GuiBase` draws the 24 x 81 upgrades panel; `UpgradeSlot.mayPlace` refuses a
# non-upgrade item (`menu_slot_rules`). The generator's burn tick reads no
# speed/power multiplier (`SolidFuelGeneratorBlockEntity.tick`), so the
# overclocker changes neither the burn nor the output - the differential.
W_GEN_Z=60
place "$SX" 101 "$W_GEN_Z" "$GENERATOR"
ctl command "item replace entity @s hotbar.7 with techreborn:overclocker_upgrade 1" >/dev/null
ctl command "item replace entity @s hotbar.8 with minecraft:dirt 1" >/dev/null
ctl wait 4 >/dev/null
ctl command "gamemode survival @s" >/dev/null
ctl wait 2 >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((W_GEN_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$W_GEN_Z" up >/dev/null
ctl wait 2 >/dev/null
W_INTERACT=$(ctl interact "$SX" 101 "$W_GEN_Z" 2>&1) || true
echo "  interact: $W_INTERACT"
ctl wait 10 >/dev/null
W_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$W_SCREEN" >/dev/null || fail "no container screen after right-clicking the generator for the upgrade slots: $W_SCREEN"
W_SLOTS=$(jq -r '.slots | length' <<<"$W_SCREEN")
W_CONTAINER=$(jq -r '[.slots[] | select(.slot >= 300)] | length' <<<"$W_SCREEN")
echo "  the generator menu: $W_SLOTS slots ($W_CONTAINER container)"
[ "$W_SLOTS" = 42 ] || fail "the generator menu has $W_SLOTS slots, expected 42 (6 container + 36)"
[ "$W_CONTAINER" = 6 ] || fail "the generator menu has $W_CONTAINER container slots, expected 6 (2 machine + 4 upgrade)"
# DIFFERENTIAL: an upgrade slot refuses a non-upgrade item (UpgradeSlot.mayPlace).
ctl click-slot 8 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 302 >/dev/null
ctl wait 6 >/dev/null
W_DIRT=$(ctl screen | jq -r '.slots[] | select(.slot == 302) | .item // "null"')
[ "$W_DIRT" = null ] || fail "the upgrade slot took '$W_DIRT', expected the dirt refused"
echo "  a dirt click into upgrade slot 0 was refused"
ctl click-slot 8 >/dev/null
ctl wait 4 >/dev/null
# Two overclockers into two upgrade slots, through the menu.
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 302 >/dev/null
ctl wait 4 >/dev/null
ctl command "item replace entity @s hotbar.7 with techreborn:overclocker_upgrade 1" >/dev/null
ctl wait 3 >/dev/null
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 303 >/dev/null
ctl wait 6 >/dev/null
W_UPG0=$(ctl screen | jq -r '.slots[] | select(.slot == 302) | "\(.item)x\(.count)"')
W_UPG1=$(ctl screen | jq -r '.slots[] | select(.slot == 303) | "\(.item)x\(.count)"')
echo "  upgrade slots: $W_UPG0 / $W_UPG1"
[ "$W_UPG0" = "techreborn:overclocker_upgradex1" ] || fail "upgrade slot 0 holds '$W_UPG0'"
[ "$W_UPG1" = "techreborn:overclocker_upgradex1" ] || fail "upgrade slot 1 holds '$W_UPG1'"
# One frame of the open generator screen with the upgrades panel and its items.
SHOTS=${SHOT_DIR:-$SCRATCH/shots}
mkdir -p "$SHOTS"
if [ "$SELFTEST" = 1 ]; then
    W_SHOT="$SHOTS/W-generator-upgrade-panel-selftest.png"
else
    W_SHOT="$SHOTS/W-generator-upgrade-panel.png"
fi
ctl screenshot "$W_SHOT" >/dev/null
ctl wait 2 >/dev/null
[ -f "$W_SHOT" ] || fail "the screenshot of the generator's upgrade panel was not written: $W_SHOT"
W_SHOT_SHA=$(sha256sum "$W_SHOT" | cut -d' ' -f1)
echo "  screenshot: $W_SHOT sha256 $W_SHOT_SHA"
ctl close >/dev/null 2>&1 || true
ctl command "gamemode creative @s" >/dev/null
ctl wait 4 >/dev/null
# The multipliers read back; the burn and the output do not change with them.
ctl command "item replace block $SX 101 $W_GEN_Z container.0 with minecraft:coal 1" >/dev/null
ctl wait 12 >/dev/null
info "$SX" 101 "$W_GEN_Z"
W_UPG=$UPGRADES
W_SPEED=$SPEED
W_POWER=$POWER
W_BURN0=$BURN
W_ENERGY0=$ENERGY
echo "  generator with two overclockers: upg=$W_UPG $W_SPEED $W_POWER, burn $W_BURN0, $W_ENERGY0 E"
if [ "$SELFTEST" = 1 ]; then
    # The inverted multiplier readback is checked at the end.
    :
else
    [ "$W_UPG" = 2 ] || fail "the generator's info line reads upg=$W_UPG, expected 2"
    [ "$W_SPEED" = 0.50 ] || fail "the generator's info line reads speed=$W_SPEED, expected 0.50"
    [ "$W_POWER" = 3.06 ] || fail "the generator's info line reads power=$W_POWER, expected 3.06"
fi
ctl wait 40 >/dev/null
info "$SX" 101 "$W_GEN_Z"
W_STEPS=$((W_BURN0 - BURN))
W_GAIN=$((ENERGY - W_ENERGY0))
echo "  after 40+ ticks: burn $BURN (-$W_STEPS steps), $ENERGY E (+$W_GAIN E)"
if [ "$SELFTEST" = 1 ]; then
    :
else
    [ "$W_STEPS" -gt 0 ] || fail "the generator burned no step in 40 ticks"
    [ "$W_GAIN" = $((10 * W_STEPS)) ] || fail "the generator gained $W_GAIN E over $W_STEPS burn steps, expected 10 E a step (the overclocker changed the output)"
fi

echo "== X: the grinder grinds its carried recipes at the recipe's E/t =="
# `GrinderBlockEntity` + `RecipeCrafter`: the jar's own `techreborn:grinder`
# recipes, decoded through the registered recipe type and matched in the port,
# spending `power x powerMultiplier` EU a tick into the 1,000 E buffer. The
# overclocker reuses the furnace's multipliers: two halve the cook total and
# triple the cost.
X_GRINDER_Z=6
place "$SX" 101 "$X_GRINDER_Z" "$GRINDER"
ctl command "item replace entity @s hotbar.6 with minecraft:dirt 1" >/dev/null
ctl command "item replace entity @s hotbar.7 with techreborn:overclocker_upgrade 1" >/dev/null
ctl wait 4 >/dev/null
ctl command "gamemode survival @s" >/dev/null
ctl wait 2 >/dev/null
ctl command "execute in minecraft:the_end run tp @s $SX.5 101 $((X_GRINDER_Z - 2)).5" >/dev/null
ctl wait 6 >/dev/null
ctl look-at-block "$SX" 101 "$X_GRINDER_Z" up >/dev/null
ctl wait 2 >/dev/null
X_INTERACT=$(ctl interact "$SX" 101 "$X_GRINDER_Z" 2>&1) || true
echo "  interact: $X_INTERACT"
ctl wait 10 >/dev/null
X_SCREEN=$(ctl screen)
jq -e '.slots' <<<"$X_SCREEN" >/dev/null || fail "no container screen after right-clicking the grinder: $X_SCREEN"
X_TITLE=$(jq -r '[.title[]?.text] | join("")' <<<"$X_SCREEN")
X_SLOTS=$(jq -r '.slots | length' <<<"$X_SCREEN")
X_CONTAINER=$(jq -r '[.slots[] | select(.slot >= 300)] | length' <<<"$X_SCREEN")
echo "  right-clicked grinder: screen '$X_TITLE', $X_SLOTS slots ($X_CONTAINER container)"
[ "$X_TITLE" = Grinder ] || fail "the grinder's right-click opened '$X_TITLE', expected Grinder"
[ "$X_SLOTS" = 43 ] || fail "the grinder menu has $X_SLOTS slots, expected 43 (7 container + 36)"
[ "$X_CONTAINER" = 7 ] || fail "the grinder menu has $X_CONTAINER container slots, expected 7 (3 machine + 4 upgrade)"
# DIFFERENTIAL: an upgrade slot refuses a non-upgrade item (UpgradeSlot.mayPlace).
ctl click-slot 6 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 303 >/dev/null
ctl wait 6 >/dev/null
X_DIRT=$(ctl screen | jq -r '.slots[] | select(.slot == 303) | .item // "null"')
[ "$X_DIRT" = null ] || fail "the upgrade slot took '$X_DIRT', expected the dirt refused"
echo "  a dirt click into upgrade slot 0 was refused"
ctl click-slot 6 >/dev/null
ctl wait 4 >/dev/null
# Two overclockers into two upgrade slots, through the menu.
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 303 >/dev/null
ctl wait 4 >/dev/null
ctl command "item replace entity @s hotbar.7 with techreborn:overclocker_upgrade 1" >/dev/null
ctl wait 3 >/dev/null
ctl click-slot 7 >/dev/null
ctl wait 4 >/dev/null
ctl click-slot 304 >/dev/null
ctl wait 6 >/dev/null
X_UPG0=$(ctl screen | jq -r '.slots[] | select(.slot == 303) | "\(.item)x\(.count)"')
X_UPG1=$(ctl screen | jq -r '.slots[] | select(.slot == 304) | "\(.item)x\(.count)"')
echo "  upgrade slots: $X_UPG0 / $X_UPG1"
[ "$X_UPG0" = "techreborn:overclocker_upgradex1" ] || fail "upgrade slot 0 holds '$X_UPG0'"
[ "$X_UPG1" = "techreborn:overclocker_upgradex1" ] || fail "upgrade slot 1 holds '$X_UPG1'"
# One frame of the open grinder screen with the upgrades panel and its items.
SHOTS=${SHOT_DIR:-$SCRATCH/shots}
mkdir -p "$SHOTS"
if [ "$SELFTEST" = 1 ]; then
    X_SHOT="$SHOTS/X-grinder-menu-selftest.png"
else
    X_SHOT="$SHOTS/X-grinder-menu.png"
fi
ctl screenshot "$X_SHOT" >/dev/null
ctl wait 2 >/dev/null
[ -f "$X_SHOT" ] || fail "the screenshot of the grinder screen was not written: $X_SHOT"
X_SHOT_SHA=$(sha256sum "$X_SHOT" | cut -d' ' -f1)
echo "  screenshot: $X_SHOT sha256 $X_SHOT_SHA"
ctl close >/dev/null 2>&1 || true
ctl command "gamemode creative @s" >/dev/null
ctl wait 4 >/dev/null
# The overclockers came out again for the base-rate runs (the menu path proved
# they are accepted; the last run puts two back through the command path).
ctl command "item replace block $SX 101 $X_GRINDER_Z container.3 with air" >/dev/null
ctl command "item replace block $SX 101 $X_GRINDER_Z container.4 with air" >/dev/null
# The dust recipe: coal -> coal dust, power 2, time 230.
ctl command "item replace block $SX 101 $X_GRINDER_Z container.0 with minecraft:coal 1" >/dev/null
say "techreborn energy $SX 101 $X_GRINDER_Z 1000"
ctl wait 6 >/dev/null
info "$SX" 101 "$X_GRINDER_Z"
X_TOTAL=$COOK_TOTAL
X_COOK0=$COOK
X_ENERGY0=$ENERGY
[ "$X_TOTAL" = 230 ] || fail "the grinder's cook total is $X_TOTAL, expected the coal recipe's 230"
ctl wait 260 >/dev/null
info "$SX" 101 "$X_GRINDER_Z"
X_OUT=$OUTPUT
X_SPENT=$((X_ENERGY0 - ENERGY))
echo "  one coal: out $X_OUT, $X_ENERGY0 -> $ENERGY E ($X_SPENT spent, from cook $X_COOK0/230)"
[ "$X_OUT" = "techreborn:coal_dustx1" ] || fail "the grinder produced '$X_OUT', expected one coal dust"
[ "$X_SPENT" = $((2 * (230 - X_COOK0))) ] || fail "the grinder spent $X_SPENT E from cook $X_COOK0, expected 2 E a tick"
# The tag ingredient: #minecraft:iron_ores -> 2 raw iron, power 2, time 270.
ctl command "item replace block $SX 101 $X_GRINDER_Z container.1 with air" >/dev/null
ctl command "item replace block $SX 101 $X_GRINDER_Z container.0 with minecraft:iron_ore 1" >/dev/null
say "techreborn energy $SX 101 $X_GRINDER_Z 1000"
ctl wait 6 >/dev/null
info "$SX" 101 "$X_GRINDER_Z"
X2_TOTAL=$COOK_TOTAL
X2_COOK0=$COOK
X2_ENERGY0=$ENERGY
[ "$X2_TOTAL" = 270 ] || fail "the grinder's cook total is $X2_TOTAL, expected the iron ore recipe's 270"
ctl wait 300 >/dev/null
info "$SX" 101 "$X_GRINDER_Z"
X2_OUT=$OUTPUT
X2_SPENT=$((X2_ENERGY0 - ENERGY))
echo "  one iron ore: out $X2_OUT, $X2_ENERGY0 -> $ENERGY E ($X2_SPENT spent, from cook $X2_COOK0/270)"
[ "$X2_OUT" = "minecraft:raw_ironx2" ] || fail "the grinder produced '$X2_OUT', expected two raw iron"
[ "$X2_SPENT" = $((2 * (270 - X2_COOK0))) ] || fail "the grinder spent $X2_SPENT E from cook $X2_COOK0, expected 2 E a tick"
# The overclocked recipe: the same coal, now 115 ticks at 6 E a tick.
ctl command "item replace block $SX 101 $X_GRINDER_Z container.3 with techreborn:overclocker_upgrade 1" >/dev/null
ctl command "item replace block $SX 101 $X_GRINDER_Z container.4 with techreborn:overclocker_upgrade 1" >/dev/null
ctl command "item replace block $SX 101 $X_GRINDER_Z container.1 with air" >/dev/null
ctl command "item replace block $SX 101 $X_GRINDER_Z container.0 with minecraft:coal 1" >/dev/null
say "techreborn energy $SX 101 $X_GRINDER_Z 1000"
ctl wait 6 >/dev/null
info "$SX" 101 "$X_GRINDER_Z"
X3_TOTAL=$COOK_TOTAL
X3_COOK0=$COOK
X3_ENERGY0=$ENERGY
X_SPEED=$SPEED
X_POWER=$POWER
X_UPG=$UPGRADES
echo "  overclocked: cook $X3_COOK0/$X3_TOTAL, $X3_ENERGY0 E, upg=$X_UPG $X_SPEED $X_POWER"
if [ "$SELFTEST" = 1 ]; then
    # The inverted multiplier readback is checked at the end.
    :
else
    [ "$X_UPG" = 2 ] || fail "the grinder's info line reads upg=$X_UPG, expected 2"
    [ "$X_SPEED" = 0.50 ] || fail "the grinder's info line reads speed=$X_SPEED, expected 0.50"
    [ "$X_POWER" = 3.06 ] || fail "the grinder's info line reads power=$X_POWER, expected 3.06"
    [ "$X3_TOTAL" = 115 ] || fail "the overclocked grinder's cook total is $X3_TOTAL, expected 115 (half of 230)"
fi
ctl wait 140 >/dev/null
info "$SX" 101 "$X_GRINDER_Z"
X3_OUT=$OUTPUT
X3_SPENT=$((X3_ENERGY0 - ENERGY))
echo "  overclocked: out $X3_OUT, $X3_ENERGY0 -> $ENERGY E ($X3_SPENT spent)"
if [ "$SELFTEST" = 1 ]; then
    :
else
    [ "$X3_OUT" = "techreborn:coal_dustx1" ] || fail "the overclocked grinder produced '$X3_OUT', expected one coal dust"
    [ "$X3_SPENT" = $((6 * (115 - X3_COOK0))) ] || fail "the overclocked grinder spent $X3_SPENT E from cook $X3_COOK0, expected 6 E a tick"
fi

if [ "$SELFTEST" = 1 ]; then
    # Every inverted assertion is named with the observed value.
    failed=0
    echo "(selftest, must fail): C expects 4,001 E, H expects no shock, J expects the battery still at 800, K expects the gated furnace to have charged, L expects the gated cable to have pushed, M expects the gated cable to have pulled, N expects the covered cable to have shocked, O expects the water-placed cable to be dry and the stone-placed one wet, Q expects the two cables to hold different buffers, R expects the vanilla furnace menu, S expects the vanilla furnace menu, T expects the redstone tab press to do nothing, U expects the slot tab press to do nothing, V expects two overclockers to read one overclocker's multipliers, W expects two overclockers to read one overclocker's multipliers on the generator, X expects two overclockers to read one overclocker's multipliers on the grinder"
    [ "${C_ENERGY:-}" = 4001 ] || { echo "FAIL: selftest C: the generator holds ${C_ENERGY:-?} E, expected 4,001"; failed=1; }
    same_number "${H_HEALTH:-0}" 20 || { echo "FAIL: selftest H: the player has ${H_HEALTH:-?} health, expected 20 (the charged cable did nothing)"; failed=1; }
    [ "${J_BATTERY:-0}" = 800 ] || { echo "FAIL: selftest J: the battery holds ${J_BATTERY:-?} E, expected 800 (the furnace did nothing)"; failed=1; }
    [ "${K1_GATED_ENERGY:-0}" -gt 0 ] || { echo "FAIL: selftest K: the gated furnace charged to ${K1_GATED_ENERGY:-?} E, expected it to stay idle (the redstone gate did nothing)"; failed=1; }
    [ "${L_GATED_CABLE:-500}" -lt 500 ] || { echo "FAIL: selftest L: the gated cable kept ${L_GATED_CABLE:-?} E, expected it to push into the furnace (the POWER_IO gate did nothing)"; failed=1; }
    [ "${M_GATED_CABLE:-0}" -gt 0 ] || { echo "FAIL: selftest M: the gated cable stayed at ${M_GATED_CABLE:-?} E, expected it to pull from the generator (the POWER_IO gate did nothing)"; failed=1; }
    [ "${N_COVERED_ENERGY:-500}" = 0 ] || { echo "FAIL: selftest N: the covered cable kept ${N_COVERED_ENERGY:-?} E and health ${N_BEFORE:-?} -> ${N_COVERED_HEALTH:-?}, expected the cover to do nothing (the covered cable did shock)"; failed=1; }
    [ "${O_WET:-true}" = false ] || { echo "FAIL: selftest O: the cable placed into water reads waterlogged=${O_WET:-?}, expected false (it did not hold the water)"; failed=1; }
    [ "${O_DRY:-false}" = true ] || { echo "FAIL: selftest O: the cable placed on stone reads waterlogged=${O_DRY:-?}, expected true (it held water on dry stone)"; failed=1; }
    [ "${O_BROKEN_WET:-minecraft:water}" = minecraft:air ] || { echo "FAIL: selftest O: breaking the waterlogged cable left ${O_BROKEN_WET:-?}, expected air (no water was held)"; failed=1; }
    [ "${Q_NEAR:-250}" != "${Q_FAR:-250}" ] || { echo "FAIL: selftest Q: the two cables both hold ${Q_NEAR:-?} E, expected the one-hop split (the network did not pool)"; failed=1; }
    [ "${R_OURS:-yes}" = no ] || { echo "FAIL: selftest R: the generator menu reads '${R_TITLE:-?}' with ${R_SLOTS:-?} slots (${R_CONTAINER:-?} container), expected the vanilla furnace menu (the menu id was not inverted)"; failed=1; }
    [ "${S_OURS:-yes}" = no ] || { echo "FAIL: selftest S: the electric furnace menu reads '${S_TITLE:-?}' with ${S_SLOTS:-?} slots (${S_CONTAINER:-?} container), expected the vanilla furnace menu (the menu id was not inverted)"; failed=1; }
    [ "${T_OURS:-yes}" = no ] || { echo "FAIL: selftest T: the redstone tab left power_io at '${T_OPEN:-?}' with item_io untouched, expected the press to be ignored (the tab rule was not inverted)"; failed=1; }
    [ "${U_OURS:-yes}" = no ] || { echo "FAIL: selftest U: the slot tab left slots at '${U_SLOTS:-?}' with the insert at '${U_LOCKED_IN:-?}', expected the press to be ignored (the slot rule was not inverted)"; failed=1; }
    [ "${V_SPEED:-}" = 0.25 ] || { echo "FAIL: selftest V: two overclockers read speed=${V_SPEED:-?} power=${V_POWER:-?}, expected one overclocker's 0.25/1.75 (the upgrade slots did nothing)"; failed=1; }
    [ "${W_SPEED:-}" = 0.25 ] || { echo "FAIL: selftest W: two overclockers read speed=${W_SPEED:-?} power=${W_POWER:-?}, expected one overclocker's 0.25/1.75 (the generator's upgrade slots did nothing)"; failed=1; }
    [ "${X_SPEED:-}" = 0.25 ] || { echo "FAIL: selftest X: two overclockers read speed=${X_SPEED:-?} power=${X_POWER:-?}, expected one overclocker's 0.25/1.75 (the grinder's upgrade slots did nothing)"; failed=1; }
    exit "$failed"
fi

echo "PASS: a placed machine faces the placer, one coal is exactly 4,000 E over 400 burn steps, a non-fuel item makes nothing, an unpowered furnace idles, 1,000 E smelts one raw iron in 200 ticks for exactly 200 E, a cable carries 10 E a tick from a generator to a furnace and the three buffers balance at 3,800 E, a generator beside a furnace with no cable delivers nothing, a charged cable shocks a living entity for exactly one point and is emptied while an empty cable hurts nobody, the generator's battery slot charges a battery by exactly the buffer it lost while an empty slot leaves the buffer alone, the furnace's battery slot charges its buffer from a battery, with POWER_IO set a lever gates the battery charge both ways (ENABLED_ON charges only when powered, ENABLED_OFF only when not) while IGNORED charges regardless, and POWER_IO also gates a cable's push into the furnace (0 E while ENABLED_OFF is powered, the exact 500 E balance once the lever is off) and a cable's pull from the generator (0 E over 20 ticks while ENABLED_OFF is powered, the exact 500 E balance once the lever is off), and a wooden-plate cover leaves a charged cable and the player inside it untouched while a bare cable in the same spot shocks (health -1, cable 0) and wrenching the cover off makes it shock again, and a cable placed into water holds it (waterlogged=true) while the same placement on dry stone does not (false), breaking it leaves the water source back and breaking the dry one leaves air, and a two-cable network pools its energy into an even split (both cables read the same buffer, a lone cable keeps its 500 E) while a generator feeding a two-cable line charges both furnaces with every buffer conserved, and the generator's right-click opens its own Tech Reborn menu (Generator, 6 container slots) where a clicked coal starts the burn while a vanilla furnace opens the vanilla 3-slot menu, and the electric furnace's right-click opens its own Tech Reborn menu (Electric Furnace, 3 container slots) where a clicked raw iron cooks with energy and fills the output while a vanilla furnace opens the vanilla menu, and the electric furnace's redstone tab opens from the screen's edge where a press cycles power_io to ENABLED_ON (item_io untouched, a closed-tab press ignored) and that state gates the battery charge (lever off 0 E, lever on charging), and the slot tab locks the electric furnace's input slot (a locked /loot insert refused while the info line reads 0:in=off, the same insert accepted once the toggle is pressed back), and the furnace's four upgrade slots take the overclocker (a dirt click refused) and two overclockers halve the cook total to 100 while costing 3 E a tick (the info line reads upg=2 speed=0.50 power=3.06) where the un-upgraded control keeps 200 ticks at 1 E, and the generator's four upgrade slots take the overclocker too (a dirt click refused, the info line reads upg=2 speed=0.50 power=3.06) while its burn still makes exactly 10 E a step (the overclocker is inert on a generator)"
