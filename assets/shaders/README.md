# Shader Contract

This document owns the adapter-facing contract for Deep Hearth's renderer-neutral WGSL content. See
[`../../TECHNICAL_DESIGN.md`](../../TECHNICAL_DESIGN.md) for the presentation boundary and
[`../../TESTING.md`](../../TESTING.md) for repository validation policy.

## Where to work

| Concern | Location |
| --- | --- |
| WGSL libraries and executable sources | `assets/shaders/*.wgsl` |
| Built-in shader IDs, dependencies, pipeline profiles, and work budgets | `src/content/shaders.rs` |
| Shader registry and deterministic assembly | `src/shader/` |
| Indexed texture definitions and upload contract | `src/content/textures.rs`, `src/texture/` |
| Standalone WGSL validator | `src/bin/validate_shaders.rs` |

Run `python ci.py gate --shaders` after changing WGSL, shader assembly, built-in shader definitions, or
their adapter contract. Naga is available only through the `test-shader-validation` feature; the default
crate has no graphics dependency.

At adapter startup, call `registries.shaders().bake_shader_set()` once, compile the assembled executable
programs, and retain the backend pipelines. Assembly expands each shared library once in stable shader-ID
order.

Cargo packages the authoring assets through `build.rs`: indentation and standalone line comments
are removed from the embedded WGSL while line breaks are retained for diagnostics. Files containing
block comments retain their comment lines. The 48 KiB unique-source shipping budget applies to the
actual embedded modules (including the generated texture prelude), not the readable authoring files.

## Desktop preview

```sh
cargo run --locked --profile test --features graphics --bin hearth-view -- --help
cargo run --locked --profile test --features graphics --bin hearth-view -- --seed 1
cargo run --locked --profile test --features graphics --bin hearth-view -- --seed 1 --radius 2 --screenshot target/hearth-preview.png
```

Inspect the captured image when changing rendered output. The optional viewer
defaults to a free camera over a generated or saved world; this mode does not advance gameplay. Use
`--load <save-file>` to inspect a validated current-schema text-play JSON save around its
admitted player, without generating additional terrain or writing back to the save. The saved
clock supplies the initial display date and time unless `--season` or `--hour` is specified.
`--load` is incompatible with `--seed`, `--habitat` and `--gallery`. Captures of loaded
worlds require a new PNG path to protect the source even through a filesystem alias.

### Live first-person play

```sh
cargo run --locked --profile test --features graphics --bin hearth-view -- --play --seed 1
```

Add `--load` with a current-schema save to resume that character and `--save-to` with a
new destination to publish a validated save on normal exit. Add `--compress-saves`
to `--play` to gzip-compress F5 checkpoints and exit saves, keeping ordinary `.sav`
paths. Loading and browsing accept either encoding automatically; the single gzip
member must pass checksum, trailing-data and 512 MiB decoded-size checks before the
usual schema and full state validation. Larger campaigns can use plain JSON.
The input save is never written back. In live play, F5 pauses, discards unsampled controls and closes any open
menu, then publishes a validated checkpoint in `saves/checkpoint-<control tick>-<suffix>.sav`.
Existing checkpoint names are skipped; the atomic publication never overwrites even
if another process claims the chosen name. The paused HUD shows the path on success
or the error on failure; click to resume. F9 pauses and requests restoration of the
last checkpoint successfully saved or restored in this window. Press F9 a second time to confirm
discarding unsaved progress; Escape, another key, clicking to resume or focus loss
cancels confirmation. A failed save does not change the last successful checkpoint.
Restore validates the file, prepares the world meshes and replacement renderer, and
only then swaps the scene; a failed preparation leaves the current world intact.
The camera returns to the saved player eye with the current viewing angles.
F8 opens the saved-world browser, pauses play, and lists regular `.sav` files in
`saves`, sorted by filename. Use `--play --browse-saves` to open it at startup. Use arrows, PageUp/PageDown or Home/End to
navigate. Press / to find a filename (case-insensitive), Enter to confirm the filter,
and Backspace to clear it. Then Enter twice restores the selected file. Escape or F8 closes the
browser; moving the selection or losing focus cancels confirmation. Listing is
read-only and does not imply compatibility: full trusted-load validation and renderer
preparation happen on restore. Files outside `saves` can still be opened with
`--play --load`; a save basename without .sav is a text-play slot. Committed work,
reservations and exact clock state continue on load. No adapter-only watch, menu
selection or unsampled input is persisted. Choose a distinct destination for an
optional `--save-to` exit save. Live mode uses the saved or generated world clock, a default one-chunk
render radius, and canonical 20 Hz input, body and neighborhood generation. `--hour`,
`--season` and `--gallery` are incompatible with `--play`; free-flight offsets do not apply.

Click to capture the mouse and resume. WASD walks; Space jumps, C crouches, Shift sprints,
and Ctrl climbs. Left mouse breaks; right mouse uses the active selection in context. With an empty slot, aim at a conductor switch or channel gate and click right mouse once to toggle it. The target label shows its state; holding the button never repeatedly toggles the control. Direct break, use, combat and drop notices describe the committed receipt or typed rejection, including tool requirements and the relevant local menu for ambiguous use. Long notices wrap to two lines within the HUD instead of silently clipping the first line.
To repair a partially excavated soil or stone cell, bind matching pure soil or stone fragments in the inventory, stand still, aim at the cell and right-click. One use returns up to 1000 g from carried custody, bounded by missing terrain mass. This does not create a new block in air.
The N structures menu also lists nearby visible damaged cells with matching carried or co-located unmounted storage stacks. Select a Backfill row and press Enter for the largest admissible batch or X to enter exact grams. The row identifies the source and relative cell coordinates; the action revalidates exact target visibility, source custody and remaining deficit. Mounted sources must be withdrawn first.
Gather loose stone and use N to build a grounded stone compression column from 7950 g of stone in the pack or exact-local unmounted storage. With stone selected, right-click a reachable clear terrain top face for the same construction. The target label identifies this gesture, which selects a column even if the pack lacks enough stone. Use K for explicit campfire assembly. These one-metre prisms collide with the player at their rendered ~55 mm square footprint, leaving space for side passage. Completed columns support framing and can be dismantled through N; their tops do not provide full-cell storage footing. Capacity refusals give exact required and available grams and direct the player to T for ground designation and N for local recovery destinations. Set `DEEP_HEARTH_STONE_COLUMN_SCREENSHOT` to a new PNG path when running the `graphical_stone_column_uses_gathered_material_and_recovers_it` test to capture the actual constructed column and recovery menu.
Timber framing posts built from 3250 g of logs use the same shape-aware collision at their approximately 71 mm square footprint. Walk around the actual post rather than through its center. Set `DEEP_HEARTH_TIMBER_SHELTER_SCREENSHOT` to a new PNG path when running `graphical_structure_menu_guides_shortfalls_and_builds_overhead_cover` to capture an ordinarily built timber shelter.
Use N to build a timber gate from 6435 g of boards on fixed terrain. The east-west leaf closes along the cell's north edge and the north-south leaf along its west edge; opening turns it to the opposite orientation at the north-west hinge. Use N's Open/Close row or a fresh empty-hand right click on the actual leaf. Clear the swept cell and attached loads. Both physical end positions render from the same collision geometry. Set `DEEP_HEARTH_TIMBER_GATE_SCREENSHOT` to a new PNG path when running `graphical_structure_menu_builds_grounded_panel_and_walls_from_carried_boards` to capture the opened leaf.
Use N to build a terrain-spanning timber deck between opposite natural soil or stone faces using 6500 g of boards. The orientation row identifies the two anchors; no floor below is necessary. Completed decks use the panel collision convention and ordinary dismantling.
While captured and outside menus, Z shoves with an empty hand (select an empty slot), X strikes with a selected melee weapon, Y prepares a strike, B releases the prepared strike and Backspace cancels it. Each press requests one authoritative control sample. The melee HUD reports the owner-projected readiness, windup and recovery; release still checks live aim, weapon, reach and exertion. Opening a menu or releasing the mouse discards unsampled combat inputs, not a committed preparation. Combat keys retain their menu meanings while menus are open.
Number keys 1–9 select slots, Q drops the active selection, and R requests respawn. In T (storage), choose a `Drop loose P…` row and press X to enter exact grams (three decimal places), or Enter to drop that carried stack. The drop retains the selected cohort and preserves other carried material; leave the cell before the two-second self-pickup delay expires. With carried equipment selected, aim at a reachable terrain top face and press the right mouse button to place it in the clear supported cell above the face; the target readout previews admission. The existing item leaves the pack, its bindings clear, and holding the same click does not initiate empty-hand gathering. Aim at the unique nearby equipment with an empty slot and make a fresh right-click to pick it up. A co-located or overlapping item can still be taken through E; capacity, mounted and busy equipment blockers remain authoritative. Hold V alone while captured and stationary to advance a running personal or observable local production job at up to 20× ordinary time. Every authoritative control tick still runs, including labor, weather, survival and resident activity. Releasing V or requesting other movement/interaction returns to ordinary speed. Acceleration ends on a completion, a changed or no-longer-running job, decreased vitality, survival warnings, a close/defensive visible resident, or loss of an initially radiating nearby fire during personal or observable local production work; release V before requesting acceleration again. The interruption returns to ordinary time without canceling the job. Outside menus, Delete stops interruptible personal work immediately when the HUD shows DEL STOP WORK; elapsed exertion, tool wear, and partial maintenance recovery remain settled, unused capacity is released, and an unfinished constructed member remains planned for N to finish. For manual transformations, the HUD shows DEL PAUSE BATCH. Delete releases attention but retains the batch, committed inputs, equipment occupancy and output reservations. F lists locally observable paused jobs ahead of recipes, with remaining active time and the admission blocker. Press B to align if needed, select Resume and press Enter. Explicitly paused batches never automatically resume; the original job continues once its physical and survival requirements permit. Already-admitted meals/drinks cannot be stopped with Delete. The F manual-crafting menu flags projected batches that would outlast nearby fire charge, before admission. The personal-work HUD conditionally warns when the projected passive fire expiry precedes its actual completion deadline. Menus and uncaptured play remain paused. Set `DEEP_HEARTH_WORK_HEAT_SCREENSHOT` to a new PNG path when running `graphical_hand_work_warns_and_acceleration_stops_at_actual_fire_loss` to capture that warning during real crafted work.
In provisions (L), select Watch until Morning, Afternoon, Evening or Night, then capture the mouse and hold V alone. This advances awake time without a work order and stops at the calendar boundary or an ordinary attention interruption, including loss of nearby radiating warmth. Opening another menu cancels the watch.
In the garden (J), select Watch crop for a local recovering or currently viable dormant plant, then hold V alone while captured. The one-hour watch uses the actual simulation and stops on ripeness, a growth blocker, loss of the selected plot or ordinary attention interruption. It does not guarantee a harvest. Move onto the ripe plot and use H to gather.
In geology (M), Left/Right select a 1×1 through 4×4 survey footprint extending east and south from the player's cell. Survey choices use known evidence or visible copper clues within that footprint, and distinguish aggregate from per-cell results. Mining still requires exact local owner admission; wider surveys do not authorize remote mining.
E opens inventory (Enter binds carried matter/equipment or takes nearby equipment),
I opens the read-only authored recipe book, including manual inputs and outputs, powered alternatives, nominal tools and energy stores, direct equipment assembly requirements, and constructible storage, energy stores and timber structural members. The book lists hand and powered ore preparation (feed and output forms, grain sizes, hand crushing batch limits, screen apertures and separate output streams, target-constituent recovery fractions, and nominal tools and power stores). It also lists player thermal recipes (alternative feeds, target temperatures, required heat sources or sinks, and nominal stations), exact-temperature sensible heating (K thermal workshop), balanced chemical charges with separate product and residue, and the ceramic water jar with its material and capacity. Search for shelter, roller, campfire, jar, copper casting or an exact process/structure/store name to inspect the requirements and local action menu. It lists definitions even when the pack is empty; none of these rows authorizes work. Use / to enter a case-insensitive filter by process, material, capability or equipment name, Enter to confirm, Backspace to clear a completed filter, and PageUp/PageDown or Home/End to navigate. Matching groups retain all their ingredients and prerequisites. To open a filtered reference directly at startup, use `--play --menu catalog --find "hand sort native copper"` (or `--menu handbook` with a material name). The optional filter uses the same 48-character printable-ASCII bound as interactive search. F, G, U, P, M, O and K open the corresponding local action menus.

The opt-in cross-client sensible-heating replay uses a validated saved workshop with a charged electrical buffer, compatible stationary furnace, and at least 20 g of 293.150 K native copper in the pack. To produce a checkpoint from ordinary natural play, set `DEEP_HEARTH_HEATING_EXPORT` to a new path (for example `target/foundry-review.json.gz`) and run `cargo test --locked --bin text-play natural_wilderness_builds_first_electrical_buffer_after_tool_wear`. The campaign publishes a compressed validated save before consuming its native copper; an existing file is never replaced. Set `DEEP_HEARTH_HEATING_SAVE` to that save path and run `cargo test --locked --bin hearth-view --features graphics graphical_sensible_heating_replays_real_foundry_checkpoint -- --ignored`. Set `DEEP_HEARTH_HEATING_SCREENSHOT` to a new PNG path to capture the actual selected mass-entry prompt. This uses the ordinary player-built foundry rather than inserting equipment or material fixtures. It is a local checkpoint review, not a default gate.
F1 opens the material handbook, an alphabetical list of every authored commodity, independent of the player's pack or explored world. Use / to filter names, Enter to finish editing, then Enter on a selected commodity to inspect all definition-level sources and uses. The detail view includes extraction and gathering, food shelf life, crafting and powered variants, equipment, storage, energy, thermal and timber construction relationships, with exact authored quantities where fixed (including geometry-derived member masses) and the corresponding local action menu. Backspace returns to the filtered list, then clears the filter. No handbook operation authorizes work or reveals undiscovered deposits.
The power workshop (P) displays conditional shaft and copper-line transfers touching a local energy store. Rows identify stable endpoint IDs, segment count, drawn and delivered energy, and dissipated energy per 3.6-second simulation tick. These are read-only current-state projections using the real loss and contention planner, not guarantees of future flow. For a local receiving endpoint with projected positive net line charge, select Watch H... line charge, press X to enter a minimum target in joules (Enter alone targets capacity), then hold V. The real clock stops the watch at the target, loss of positive net line supply, normal attention interruptions, or one hour. Equalization can stop supply below full capacity. Use N to inspect and operate conductor switches, shaft couplings and channel gates. With an empty slot, a new right-click toggles a uniquely pointed utility control. Disengaged rollers are depicted off-axis and disengaged geared junctions with separated wheels; the model orientation is illustrative, not a persisted shaft axis. P exposes Engage/Disengage clutch actions for colocated shaft dynamos and motors; T exposes the same actions for local water lift pumps. Disengaging isolates a machine without moving it or consuming power; opposite engaged converter directions interlock. A paused pump neither transports water nor incurs pumping wear, and its clutch position survives save/load.
For an opt-in graphical reaction-order replay, supply `DEEP_HEARTH_REACTION_SAVE` with a validated player-built stationary iron reduction route, feed for at least two charges, an empty hot exhaust receiver and electrical charge for exactly one reduction. Run `cargo test --locked --bin hearth-view --features graphics graphical_reaction_order_replays_real_foundry_checkpoint -- --ignored`. Optional `DEEP_HEARTH_REACTION_SCREENSHOT` and `DEEP_HEARTH_REACTION_COMPLETE_SCREENSHOT` capture count entry and completion. The test assigns through live controls, rejects invalid counts, reloads the first charge, observes power exhaustion, recharges using graphical exact target entry, resumes, and clears the completed order. It neither edits nor overwrites the supplied save.

The thermal workshop (K) lists additive heat-store upgrades as well as direct construction and recovery. Empty sinks can be upgraded using pack or exact-local material custody. The 250 kg worksite staging bay (T) holds the 160 kg stone and 800 g reinforcement needed to build the 20 MJ bulk cooling bank (K), without moving the full load through the pack. The open bay and copper-banded bank have distinct world and gallery geometry. The stone-lined ore bin (T) holds 300 kg of dry ore, crushed feed or concentrate; its stone sides and timber frame distinguish it from general staging. T previews the restriction and uses the same canonical construction and transfer checks. The banked graphite furnace and four-cavity mold require structural mounting; the 320 g refractory vessel and sixteen-rack 960 kJ buffer also have distinct models. Their ordinary assembly, storage, power and thermal menus retain exact-local admission and finite energy accounting.
T storage also exposes closed transfers between local sealed gas vessels for already-cooled exhaust. Enter moves the displayed maximum fitting mass, or X selects exact grams. Hot exhaust must first pass the authored cooling process in K; sealed transfers preserve mass and temperature and never route gas through the pack. For an opt-in replay, set `DEEP_HEARTH_SEALED_SAVE` to a validated foundry save with a single cooled exhaust stack and an empty local sealed bank with sufficient capacity, then run `cargo test --locked --bin hearth-view --features graphics graphical_sealed_transfer_replays_real_foundry_checkpoint -- --ignored`. Optional `DEEP_HEARTH_SEALED_SCREENSHOT` captures the selected transfer before admission. The supplied save is not overwritten.
F opens manual crafting, G opens equipment assembly, service, upgrades and recovery, H opens exact-local
resource gathering (during active gathering, select Cancel gathering and press Enter to release attention and destination capacity without collecting the source or refunding elapsed exertion), J opens the local garden, K opens the thermal workshop, L opens provisions and visible den agreements, M opens geology/hand ore work (including chip crushing into registered mineral feedstock), P opens power, O opens powered ore processing, U opens powered fabrication, and T opens local storage. When a kobold is visible, L previews food-backed stand-down, paid hauling, paid wild-food gathering and renewable provision agreements using the same local admission as text play. Leave fresh food at the den, step aside and select an empty slot; hauling also needs a single cool portable nonfood drop. Each ready offer identifies the exact food payment and deadline, with observed task mass, destination and status in the adjacent details. Active renewable agreements expose replacement supply and the next paid duty, and the end-agreement action does not refund consumed food. These rows reveal no remote den status and Enter revalidates the current terms. H lists currently visible nonlocal surface resources and mature timber trees after its local gathering actions; L lists visible nonlocal water, food-type resources and campfires. G, T, K and P list visible nonlocal equipment, storage and jars, thermal stores and campfires, and mechanical/electrical stores respectively. Campfire sightings identify lit or extinguished state, not remote energy or fuel access. Sight rows identify relative east/west, south/north and vertical displacement, not a safe path, exact quantities, freshness or remote interaction rights. Approach a resource and inspect H or L again for actual admission. When no drinkable source is locally available, L directs the player to T for portable water jars and rain collection. T always previews the pack-sourced jar construction and its actual admission blocker, including the fired crock shortfall and recipe/kiln route. All action menus support PageUp/PageDown and Home/End navigation. Menu labels fit their available width without losing the last glyph; exceptionally long unselected rows end in an ellipsis, and selecting one reveals up to two lines (with an ellipsis if still longer). The garden shows
adjacent or underfoot living shrubs and their current growth blockers. Dormant plots may show an isolated yield estimate after recovery under unchanged conditions, including dry yield and finite root-water uptake; no water is reserved. Allowed moves compare source and destination soil mass percentage and soil-connected basin seepage potential (not soil water content). Select an allowed move after harvesting the shrub; replenish a connected natural basin via T to improve its water-backed yield. It also lists adjacent juvenile trees and their legal
transplant destinations, including one-metre terraces, without creating carried saplings.
In L provisions, B settles to the work boundary. Select a food row and press Y, enter an exact gram portion (up to three decimal places), then Enter to set it in a mixed meal draft. Select further food rows from the same pack or local stockpile; Y on an existing portion replaces its quantity. Home selects the draft's serve row, which previews the complete meal through the ordinary consumption validator; Enter commits it only when ready. Delete clears all portions. Closing or switching menus discards the draft; composing and cancelling it do not consume food or advance time. X still starts exact single-food or water intake.
Local action menus and inventory support / to filter currently visible row labels case-insensitively. Enter confirms the search without acting; choose a matching row and Enter again to act. Backspace clears the filter, and switching or closing menus clears it. The mixed meal draft remains accessible at the top of provisions even during a food search. Filtering never reveals remote resources or authorizes work.
N opens local structural work: select a reachable member by ID and relative location to
finish interrupted materialized construction, recover an isolated member into the pack
or an exact-local unmounted stockpile (the row identifies its destination), or cancel
an empty plan. Recovery reserves capacity until work completes. Use B to settle for timed work; the same physical reach and
dependency checks as pointed break still apply. N also lists mounting and unmounting of co-located stationary equipment and storage on the member, with predicted structural damage warnings. Enter commits the selected current choice and keeps the menu open. Link/Detach rows reconfigure reachable face-contacting member supports. These require free player attention on fixed footing and reject cycles and predicted structural damage. Detach redundant supports or obsolete links from failed debris before recovering a bearing member. A separate Collapse row lists the cracks and failures that a deliberately damaging detachment would cause. Selecting that row and pressing Enter commits only the matching current damage prediction; the ordinary Detach row remains blocked. Failed debris stays in place for timed recovery. No falling-debris motion or new joint matter is created.
N also offers nearby buildable cells for individual log, board and handle stacks in the pack or exact-local unmounted storage, including grounded board panels and cells next to reachable active supports. Rows identify pack stacks as P:index and stored stacks by stockpile ID and index; construction consumes the selected material directly. Mounted supplies still require withdrawal. Supply rows report exact member mass shortfalls or a lack of nearby admitted cells. The shelter hint explains the three-post level-ground sequence; ready panel rows distinguish a roof over the current body on completion, partial cover, below-head clearance and placements away from the body. These use the same physical footprint and admission projection as text play. Board supplies also offer east-west and north-south wall rows (6500 g each). Each builds a 1 m by 1 m by 10 mm vertical section on ground or a matching active wall below, with the same timed construction and recovery. The wall mesh and physical collision share its rectangular dimensions. Adjacent perpendicular upwind sections shield body-level wind samples but do not supply overhead cover. Ordinary pointed use remains available; terrain-directed board use still selects a fuelwood rack.
Storage shows container capacities and reservations,
full-capacity placement from pack or exact-local unmounted supplies, open ground designation (10 kg), ceramic temperature and conditional cooldown estimates,
maximum-fit or exact gram transfers between the pack and containers, and separate timed dismantling
actions. Water-jar rows create from pack or local stockpile, lift, place, recover to pack or local stockpile, fill/decant and drink from a selected local jar; enable or stop rain collection on a ground jar (carrying or overhead cover pauses collection); L reports frozen basin snow water equivalent separately from drinkable liquid; pours use the maximum fitting volume or an explicitly entered volume, with canonical temperature checks. A same-voxel fill blocked by unrepresentable temperature blending shows an admitted exact-volume suggestion for X when found by a bounded one-litre search; Enter still requests the original fill, and no heat is rounded. Downhill rows identify the receiving vessel and its coordinates, including adjacent lower terraces reachable from a carried jar. Placement, in-place enclosure construction and transfers leave the menu open. Ready Enclose rows identify the existing open pile, definition and exact material source (pack or local stockpile); the pile retains its capacity and compatible contents, with preservation changing only from construction onward. Use arrows to select and Enter to act. On a transfer or pour row, X opens exact numeric entry in grams or mL (up to three decimal places), Enter confirms, Backspace edits and X cancels. On a power generation row, X enters a minimum post-work charge in joules (up to nine decimal places), using the same target planner as text play. B explicitly advances neutral
control steps to the next work boundary if admission requires it; choose the row again
there. Manual recipes show the selected batch count and projected duration, with an additional larger candidate when material and admission allow. Select a manual or powered fabrication row and press X to enter a positive whole batch count; the selected route, equipment and input cohort are revalidated before work starts. U offers `Queue:` rows for stationary routes (including separate local product and residue destinations). X selects 1–32 repetitions of one authored recipe batch; actual charge, condition and output capacity are revalidated before each job. The retained order reports progress and resume blockers, and can be cleared without cancelling admitted work. Manual rows marked W#ID or W pack reserve a separate exact-local waste destination while retaining useful output in the input stockpile. The default combined-output rows remain available. Rows marked `#ID:stack in place` transform local stored matter and return output to that source. Assembly and energy-store menus offer validated `from #ID` construction choices; equipment service and upgrades accept stored parts, and recovery offers local destinations. Service rows for copper-bladed saws, frame saw benches, sash sawmills and timber lathes require a carried usable stone cobbing hammer and charge its 500 ppm wear during blade or cutter exchange. Pump, spindle and tripod shallow-core drill bit exchange charges 250 ppm hammer wear. Service receipts report the actual tool used; condition recovery still takes scheduled work. Gathering offers the default portion and a larger candidate up to the current source and carry limit, labeled by exact mass and projected duration. Before B settles, larger rows are material-limited candidates; at the boundary the owner validates them and may suggest a smaller feasible batch instead. The larger suggestions are not guaranteed maximums. Both retain the normal resource, labor, survival and equipment checks. In T, Gather rows under local storage stage the exact-local source directly into that stockpile. The row shows an affordable batch and its duration; X accepts an exact gram quantity and Enter starts ordinary timed gathering after B settles. The destination, source, labor and inbound capacity are validated again on execution. The geology menu shows visible copper stains (relative east/south/elevation), acquired local grade/hardness bands, survey methods and usable instruments, evidence-bound extraction with carried tools into pack or local storage, and exact in-place ore dressing batches. Stand at a copper stain, survey using an available instrument, then mine and dress via M; no live deposit reserve is revealed. Visible solid mineral faces are listed separately, nearest first, with relative east/south/elevation and pointed excavation guidance; approach, equip a suitable pick and aim with the mouse before using LMB. These rows cannot initiate survey or extraction work. Hand dressing previews recovered constituent and residue using the canonical resolution. The provisions menu shows dietary reserves, exact carried and local stored food cohorts, freshness estimates, and admissible meal/drink portions. Select a specific food stack or local spring/jar to start timed intake without moving food from storage; B settles the work boundary if needed. Enter selects an automatic refill portion; X on a food or water row enters an exact gram or mL portion, including when a reserve is satisfied. The owner enforces intake limits without silently reducing the amount. A stale choice is rejected, and the menu closes to allow consumption to finish. The weather HUD shows dry, rain, downpour or snow; exposed precipitation increases cooling, while real overhead cover blocks that surcharge. The condition panel reports retained dampness, which dries under cover or near actual heat. L also shows wake debt and 1, 4 and 8 hour sleep choices; B settles the work boundary. Sleep choices and start notices warn when a nearby fire's projected passive burn time is shorter than the requested rest, assuming no further fuel or energy transfers. Accelerated sleep stops at an observed loss of nearby warmth, without automatically waking the player or changing the sleep deadline. The timber sleeping platform is a slatted timber model assembled via G from ordinary boards and logs. F shapes a chip-filled bedding tray from logs; G assembles or upgrades to a chip-bedded platform using the finished tray. F can salvage a recovered tray into boards and chips. L reports the local rest recovery rate (ground 2x, placed slatted platform 3x, or placed chip-bedded platform 4x) and the current dampness-limited sleep insulation. Dry slatted and chip-bedded platforms reduce generated-air cooling during sleep by 10% and 25% respectively; saturated body dampness removes the benefit. Sleep uses ordinary time and reserves; reopen L and select Wake from sleep to end it early, even off-boundary. The thermal menu builds heat stores (including campfires), charges them with carried or local stored fuel, and lists exact-local sensible heating, firing, cooling, melting, casting and chemical reaction batches. For sensible heating, choose a `Heat` row with a specific feed, station, energy store and destination; Enter or X opens target Kelvin entry (three decimal places), then Enter opens exact gram entry. The selected route is retained until final confirmation or cancellation with X. B settles the work boundary before selecting a route; the owner validates temperature, mass, phase, equipment, energy and destination together at final confirmation. The other thermal batches operate with ground output preferred for firing. Authored conversion rows marked `Queue:` accept X, exact batch grams and then a bounded whole count. Stationary feed and destinations are required; each successor must pass current thermal admission. K displays progress, resume blockers and clear controls. `Follow #JOB:STREAM` rows arm a single-parcel output of an already admitted job for a selected local authored thermal or powered ore route. W#ID identifies independently routed residue or oversize; rows without W use combined custody. A running child can become the parent of a new link. These are nominal planned choices, not readiness guarantees. Handoff status, resume and clear rows retain the parent ID; merged landings stop without substitution. The selected whole output must pass ordinary physical admission at completion. Generic sensible heating remains individually targeted. Enter on a ready Smelt row starts one charge. X on a stationary route marked `X queue 1-N` assigns an exact bounded count, using the same persisted reaction order as text play. The bound counts selected feed, not guaranteed future power or capacity. The top of K reports completed charges, active job or awaiting resume, the live resumption blocker, and a cancel/clear action that leaves admitted jobs intact. Iron reduction routes hot bloom to solid ground and captured CO to a sealed receiver; the storage menu shows passive solid cooling. K also offers sealed exhaust cooling through the oxide furnace into a finite cooled exhaust bank (T storage); a heat sink must admit the released sensible heat. E-number labels identify local equipment, H-number labels energy stores, P-number labels carried stacks; GROUND# and # identify stationary destinations by stockpile ID. Use T to designate ground or place a vessel, and G to assemble stations. The power menu builds and upgrades mechanical or electrical stores; select a compatible generator to fill a store using the same physical charge-target planner as text play, or add the displayed quarter of its current headroom. The powered ore menu uses the same feasible exact-stack crushing, grinding, separation and screening options as text play, with the maximum admitted batch, explicit source (P:stack or C-stockpile:stack), destination (P or C-stockpile), E equipment and H energy store identifiers and energy cost. Outputs share the selected destination unless a W (separation residue) or O (screen oversize) route names an additional local stockpile. Charge-limited rows identify a visible feed stack, machine, energy store, batch mass and current-to-required total charge. They are read-only: open P, select a generator for the indicated H store, press X and enter the target charge, then reopen O to revalidate actual output custody and admission. Enter on a ready row uses the displayed batch maximum; X accepts an exact decimal gram amount to three places. Split-route limits conservatively reuse the combined-route maximum, and both destinations are revalidated for the actual amount. Capacity-blocked maximums can be retried with a smaller exact amount; screen partition precision is never rounded. A stationary route's `Queue:` row accepts X, exact batch grams, then a whole batch count (1–32, bounded by selected feed). No matter or energy is reserved until admission. The top of O reports progress and the current resume blocker; resume or clear the retained order there. Up to eight station-specific orders per family (ore, fabrication, thermal, reaction) may be assigned independently. They run concurrently when physical admission allows. When multiple orders of a family exist, each status and control row names the stable order ID and station. A new assignment replaces only a completed record at that station; clear other records to free slots. Power generation uses active work; thermal and powered ore jobs run unattended. Close the menu and resume play for scheduled jobs to advance; completion notices report only carried or exact-local landed outputs. Escape closes a menu or releases the mouse to pause; click to resume, or press
Escape again outside menus to exit. Menus pause ordinary stepping. The powered fabrication menu lists exact carried or local material cohorts, validated whole-recipe batch sizes, energy and work duration, machine/store identifiers, and pack or local output destinations. W identifies a separate local residue destination. It also shows currently observable fabrication jobs. Like the other menus, each selection revalidates live custody and admission; the larger batch is a suggestion rather than a guaranteed maximum. `--menu inventory`,
`recipes`, `assembly`, `gather`, `garden`, `thermal`, `provisions`, `geology`, `power`, `powered-ore`, `powered-craft` or `storage` opens the corresponding panel at live startup, also
for headless captures. The P and K panels recover empty local mechanical/electrical and thermal energy stores respectively, into the pack or a selected solid-storage destination. Charged stores report their conditional passive emptying time or the absence of passive loss. Electrical stores display joules in K as well as P. Health, food, hydration, carrying load and slots show live projections.
In T, `Move #SOURCE:STACK to #DESTINATION` transfers hand-safe solids between co-located containers without using pack space. Enter moves the maximum fitting amount, bounded by pack capacity per move; X selects an exact gram quantity.
The survival panel also displays thermal comfort with a fourth reserve bar and distinct
status pictograms. A separate environmental panel shows the authoritative date, daylight
phase, elapsed time since dawn, regional air temperature and wind direction (toward),
plus a scrolling compass keyed to the camera heading. Unknown weather is labeled as such.
Inventory, gathering, assembly and quick-access entries use cached, depth-tested thumbnails of
existing world models and indexed material pigments. The selected entry has a larger preview;
manual recipes show their authored input and output material models without implying work completion.
The center reticle identifies pointed tree, structural and terrain break targets using the
canonical selection queries, with an amber ambiguity indicator. Selected terrain faces show
eight depth-tested corner strips following the existing terrain triangles, including curved
natural patches and individual cells within merged faces. The highlight uses bounded reusable
GPU buffers and never creates a shadow caster or simulated object. Target identification does
not authorize work. Active player labor displays a labeled progress bar from its owner
schedule, including retained active time for suspended production. Committed local work
and pickup receipts display brief completion notices; merely starting or releasing work
does not imply completion.

The graphical adapter does not yet expose all text-play operations, including other industrial controls. To replay a natural crushing checkpoint, set `DEEP_HEARTH_ORE_SAVE` to a validated save with 700 g stationary hematite ore, charged crusher and suitable separate stationary destination. Run `cargo test --locked --bin hearth-view --features graphics graphical_ore_order_replays_real_crushing_checkpoint -- --ignored`. Optional `DEEP_HEARTH_ORE_SCREENSHOT` and `DEEP_HEARTH_ORE_COMPLETE_SCREENSHOT` capture count entry and completed order.
In H, M and K, select a gathering, admitted mining, manual ore dressing, fuel or admitted single-input thermal batch row and press X to enter exact grams to three decimal places. Enter on the ordinary row still uses its displayed quantity; a full fuel-charge capacity blocker displays the largest admissible exact top-up for X without changing the strict default charge. Exact requests revalidate the retained source or cohort, tools, evidence, energy and destination through their existing owners. Chemical reaction charges remain fixed by their balanced reaction definitions.
The selected carried commodity or equipment is also shown in the player's hands, with actual
world-model materials and a camera-relative grip or supporting palm. Empty and depleted bindings
show a relaxed hand; depleted hotbar bindings remain visible but dimmed. Locomotion sway is
derived from body velocity, and admitted excavation/felling of the selected tool drives a stroke.
Menus hide the hand and pause stepping. Resident locomotion animation and precipitation remain incomplete.

The opaque model pass includes the two opening kobold residents and generated temple castes
at their current owner-resolved positions, plus stationary equipment at
its logistics position. Authored faceted silhouettes distinguish scout, watchman, armored
warden and massive robed archivist. Inner ear membranes, cheek scales, bone fangs, stitched
belts and role-specific pouch, collar, rivet and robe trim details reinforce their appearance.
Eighteen handheld equipment definitions have 3D meshes
using their registered object material slots, including stone, copper-reinforced and iron
picks, hammers, adzes, shovel, knife, saw, chisel, club, spear and hand cranks. Stationary
tools lie flat at their nominal cell floor. The remaining 45 built-in equipment definitions
use upright or grounded compound models: open molds and vessels, slatted screens,
framed crushers, timber benches, spoked drives, copper-wound dynamos, saws, drills, lathes,
grindstones, hammers and furnaces. Equipment geometry uses registered object material slots
and selected opaque detail pigments, not process-state assumptions. Models add no collision,
custody, damage or visibility authority. Kobolds have subtle articulated head and tail idle motion.
Authored moving machine parts rotate, reciprocate or rock while their equipment is occupied by
a running production job or admitted manual power/prospecting work; suspended and idle machines
remain static. Charged mechanical flywheels rotate at a presentation rate proportional to the
square root of their stored charge fraction (not measured RPM). Lit combustion sources animate
their flame geometry, and smoke drift uses the source-local wind and shelter query.
In live play, rain and downpour streaks and slower snowflakes share the depth-tested atmospheric billboard pass with smoke. Up to 882 falling particles are sampled from world-anchored columns near the camera, drift with the active front, and are rejected unless their conservative billboard footprint has real open sky. Overcast lighting softens the direct sun and sky colors. These are read-only visual effects; particles do not own water, change ground surfaces, or advance time. Free camera and gallery previews retain clear presentation.
Only moving model meshes retain CPU vertices for per-frame posing; the same posed vertex buffer
feeds both shadow and color passes, with conservative swept bounds for culling.

All 13 storage definitions and 17 energy-store definitions have authored models, including
closed boxes, crocks, a refractory molten-metal vessel, open waste bays, fuel racks, drive accumulators, heat sinks, electrical
buffers and hearths. Finite located fluid stores other than natural springs use an open vessel
and a water plane derived from the stored fraction. World material models cover every registered
commodity with form-dependent geometry and authored texture slots or material pigments.
Size follows bounded mass/density scaling; loose drops and available non-rooted resources use
their actual locations. Open stockpiles display up to four largest real constituents; closed
containers do not expose contents. Embodied structural members project their dimensions into
beams, posts, panels or timber rollers; cracks and failure alter the silhouette. These are
presentation conventions, not new collision bodies or shaft-axis authority.

Use `--gallery` for outdoor terrain-studio review with a preset camera and normal free-camera controls:
`kobolds`, `tools`, `variants`, `machines-1` through `machines-6`, `storage-1` through `storage-2`,
`energy-1` through `energy-3`, `materials-1` through `materials-10`, `structures`, and `utilities`.
The infrastructure and material page counts follow the registry. Machine, storage and energy
pages show up to eight models; material pages show up to twelve normalized-volume samples.
The gallery renders a five-by-five chunk generated landscape with real seasonal terrain and trees.
A deterministic site search favors relatively level terrain away from living trunks; a masonry
foundation, packed earth, flagstones, timber steps, rails, low stone stands and raised timber
benches form the studio set.
The studio and its sample models are presentation meshes only; they never spawn actors, equipment
or other objects in simulation state. Machine and energy galleries explicitly sample operating
motion; they make no claim about live work or energy custody.
For reproducible captures:

```sh
cargo run --locked --profile test --features graphics --bin hearth-view -- --gallery kobolds --hour 6 --screenshot target/kobold-gallery.png
cargo run --locked --profile test --features graphics --bin hearth-view -- --gallery tools --hour 6 --screenshot target/tool-gallery.png
cargo run --locked --profile test --features graphics --bin hearth-view -- --gallery variants --hour 6 --screenshot target/tool-variants.png
cargo run --locked --profile test --features graphics --bin hearth-view -- --gallery machines-1 --hour 6 --screenshot target/machine-gallery-1.png
cargo run --locked --profile test --features graphics --bin hearth-view -- --gallery storage-1 --hour 6 --screenshot target/storage-1.png
cargo run --locked --profile test --features graphics --bin hearth-view -- --gallery energy-2 --hour 18 --screenshot target/energy-night.png
cargo run --locked --profile test --features graphics --bin hearth-view -- --gallery materials-1 --hour 6 --screenshot target/materials-1.png
```

In preview and gallery mode, the seed and optional `--habitat damp-grove|mixed-woodland|dry-scrub` select a real starting
district through the world owner's `generate_natural_world_start`. Natural soil and bedrock
use bounded solid/air crossing centroids with stronger vertical soil-step beveling, restrained
six-cell-scale deformation, cached shared corners, shallow curved edge patches and continuous
volumetric materials. A four-cell-wide filtered occupancy gradient smooths terrain normals,
while flat soil shelves stay nearly planar. Shared corner illumination, normals and soil fractions keep adjacent terrain faces
continuous; edges against authored nonterrain blocks stay straight. Four filtered volumetric fields
describe broad grass and earth color masses, mineral plates, broken bedding seams and restrained
surface marks without a repeating terrain texture or relief normals. Seam contrast is strongest
on vertical rock and fades with pixel footprint. Turf pigment responds to moisture, exposure,
slope and seasonal dormancy; dry scrub is ochre, moist ground green, and caves retain bare earth.
Direct-sun shadow visibility also tints daylight ambient toward cool sheltered colors, without
changing the stored skylight or night lighting.
Living trees use species-dependent faceted tapered trunks, branch heights and crown profiles:
wide oaks, trailing willows, slender cream-barked birches, spreading pinyons and tapered junipers.
Overlapping, stratified folded sprays with per-tree crown proportions and darker lower layers give
each crown a coherent silhouette; evergreen needles and broad deciduous leaves use distinct indexed
cutouts. Each folded spray shares six vertices across four triangles. Separate deterministic wood and foliage streams
keep branching stable across seasons at the same growth stage. Bedrock uses broader angular
planes and less contour deformation than soil. Seasonal grass, broadleaf rosettes, pinnate ferns,
fallen leaves and loose stones are cosmetic vertex-colored details rooted in the actual upward
terrain triangles. The existing living-canopy shade query drives understory density and species
selection at the display tick. Deep shade favors litter; moist partial shade favors spring/summer
ferns, while open ground supports grass. Visible forage sites suppress cosmetic scatter entirely.
The landscape mesher also projects authoritative wild-food opportunities into berry and nut shrubs,
tuber leaves, mushroom caps, golden grain ears and low legume pods at their actual sites. Dormant living shrubs lose their fruit;
depleted fungi, tubers and dry seed patches are not drawn. The landscape mesher also derives shallow pools from
located natural springs with actual standing water. Only the private center of the spring's natural
terrain patch is lowered; shared edges and collision remain unchanged. It fits a horizontal plane
to the stored volume inside that bounded visual basin and darkens the wet floor. Filled sites
suppress cosmetic grass; drained sites keep the basin shape but emit no water mesh. These meshes confer no gathering or visibility rights.
Live play retains the nearby drawable column window and its terrain/tree buffers until the
render origin, world revision, season, regional wind, local/neighbor canopy radii, forage
appearance or natural spring volumes change. The window queries generated columns directly,
including new in-range generation without a player chunk crossing. Leaving the window releases
drawables, never authoritative terrain or saved matter. Ordinary unchanged slow ticks do not
rebuild or upload landscape buffers; resident models, lights and shader animation still refresh.
The viewer's display season affects decorative ground and crowns, not the simulation's stored
surface-resource lifecycle. Folded leaf sprays use a thin-foliage transmission term and a subtle
presentation-only breeze, evaluated identically in the surface and cutout shadow vertex shaders.
The adapter uses two 4096-square sun shadow cascades: a fine 20 m half-width cascade leaning
along the horizontal view direction for crisp contact shadows near the player, and a 96 m wide
landscape cascade. Receivers hand off between them through a dithered band and are offset along
their normal by one cascade texel, scaled up at grazing sun angles. It also uses finite
energy-backed warm point lighting, valley haze plus ridge aerial perspective whose color takes the
same sun-side twilight glow and haze halo as the sky horizon (so distant silhouettes dissolve into
the sky behind them), broad two-tone clouds, half-resolution HDR bloom, depth-based contact
occlusion and a directional edge filter.
The free camera supports `--offset-x` and `--offset-z` in addition to rise and angles.
`--animation-time <seconds>` sets a fixed visual animation phase for a screenshot (0–3600,
default 0), independently of the display hour and simulation.
For a repeatable capture-scene performance measurement, add `--benchmark-frames 20` to a
screenshot command. The adapter warms up three frames, then reports synchronized CPU/GPU
wall-clock median and p95 latency; this excludes generation, startup and readback. Collision,
mining and canopy shade still use the authoritative world. The initial eye height comes from
the authored player locomotion definition; terrain and tree culling bounds enclose the actual
opaque, cutout and water mesh vertices; GPU drawables with animated leaves include a 0.12 m
margin on each axis for camera and shadow culling. Text play remains the gameplay interface.

Keep generated screenshots under ignored `target/`; public captures belong on the
[Deep Hearth website](https://ingenivel.com/games/deep-hearth/), not in this repository.

## Frame order

1. For each sun cascade, render opaque casters with `SHADER_SHADOW` and cutout casters with
   `SHADER_SHADOW_CUTOUT` into that layer of a two-layer directional-light depth array, using the
   cascade's own `CutoutShadowFrame`. Both pipelines have no color target.
2. Render `SHADER_SKY` into the linear HDR target without depth writes.
3. Dispatch `SHADER_LIGHT_CULL` once per 16x16 screen tile.
4. Render opaque and cutout geometry with `SHADER_SURFACE` into linear HDR plus depth.
5. Make the opaque HDR color and depth readable, then render `SHADER_WATER` back-to-front.
6. Render `SHADER_SMOKE` back-to-front, preferably into the same HDR target. Dense particle systems
   may use a half-resolution target and composite once to reduce overdraw.
7. Live first-person play renders the held item and hand with the ordinary surface pipeline into
   HDR using a separate cleared depth attachment. The foreground model receives scene lighting
   but neither clips against nor modifies world depth, casts world shadows, or enters simulation.
8. Dispatch `SHADER_BLOOM` into a half-resolution `rgba16float` storage texture.
9. Render `SHADER_POST_PROCESS` to the display target. The display target performs the final linear
   to sRGB conversion; do not pre-encode the HDR inputs.

Shadowing and bloom are optional. If their programs remain compiled while disabled, bind valid neutral
resources: depth 1.0 in both shadow layers and black for bloom. The surface program binds the
shadow array as `texture_depth_2d_array` (layer 0 fine, layer 1 wide) and samples it with
`textureSampleCompareLevel`, so cascade selection may vary per fragment.

WGSL/WebGPU depth is 0.0 to 1.0. The supplied projection and inverse projection matrices must use
that convention. Water and smoke output premultiplied alpha and require ONE / ONE_MINUS_SRC_ALPHA
color blending with depth testing enabled and depth writes disabled.

Each render definition declares a depth mode (`Disabled`, `ReadOnly`, `ReadWrite`) and color target
(`None`, `LinearHdr`, `Display`). Read modes use less-equal depth comparison. Scene-color, bloom, and
post-process linear samplers clamp to edge; the shadow comparison sampler also clamps to edge and uses
less-equal comparison.

## Surface resources

The surface and cutout-shadow programs consume the texture baker without transcoding:

| Binding resource | GPU representation |
| --- | --- |
| indexed texture mips | `R8Uint` 2D array, loaded as `texture_2d_array<u32>` |
| palette rows | `R16Uint` 2D texture, width 16 |
| palette colors | `Rgba8Unorm` 2D texture, width 16 |
| mesh texture key | low 16 bits: array layer; high 16 bits: palette row |

Fetch palette indices with `textureLoad`; never linearly filter them. Surface derivatives select one of
the authored 32/16/8/4/2/1 discrete mips. The Rust texture contract injects the base side and maximum mip
into shared WGSL so surface and cutout-shadow code do not duplicate those constants.

Route fully opaque geometry through `SHADER_SHADOW` and `Cutout` descriptors through
`SHADER_SHADOW_CUTOUT`. A nominally `Opaque` texture with vertex tint alpha below 1 must
also use the cutout-shadow pass, since the vertex-only opaque pass cannot discard faded
fragments. Blend-mode geometry needs an explicit adapter policy before casting shadows.
Surface lighting may offset the palette shade for RGB, but alpha must come from the original
indexed shade. This keeps cutout coverage invariant under lighting and aligned with the
cutout-shadow pass, including palettes whose alpha differs between shades. If a light-shifted
shade crosses an alpha boundary, the surface also retains the original RGB rather than using
the pigment of a transparent hole. Both passes use the same indexed-alpha discard threshold
after multiplying palette opacity by the interpolated vertex tint opacity. The cutout shadow
therefore cannot cast a shadow for a surface fragment discarded by its tint.

Surface vertex locations are:

| Location | Value |
| --- | --- |
| 0 | world position `vec3<f32>` |
| 1 | authored UV (soil fraction and moisture for natural terrain) plus sky/block light `vec4<f32>` |
| 2 | world normal plus ambient occlusion `vec4<f32>` |
| 3 | packed texture key `u32` |
| 4 | linear tint `vec4<f32>` |
| 5 | secondary opaque texture key `u32` |
| 6 | interpolated secondary material weight `f32`; -1 for thin living foliage |

Natural soil and stone use distinct primary/secondary keys and complementary corner blend weights.
Their shared UV lanes carry soil fraction and moisture; the surface shader evaluates continuous
three-dimensional pigment fields at the fragment's position using the mesh normal. Noise
frequencies fade with the pixel footprint to limit aliasing. `SurfaceFrame.shadow_view_projection`
is `array<mat4x4<f32>, 2>` (fine cascade first), and `fog_height_distance.w` is storm strength,
which suppresses the sun-side fog glow. Append `terrain_origin: vec4<f32>` to
`SurfaceFrame` (336 bytes total); its xyz lanes contain the integer render origin modulo 1024 metres.
The w lane is turf dormancy (0 for active spring/summer, 0.65 for autumn, 1 for winter).
The hash domain wraps at that distance to preserve phase across rebases and chunk edges. No
small repeating terrain image is sampled. Other surfaces keep authored UV and equal keys (zero
blend weight, or a negative wind/compliance marker for thin living foliage); cutout coverage is unchanged. The reserved texture key `0xffffffff` in both
key lanes selects an opaque vertex-colored surface: the shader uses the linear tint directly
without a palette lookup. It is used for cosmetic ground cover and wild-food geometry in the opaque pass.
The reserved key `0xfffffffe` in both lanes selects an opaque emissive tinted surface, used for
charged hearth flames and embers with bounded visual flicker. It is independent of daylight and
does not create an energy store, grant heat, or establish visibility.

The opaque shadow pass reads world position and foliage weight and has no fragment stage. The cutout shadow pass
reuses surface locations 0, 1, 3, 4, and 6, including vertex tint alpha and the foliage marker,
and samples palette alpha, so it needs no separate shadow-mesh layout. `CutoutShadowFrame`
contains the shadow view-projection matrix followed by `origin_time: vec4<f32>` (80 bytes total).
The xyz lanes must match `SurfaceFrame.terrain_origin.xyz`; w must match its animation time.
Both shadow programs and the surface vertex program call the shared `dh_leaf_position` function,
with spatial phase periodic at 1024 metres and displacement bounded to 0.11 m per axis. Negative
equal-key weights encode the regional front (1 = calm; 2–5 = breeze E/W/N/S; 6–9 = gusting E/W/N/S)
and a fractional half-unit of flexibility. The weather owner resolves the front at the chunk's
actual coordinates and mesh tick. Grass, ferns, rosettes and wild-food leaves bend with anchored
roots and flexible tips; tree sprays use full compliance. Canopy shade reduces ground-cover
compliance. Stones, litter, fungi, trunks and unmarked geometry remain stationary. Calm air
has no wind displacement. This is a regional presentation approximation, not individual airflow
or physical plant dynamics.

## Tiled lighting

`SHADER_LIGHT_CULL` dispatches one `[64, 1, 1]` workgroup per 16x16 tile. In `LightCullFrame`,
`viewport_tiles.xy` is viewport size in pixels and `.zw` is tile count. `light_count.x` is the valid
point-light count. The output count buffer has one `u32` per tile; the index buffer has 32 `u32`
entries per tile.

Order the point-light buffer deterministically by visual priority plus stable light ID. The culler
considers at most 512 lights and retains the first 32 overlaps in that order. `SurfaceFrame.light_grid.x`
is tile columns and `.z` is the valid point-light count.
When no point lights are provided, set `SurfaceFrame.light_grid.z` to zero and
bind nonempty neutral storage buffers (one point-light record and one count/index
each). The surface program returns before any tile-buffer reads in that case,
so no viewport-dependent culling buffers or compute dispatch are required.
The desktop adapter projects current finite-energy light sources, sorts by descending source
level then stable store ID, and caps at 512. It rebuilds tile buffers on viewport resize and
uses conservative projected light bounds, including lights intersecting the eye plane.
Warm light radiance and subtle flicker are visual; point lights do not cast occlusion shadows,
so they can spill through walls. Simulation-side block-aware illumination remains authoritative.

## Effect inputs

- Water receives opaque scene color plus matching depth. The desktop adapter copies HDR color only
  when a water mesh is in the frustum, then renders premultiplied water back-to-front with a read-only
  depth attachment before bloom. Water reuses surface vertex locations 0 (position) and 4 (linear
  tint); `WaterFrame` is 288 bytes. `viewport_size_inverse.xy` is viewport size and `.zw` is inverse
  size. Shallow pools use narrow shore highlights, colored body scatter and small analytic ripples.
  Reflections follow ray elevation and the same sun/opposite-sun moon directions as the sky,
  including its sun-side horizon glow; `fog_height_distance.w` is storm strength as for surfaces.
  Shore pigments dim at night. The reflection is analytic, not a reflected scene render.
- Smoke instances use corners in location 0, center plus normalized age in location 1, size plus
  rotation/seed in location 2, and linear color in location 3. Soft particles use opaque depth.
  `near_far_viewport` contains near, far, viewport width, and viewport height.
  The desktop adapter emits a bounded deterministic set of billboards from active
  combustion sources only, with density/opacity driven by the local light level. It
  sorts them back-to-front and composites after water, before bloom. Smoke is a
  presentation effect, not a transported atmospheric material.
- Sky uses a fullscreen triangle generated by `vertex_index` and no textures. The 192-byte
  `SkyFrame` ends with `cloud_origin_height: vec4<f32>`: xy are render-origin xz modulo
  1024 m, z is the cloud plane altitude relative to that origin (96 m in world space), w
  is storm strength. The three periodic cloud fields move at the authored horizontal drift velocity
  in `cloud_coverage_speed.yz` (metres/second). Their world-space projection produces camera
  parallax and fades near the horizon. A directional twilight glow, fixed full moon opposite
  the sun and compact angular stars distinguish the night sky. Clouds occlude the celestial
  bodies; sky twilight persists beyond direct sunlight. These are presentation effects, not
  simulated clouds, precipitation or lunar phases.
- Bloom writes half-resolution HDR. `source_inverse_size.xy` is inverse source size, `output_size.xy` is
  output extent, and `threshold_knee.xy` is threshold plus soft-knee width.
- Post process performs directional edge antialiasing, contact occlusion, tone mapping and display
  effects. `exposure_bloom.xy` is exposure plus bloom intensity; `.zw` is inverse bloom size.
  `PostProcessFrame` is 160 bytes: append inverse view-projection (64 bytes), camera position/near
  plane (16 bytes), then far plane/contact radius/contact strength/padding (16 bytes) to the four
  original 16-byte lanes. Bind matching readable scene depth at group 1 binding 3. Contact occlusion
  uses six depth taps with world-space radius and discontinuity rejection; sky remains unoccluded.

## Maximum shader work

| Program | Texture reads | Noise layers | Local lights | Largest loop |
| --- | ---: | ---: | ---: | ---: |
| surface | 8 | 4 | 32 | 32 |
| light cull | 0 | 0 | 0 | 8 |
| water | 2 | 1 | 0 | 0 |
| smoke | 1 | 3 | 0 | 0 |
| sky | 0 | 3 | 0 | 0 |
| bloom | 4 | 0 | 0 | 0 |
| post process | 15 | 0 | 0 | 6 |
| opaque shadow | 0 | 0 | 0 | 0 |
| cutout shadow | 3 | 0 | 0 | 0 |

These are authored worst-case invocation budgets, not measured timings. Update the definition, tests,
and this table together when a budget changes; profile the real adapter before increasing a limit.
