# Block-Survival Mechanical Parity

**Role:** Comparative design and implementation audit against Minecraft's block-survival substrate.

This page is a comparison checklist, not current implementation authority. Use [`STATUS.md`](STATUS.md) for what
exists today, [`GAME_DESIGN.md`](GAME_DESIGN.md) for intended player experience, [`TECHNICAL_DESIGN.md`](TECHNICAL_DESIGN.md)
for implemented semantics, and [`DIRECTION.md`](DIRECTION.md) for integration priority.

The reference game is the current stable Minecraft: Java Edition. This audit was verified against Java Edition
26.3 and the corresponding implementation descriptions at [How Java Minecraft Works](https://minecraftdocs.dev/).
Future work that depends on a version-sensitive Minecraft detail should refresh that detail rather than treating
this page as permanent external truth.

## Parity rule

Deep Hearth is not trying to clone Minecraft's content, code, balance, fiction, or implementation. It does need
the mechanical substrate that makes a first-person block-survival game immediately understandable.

The governing question for every foundational mechanic is:

> Can the player do the familiar thing at least as directly, and if Deep Hearth models it differently, does the
> different model produce a concrete benefit without removing the familiar verb?

The comparison uses these verdicts:

| Verdict | Meaning |
| --- | --- |
| `PARITY+` | The familiar mechanic exists or the current owner model is materially stronger while preserving the familiar action. |
| `PARITY` | The mechanic is equivalent enough for the block-survival shell. |
| `PARTIAL` | An authoritative part of the mechanic exists, but the familiar action or broader system remains incomplete. |
| `DIFFERENT+` | Deep Hearth should deliberately differ because its physical model gives a concrete benefit, while still preserving the familiar action grammar. |
| `GAP-P0` | Missing substrate blocks ordinary first-person block-survival play. Close before further breadth is treated as the main integration frontier. |
| `GAP-P1` | Missing familiar system materially weakens the first-day or sandbox loop, but does not block walking around and manipulating a basic world. |
| `GAP-P2` | Important later sandbox breadth. It can follow a coherent first-day shell. |
| `OUT-OF-SCOPE` | Minecraft has the feature, but Deep Hearth has a deliberate replacement or does not need that content family for mechanical parity. |

`Better` never means "has more fields." It means the model gives the player more coherent causes, decisions,
recovery, scale, or performance while remaining legible and usable. An internally sophisticated system that
removes a basic player action is a regression, not an improvement.

## Overall verdict

Deep Hearth is substantially deeper than Minecraft in several simulation domains, but it is not yet mechanically
at parity with Minecraft's basic sandbox substrate. Its strengths are downstream of a generated
world and direct-control core whose interactive presentation and broader sandbox shell remain incomplete.

Strong current foundations:

- exact matter custody, composition, temperature, provenance, particle state, preservation history, and
  conservation;
- finite fluids and energy stores, explicit losses, reservations, occupancy, and delayed-work custody;
- material-backed equipment, wear, service, upgrades, disassembly, and physical capability resolution;
- structural support, load, failure, and material-backed construction;
- deterministic owner boundaries, checked integer physics, strict trusted-load validation, and replayable work;
- renderer-neutral indexed textures where each authored texel is one byte before shared palette lookup, with
  pattern and palette-row deduplication;
- player physiology that already has stronger causal vocabulary than Minecraft's hunger-only survival pressure.

Foundational blockers:

- only bounded mass-removing terrain excavation exists; general placement/state mutation, rich shapes, block updates, scheduled behavior, and sparse voxel-to-owner attachments remain absent;
- continuous fixed-point body position, persisted velocity/stance, 20 Hz walk/sprint/crouch/jump control,
  gravity, falling, ledge-safe crouching, and swept full-cube collision now exist; swimming and general shape
  collision do not;
- no camera/input adapter; bounded fixed-point player-eye targeting plus typed held primary and secondary
  interaction intents now exist in core;
- held excavation now admits, progresses, completes, and chains canonical timed batches on the 20 Hz control
  clock while preserving authored mining costs; secondary hotbar use can consume one unambiguous selected food
  commodity, while an explicit projected stack can select among visible freshness cohorts without exposing lot IDs;
  with empty hands, secondary use gathers up to one authored direct batch from a co-located natural opportunity or drinks one finite source, respects carried capacity and work budgets (small fresh emergency forage can cost vitality), and rejects ambiguous local contexts. Explicit quantities remain exact;
  secondary use can also place an authored finished storage object into generated air adjacent to the pointed face, with body/object
  overlap rejection; carried logs can set posts/framing and carried boards can set one conserved 1 m² × 10 mm supported
  timber cover panel through atomic timed hand-setting. Only the completed 6.5 kg panel reduces overhead thermal exposure.
  Primary break targets a visible structure before terrain and can recover an isolated local member through timed work and exact matter salvage.
  Broader panels/joints, dependent/cascading demolition, general terrain placement, broader interact semantics, and adapter feedback remain absent;
- no generic dropped-item world entity or rendered container UI shell; logistics now persists a nine-slot semantic
  hotbar and inventory exposes one carried/local-container projection; familiar material stacks preserve meaningful
  physical/freshness boundaries and can drive partial same-voxel storage transfer without exposing lot IDs; selected carried material
  can also be dropped into exact finite surface custody and later recovered without losing its physical profile,
  provenance, or storage history;
- deterministic terrain generation, habitat variation, localized weather fronts and admitted-player neighborhood demand exist; residency/unload streaming,
  coherent regional biome/climate fields, and open-ended world discovery do not;
- generated direct skylight, darkness, fueled local light, seasonal wind/temperature fronts and survival cooling exist; propagated block light, precipitation, and general environmental heat transport do not;
- finite kobold residents, bounded patrols, nonlethal melee/contact, alarm and material-backed scavenging exist; a general spatial entity runtime, projectiles, vehicles, and broader AI do not;
- no world-space fluid field or fluid flow;
- no graphics backend, section mesher, visibility system, audio, input adapter, or save-file storage adapter.

The first compact block-world storage/generation slice now exists, so the practical conclusion has narrowed:
Deep Hearth should stop using the bounded six-edge opening graph as the shape of future world interaction. It
remains useful evidence for existing owner interactions, but ordinary play still needs adapter residency,
broader block placement and use, and the first-person presentation/input shell over generated cells. Deeper industrial work should build on that substrate, not
continue to get farther ahead of it.

## 1. Runtime, time, and authority

Minecraft's server owns the world at a fixed 20 ticks per second. The client renders independently, predicts
selected actions, and is corrected by server authority. Deep Hearth now has a persisted 20 Hz direct-control
clock while retaining a slower exact accounting clock for its materially richer long-running simulation.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Authoritative world tick | 20 Hz, 50 ms game tick | Persisted `ControlTick` advances at 20 Hz; one canonical orchestrator runs a slow `SimulationTick` transaction every 72 control ticks | `DIFFERENT+` foundation | Put continuous movement/collision and direct world interaction on `ControlTick`; keep one canonical mutation path. |
| Calendar scale | Day/night is a world clock layered on the tick | Calendar remains 24,000 slow ticks per 86,400 represented seconds; the 50 ms control clock is independent | `DIFFERENT+` foundation | Keep direct-control cadence independent from accelerated calendar/slow physical accounting. |
| Long-running work | Furnaces, growth, effects, block ticks advance over many game ticks | Most persisted jobs/work retain exact 3.6-second `TickSpan` schedules and boundary admission; block excavation converts its authored `TickSpan` duration to an exact 20 Hz `ControlTick` schedule | `PARITY+` | Keep slow durable work where responsiveness is irrelevant; use control-time schedules for direct responsive interactions without changing their authored physical totals. |
| Client frame cadence | Independent of server tick | No client/render loop in project scope | `GAP-P0` | Adapter must render independently from simulation and interpolate authoritative transforms. |
| Prediction | Client predicts movement, breaking, inventory and selected interactions | No interactive client | `GAP-P1` | Singleplayer can begin without network prediction, but the adapter boundary should not prevent prediction later. |
| Server/client split | Real logical client/server separation even in integrated singleplayer | Headless core plus future adapters, no network protocol | `DIFFERENT+` | Do not copy the packet architecture prematurely. Preserve a clean command/read boundary so a client/server split can be added without rewriting simulation ownership. |
| Determinism | Seeded worldgen but runtime behavior includes RNG and thread-sensitive implementation details | Explicit deterministic continuation, stable ordering, no ambient RNG | `PARITY+` | Preserve this advantage. Introduce state-owned or position-derived PRNG streams when ecology/random ticking actually needs them. |
| Tick overload | Can fall behind or skip timing obligations in implementation-specific ways | Canonical tick semantics are not skipped by batch helpers | `PARITY+` | Keep semantic correctness as authority. Rendering may drop frames; simulation should not silently drop state transitions. |
| Background work | Chunk generation, lighting, meshing and IO use worker lanes | Core currently mostly synchronous ownership | `GAP-P1` | Parallelize derived/generative work only after owner boundaries exist. Deterministic commit order stays authoritative. |

### Time decision

The timing blocker is closed at the substrate level. `ControlTick` is authoritative at 20 Hz, persists through
save/load, and is advanced only by `advance_control_tick`. Every 72nd control step executes the existing
3.6-second `SimulationTick` transaction. Generated-world body gravity/collision runs on those control steps;
`advance_tick` fast-forwards only a standing grounded motionless body with no pending control-rate consequence and otherwise fails closed. Trusted
load rejects incoherent clock pairs and unrepresentable terminal substeps.

This deliberate multi-rate design is stronger for Deep Hearth than forcing all industrial and physiological
accounting to 20 Hz. Existing slow work can start only on an exact 72-step boundary, validated schedule tokens
bind the exact control tick, and generated-world slow work additionally requires body ground contact and zero
horizontal body velocity. Responsive movement, targeting, breaking, combat windows, and similar mechanics belong
on control time. Horizontal walking now uses that path; the remaining P0 is demand streaming/access, richer
locomotion verbs, and direct world interaction rather than the clock substrate.

## 2. World address space, chunks, sections, and streaming

Minecraft stores a huge world in chunk columns and 16x16x16 sections. Each section palette-compresses 4,096 block
states and tracks cheap counters so empty or inactive sections can be skipped. Deep Hearth now uses the same
proven spatial granularity for authoritative storage while retaining wider coordinates and its own ownership model.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Integer voxel coordinates | Integer block positions | `VoxelCoord` uses checked-friendly signed `i64` axes | `PARITY+` | Keep the wider coordinate vocabulary. |
| World cells | Every generated/loaded position resolves to a block state | `WorldState::block_at` distinguishes generated air from absent chunk truth | `PARITY` substrate | Extend this read surface into collision/raycast/render snapshots without creating another world authority. |
| Chunking | 16x16 horizontal chunk columns | Persisted sorted 16x16 `WorldChunk` columns | `PARITY` | Keep unless measurement later justifies a different derived render partition. |
| Vertical sections | 16x16x16 block sections | Sorted 16-cubed `WorldSection` records; absent sections in a generated chunk are canonical air | `PARITY` | Reuse section bounds for later lighting, meshing and activity summaries. |
| Palette compression | Section-local palette plus bit-packed indices | Local `BlockStateId` palette with minimum-width packed `u64` indices; one-state sections store no index words | `PARITY+` | Keep the compact common case and add only measured summaries/sidecars. |
| Empty-section fast path | Counters allow all-air/tickless sections to skip work | Empty sections are omitted; stored sections maintain validated exact `non_air_count` | `PARITY` foundation | Add ticking/fluid/light/activity summaries only when those owners exist. |
| Heightmaps | Several heightmaps accelerate surface queries | Seeded terrain exists, but no persisted/derived height summaries | `GAP-P1` | Derive height summaries for sky exposure, spawning, visibility, and repeated surface queries. |
| Block entities | Sparse per-position extended objects for chests, furnaces, etc. | Equipment/stores are independent owner records with optional voxel locations | `DIFFERENT+` | Keep domain owners for consequential machine/storage state. Add a sparse voxel attachment/index that points from world cells to owner identities rather than duplicating owner state inside a generic block entity blob. |
| Chunk lifecycle | Generated, loaded, ticking, visible states differ | Persistent generation identity plus atomic admitted-player 3x3 demand generation exists; residency/ticking/visibility tiers do not | `GAP-P0` | Add adapter-driven residency/unload without making renderer distance authoritative. |
| Render distance | Client loads/renders a bounded chunk radius | None | `GAP-P0` | Adapter owns render residency. It must not define simulation authority. |
| Simulation distance | Server ticks a bounded region | Current state is small enough to tick globally | `GAP-P1` | Add explicit activity levels when world scale demands them. Far industry/ecology may use deterministic coarse continuation rather than Minecraft-style total freezing where a better model is justified. |
| Streaming | Chunks enter/leave memory around demand | Missing player-neighborhood chunks can be generated deterministically and atomically from persisted world identity; no unload/IO residency layer | `GAP-P0` | Compose demand with adapter residency/loading and deterministic unload policy. |
| World border | Bounded gameplay border despite large address space | No border | `OUT-OF-SCOPE` | Not needed for parity. Coordinate and generation limits should still fail safely. |

### Better-than-Minecraft storage target

Deep Hearth should not answer richer physics by making every voxel enormous. The efficient target is two-tiered:

1. a compact palette-compressed cell stores the ordinary block state needed for geometry, interaction class,
   appearance, and default physical material; full-cube default mass is derived from material density and
   section summaries retain exact represented mass for conservation accounting;
2. sparse per-section sidecars store exceptional generated state such as temperature departure, moisture,
   damage, contamination, exact embodied trace, active process identity, or other values that actually differ
   from the block-state default.

This can store more meaningful information than Minecraft without paying for every possible property on every
cell. A stone voxel at ambient conditions should remain close to a small palette index. A heated, cracked,
water-saturated structural stone voxel can acquire sparse state only while those facts matter.

## 3. Blocks, block states, shapes, and update semantics

Minecraft's world is not merely cubes. A position holds a block state. The state determines collision, occlusion,
light behavior, fluid state, placement behavior, random ticking, neighbour reactions, shape updates and model
variants. Some positions also reference a block entity. Deep Hearth currently has `BlockAppearanceDefinition`,
but that is presentation metadata, not a runtime block model.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Block type registry | Stable block definitions | `WorldRegistry` owns `BlockDefinition` separately from material and appearance | `PARITY` foundation | Extend behavior fields only when a real world verb needs them. |
| Block state | Compact state from finite properties | Immutable `BlockStateDefinition` values are referenced by compact `BlockStateId` in sections | `PARITY` foundation | Add finite state properties/orientation as placement/update mechanics arrive. |
| Material vs block | Blocks often encode gameplay properties separately from item/material concepts | `BlockDefinition` references commodity identity and exact represented mass; full-cube mass is validated from material density | `DIFFERENT+` | Keep material/form authority separate from block identity and preserve exact matter through generation, breaking, and placement. |
| Full cube | Common 1x1x1 solid | Blocks currently classify collision as `Empty` or `FullCube` | `PARITY` foundation | Use full cube as the fast path for collision/meshing; richer shapes follow. |
| Partial block shapes | Slabs, stairs, fences, doors, snow layers, etc. | None | `GAP-P1` | Add immutable voxel-shape/collision-shape definitions with orientation/state variants. |
| Replaceability | Grass, fluids, snow etc. have placement replacement rules | No block placement model | `GAP-P1` | Define replacement/placement legality by block state and target face. |
| Orientation | Placement derives facing/axis/half from click and player direction | No generic placement | `GAP-P1` | Placement resolver derives the candidate state from hit face, hit point and player orientation. |
| Collision shape | State-specific | Direct player movement consumes `Empty`/`FullCube` collision definitions | `PARITY` foundation | Extend the same query path to partial immutable shapes. |
| Visual shape | May differ from collision | Appearance only, no geometry | `GAP-P1` | Keep render shape separate from collision and interaction shape. |
| Occlusion | Faces can cull against neighbouring geometry | No mesh world | `GAP-P0` | State exposes face-occlusion masks for meshing. |
| Light emission/opacity | State-specific | Shader vocabulary exists, no world light source | `GAP-P1` | State supplies gameplay light emission and light obstruction independent of texture brightness. |
| Neighbour update | Nearby change can synchronously notify blocks | No generic block behavior | `GAP-P1` | Add bounded neighbour notifications owned by world mutation. |
| Shape update | State can adapt when neighbour changes | No generic block behavior | `GAP-P1` | Support deterministic state replacement derived from neighbour geometry. |
| Scheduled block tick | Deferred per-position block appointment | Production/labor schedules exist, no world block scheduler | `GAP-P1` | Add chunk-owned scheduled block/fluid appointments with deterministic ordering and persistence. |
| Random tick | Selected active blocks update stochastically | No runtime RNG/world blocks | `GAP-P2` | Add only when ecology/growth/fire needs it, with deterministic state-owned or position-derived random streams. |
| Block event | Short delayed action channel for pistons/notes/etc. | None | `GAP-P2` | Prefer typed owner events or scheduled state transitions. Do not add a generic event bus solely for parity. |
| Block entity | Sparse state beyond finite block-state palette | Separate domain records | `DIFFERENT+` | Voxel attachment points to canonical domain owner. Generic opaque NBT-like state is not the authority. |
| Breaking hardness | Block + tool determine break duration | Stone terrain authors excavation hardness and reuses canonical mining throughput/batch/wear physics for 20 Hz timed partial removal; held primary input chains repeated legal batches | `DIFFERENT+` | Preserve this physical contract and expose its existing control-rate progress through the future adapter rather than adding a parallel fast-break rule. |
| Tool requirement | Tags/tiers determine drops and speed | Capability/hardness contracts | `PARITY+` conceptually | Integrate those contracts into block breaking instead of adding parallel tool-tier tags. |
| Drops | Block destruction resolves item drops | Completed terrain excavation transfers exact stone fragments into reserved carried custody when a whole batch fits; otherwise it creates a persisted local `Drop`. Exact-local drop projection exposes physical stack facts; control-time pickup takes as much as current carried capacity permits and leaves the same conserved remainder. Natural opportunities never auto-pick | `PARITY+` core custody | Adapter renders/spatializes the drop projection; keep capacity limits as partial pickup plus world retention rather than matter deletion. |

## 4. Rendering, textures, meshing, and visibility

Minecraft bakes block models into quads, uses texture atlases, builds meshes per chunk section, culls hidden faces,
rebuilds dirty visible sections, and submits terrain through a modern GPU path. Deep Hearth has unusually compact
texture and shader definitions but no world mesher or graphics backend.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Authored block textures | Resource-pack images | 32x32 indexed `TextureDefinition` | `DIFFERENT+` | Keep indexed authored textures. They are compact and support palette variation. |
| Texel storage | GPU-resident color textures/atlases | `PackedTexel` is exactly 1 byte: 4-bit palette slot + 4-bit shade | `PARITY+` at asset payload | Preserve. One 32x32 base pattern is 1,024 indexed bytes versus 4,096 raw RGBA8 texel bytes before shared palette overhead. |
| Mipmaps | Texture mip chain | Deterministic indexed mip chain | `PARITY+` | Keep deterministic mip generation and point-sampled index lookup. |
| Pattern deduplication | Atlas stitches resources; identical source images are not the central semantic model | Baked layout deduplicates identical indexed patterns | `PARITY+` | Keep. |
| Palette reuse | Tint systems and texture assets vary color by different mechanisms | Shared 16-color ramps and deduplicated palette rows | `PARITY+` | Use material/biome/environment bindings to exploit this without proliferating textures. |
| Alpha classes | Opaque/cutout/translucent render layers | `Opaque`, `Cutout`, `Blend` | `PARITY` | Integrate into block mesh render queues. |
| Order-independent transparency | Java 26.3 can use an optional OIT path; otherwise translucent geometry still uses performance-oriented sorting | Alpha mode definitions only | `GAP-P2` | Start with correct bounded translucent sorting. Add OIT only if actual overlapping water/glass/particles justify its cost. |
| Graphics backend | Java 26.3 supports modern OpenGL/Vulkan rendering infrastructure | No backend | `GAP-P0` | Choose adapter backend by platform support and measurement. Core shader definitions remain backend-neutral. |
| Window/input backend | Java 26.3 uses SDL3 | No platform adapter | `GAP-P0` | An SDL3/winit-class adapter is required, but the library choice does not belong in simulation authority. |
| Cube face mapping | Block models often resolve to quads | Six-face `BlockAppearanceDefinition` | `PARITY` for cubes | Use as fast path, not the full block model system. |
| Non-cube models | Baked model quads for stairs, plants, doors, etc. | Object appearances exist, no block geometry model | `GAP-P1` | Add renderer-neutral block model geometry and state-to-model selection. |
| Section mesh | Derived mesh for local chunk section | None | `GAP-P0` | Mesh loaded sections from immutable/snapshotted world data. Mesh is derived cache, never authority. |
| Meshing snapshot | Worker meshing reads copied section/block-entity data rather than mutating the live world | No world mesh lane | `GAP-P0` | Snapshot the bounded section neighbourhood needed for meshing so background work cannot race authoritative state. |
| Hidden-face culling | Faces against opaque neighbours omitted | None | `GAP-P0` | Use block occlusion masks and neighbour state. |
| Dirty rebuild | Changed section marked and rebuilt | None | `GAP-P0` | Track mesh generation/dirtiness per render partition. |
| Rebuild granularity | Minecraft can rebuild a 16-cubed section | None | `DIFFERENT+` opportunity | Start with section rebuilds for simplicity, then profile. If frequent rich-state changes dominate, smaller mesh pages/meshlets are justified; do not optimize speculatively. |
| Frustum/visibility | Section visibility traversal plus camera frustum | None | `GAP-P0` | Add camera frustum and section visibility. Optional occlusion refinement can follow. |
| Draw batching | Java 26.3 renders terrain with MultiDrawIndirect on supported devices | Shader definitions only | `GAP-P0` | Adapter should batch by pipeline/material and use indirect/multidraw where backend supports it. |
| Dynamic lights | Vanilla gameplay mostly block light, renderer has fixed world-light path | Shader work budget already allows dynamic lights | `GAP-P2` | Do not make dynamic point lights substitute for authoritative block/sky light. They may augment visuals later. |
| Renderer authority | Renderer consumes client copy/derived data | Core explicitly keeps renderer IO outside `AppState` | `PARITY+` architecture | Preserve this separation. |

### Texture efficiency claim

The current texture representation is one area where a narrow "better" claim is justified. For one unique 32x32
pattern, Deep Hearth stores one byte per indexed texel, and its complete 32, 16, 8, 4, 2, 1 mip chain contains
1,365 indexed texel bytes. The same texel count in raw RGBA8 is 5,460 bytes. Shared ramp tables and palette rows
add overhead, but that overhead is amortized and both identical patterns and identical palette rows are deduplicated.

This does **not** mean Deep Hearth's renderer is currently more efficient than Minecraft's. There is no world
renderer yet. It means the authored/baked texture payload has a strong compact representation worth preserving
when the actual mesher and GPU adapter are built.

## 5. Camera, input, targeting, movement, and collision

This remains a P0 integration disparity because there is no camera/platform input shell or residency/unload
streaming layer, but the terrestrial body and block-target query now use authoritative geometry. Deep Hearth
persists fixed-point position, velocity, and stance; consumes normalized world-space control at 20 Hz;
accelerates/brakes deterministically; integrates gravity and grounded jumping; sweeps standing/crouching bodies
against generated full-cube terrain; and resolves bounded fixed-point view rays from authored stance-specific eye
height.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Mouse/controller look | Continuous yaw/pitch camera | No input/camera adapter; core accepts a validated normalized fixed-point `ViewDirection` | `GAP-P0` | Add camera orientation and input sampling in adapter/client state; convert the resulting forward vector at the command boundary. |
| Player position | Continuous 3D position | Persisted fixed-point `WorldPoint`; voxel locality is derived | `PARITY` foundation | Keep one transform authority. |
| Velocity | 3D delta/velocity affected by input and environment | Persisted signed horizontal and vertical velocity; horizontal control is normalized fixed-point input | `PARITY` foundation | Extend only with live stance/environmental effects rather than speculative components. |
| Collision box | Player AABB | Authored 0.6 m width with persisted 1.8 m standing / 1.5 m crouching height | `PARITY` foundation | Add richer block/body shapes only when required. |
| Swept collision | Movement vector clipped against block shapes | Deterministic X-then-Z horizontal sweep plus vertical sweep against `FullCube` terrain; exact wall/floor/ceiling contact; missing chunks fail closed as walls | `PARITY` foundation | Add partial shapes, bounded step-up, and swept contact effects without changing world authority. |
| Walking | Analog-ish continuous horizontal motion | 20 Hz normalized world-space input drives authored walking speed/acceleration through the persisted body in generated terrain | `PARITY` foundation | Keep direct walking on body control time. Retain discrete route/haul cost only for logistics and AI planning. |
| Sprinting | Faster movement with resource cost | Sprint input targets 5.6 m/s unloaded; carried mass slows both walking and sprinting, reaching approximately 3.26 m/s sprint at full load versus 2.5 m/s walking; realized speed raises settled locomotion exertion | `DIFFERENT+` | Keep physical encumbrance instead of Minecraft's weightless sprint. |
| Crouching/sneaking | Slower stance, reduced height, edge behavior, interaction modifier | Persisted 1.5 m crouch, 1.3 m/s cap, ledge guard, and collision-checked stand-up under low ceilings | `PARITY` foundation | Add interaction modifier/camera presentation with the direct-action shell. |
| Jumping | Vertical impulse | Grounded 20 Hz jump impulse; full carried load reduces authored launch speed from 5.0 to 4.6 m/s; held input cannot retrigger airborne; ordinary jump landings remain below the authored injury threshold | `DIFFERENT+` foundation | Keep jump and landing consequences on authored survival accounting; add protection only through the future general damage model. |
| Gravity/falling | Continuous vertical acceleration and collision | 20 Hz authored gravity, 55 m/s fall-speed cap, exact full-cube landing, persisted mid-fall continuation, and observable pre-collision landing impact speed | `PARITY` foundation | Add environmental modifiers without weakening deterministic integration. |
| Fall damage | Distance/velocity-derived damage | Landing at up to 8 m/s is safe; harder impact scales linearly to lethal vitality loss at terminal speed. Nonzero loss persists until the next slow survival boundary so save/load and death cleanup remain coherent | `DIFFERENT+` narrow | Fold protection/armor and other damage sources into one future damage model rather than copying arbitrary block-count thresholds. |
| Step-up | Small obstacle auto-step | None | `GAP-P1` | Add bounded step height so ordinary terrain traversal feels familiar. |
| Friction/slipperiness | Surface-dependent movement | None | `GAP-P1` | Material/block state should provide traction; ice/mud equivalents emerge from it. |
| Fluids movement | Swimming, buoyancy/drag, current interaction | No world fluid field | `GAP-P1` | Add after spatial fluids. Use density/drag/current rather than special-case-only movement. |
| Climbing | Ladders/vines/scaffolding special movement | Deliberate cardinal climb onto a clear fixed ledge up to two metres higher; continuous collision and load-dependent speed/exertion, with ordinary gravity on release | `DIFFERENT+` narrow | General climbable ladders, vines and scaffolding remain future work. |
| Edge/contact effects | Movement path encounters blocks, fire, fluids, etc. | Voxel destination only | `GAP-P1` | Track swept contact so environmental effects cannot be bypassed by fast movement. |
| Encumbrance | Vanilla inventory has no weight | Exact carried/equipment mass scales locomotion energy/hydration, sprint ceiling, and jump impulse; fractional 20 Hz cost settles through the slow survival owner | `DIFFERENT+` | Keep the same accounting for walking, jumping and short-ledge climbing; extend to swimming where physically justified. |
| Multi-step routing | Mob/path systems route through blocks | No general pathfinder; a bounded persisted opening-access graph exposes only adjacent local orientation/planning choices | `GAP-P1` | Player needs no click-to-route for WASD, but AI/logistics need pathfinding over world collision/access data. |

The persisted opening-access graph is observation/planning topology only. `AppState::available_adjacent_traversal_destinations`
exposes actor-visible graph neighbors, while walking, sprinting, crouching, jumping, gravity, and falling all share
the persisted continuous body path. Future terrain/contact mechanics must stay on that authority rather than
reintroducing a discrete player-movement work owner.

## 6. Raycasting, breaking, placing, using, and direct manipulation

Minecraft's basic grammar is point at something, then primary or secondary action. Deep Hearth's design already
requires this grammar, and core now composes bounded primary break/attack and secondary use/placement intents with
canonical owner validators. Adapter input, richer block verbs and target feedback remain missing.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Camera raycast | Crosshair selects block/entity within reach | `raycast_player_block` performs deterministic fixed-point 3D voxel traversal from the stance-derived player eye, returns the first `FullCube` block plus entry face, and fails closed at absent world truth | `PARITY` foundation | Extend the same query grammar to richer block interaction shapes and entities; adapter camera state remains non-authoritative. |
| Reach | Player has bounded interaction distance | Physiology authors 1.62 m standing / 1.27 m crouching eye height and a 4.5 m block-interaction reach; exact boundary contact is included | `PARITY` foundation | Direct actions should consume this target result while owning validators still recheck exact target legality and mutation freshness. |
| Hold-to-break | Break progress accrues every tick from tool speed, block hardness and player modifiers; client predicts while server validates | `PlayerDirectControlInput` can hold one excavation intent; any idle 20 Hz control step admits the maximum legal batch from the pointed block plus persisted active carried tool, exact control-time completion can chain the next batch, normalized progress is derivable, and typed rejection is observable | `PARITY` core | Expose the authoritative progress/target through the future adapter without duplicating excavation legality or throughput. |
| Crack/progress feedback | Visual breaking stages | Control-rate excavation exposes normalized progress and target identity, but no renderer consumes them | `GAP-P1` | Map the existing authoritative progress to adapter feedback without making visual stages authoritative. |
| Tool selection | Held hotbar item defines tool context | Logistics persists one active equipment reference into carried custody; primary block action derives the canonical mining method from that selected tool and target | `PARITY` narrow tool context | Keep this owner/reference model when the full quick-slot projection arrives; material-stack active context is still absent. |
| Placement preview | Click face and state placement rules determine result | Grounded structural plan is explicit API | `GAP-P0` | Secondary action should derive candidate placeable/block state from held stack and hit result. Heavy structural work may then continue as timed construction. |
| Instant simple placement | Most Minecraft blocks place immediately | Structural materialization takes authored work | `DIFFERENT+` | Simple loose/placeable camp blocks may commit immediately or near-immediately; materially significant structural members can require work. Do not make every block placement a construction form. |
| Contextual use | Doors, chests, crafting stations, buttons, food | Direct secondary use composes selected food, local drink, gathering and some supported placement through canonical validators; doors, machine controls and general station interactions remain absent | `GAP-P1` wider verbs | Extend the existing resolver to more owner operations without duplicating legality. |
| Attack | Primary on entity attacks | Primary intent can select a real nearby kobold contact; carried primitive melee tools and unarmed shoves spend authored exertion, wear and control-time recovery, without lethal injury or projectiles | `PARTIAL` | Expand defensive, equipment and damage consequences while retaining the canonical primary-action grammar. |
| Pick block | Creative convenience | None | `OUT-OF-SCOPE` | Development/creative tooling can add later. |
| Auto pickup | Broken drops enter inventory if possible | Design requires it; some mining/gathering already auto-land outputs | `PARITY+` direction | Generalize to world item matter once dropped entities exist. Capacity failure leaves matter in world. |

## 7. Items, stacks, hotbar, inventory, and containers

Minecraft uses count-based item stacks in slots. Deep Hearth uses exact mass-based material lots and finite
stockpiles. The underlying Deep Hearth model is stronger, but the familiar manipulation shell is still absent.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Item definition | Registry item plus prototype components | Material/form/equipment definitions | `DIFFERENT+` | Keep typed domain definitions. Add a player-facing item presentation identity that can refer to material lots, equipment or placeables without becoming another owner. |
| Item stack | Item identity + count + component differences | Inventory projects revision-bound familiar material stacks from its authoritative lots using the same physical merge rules that govern coalescing; temperature, composition, particle state and age-sensitive storage history therefore remain real stack boundaries while lot IDs stay private to the owner action | `DIFFERENT+` | Keep stack presentation derived from inventory rather than persisting a second custody model. Add discrete counts where forms actually have unit identity. |
| Stack count | Discrete count up to stack max | Natural bulk is exact mass | `DIFFERENT+` | Use counts where the form has discrete unit identity; use mass/volume for bulk. This is already the design law. |
| Hotbar | Nine quick slots | Nine persisted semantic slots span exact carried equipment IDs and material commodities; one selected slot drives primary/use/drop, can switch before action on the same 20 Hz sample, and survives save/load without duplicating custody | `PARITY` core shell | Adapter renders the bar and maps ordinary number-key/scroll gestures to the existing slot-selection request. |
| Main inventory | Slot grid | `project_player_inventory` composes total carrying state, carried equipment, exact-local stationary equipment, familiar material stacks, hotbar bindings and exact-local containers while physical mass capacity remains authoritative | `GAP-P0` adapter UI | Render this owner-derived projection rather than constructing inventory/world-item state in the adapter. |
| Weight | None | 25 kg unaided body-carry capacity plus equipment mass | `PARITY+` physical model | Keep as second constraint. Do not make the player micromanage lots to satisfy it. |
| Pickup | Item entity transfers into inventory if space | Player-created local surface drops transfer up to current carried capacity automatically; any remainder keeps its world-drop identity. Natural opportunities never auto-pick | `DIFFERENT+` physical capacity | Render the existing drop projection and make capacity blockers legible without auto-harvesting natural world opportunities. |
| Drop | Spawn item stack entity | Active carried equipment drops into exact-local stationary custody and immediately remains visible through the player projection; carried material drops into finite surface custody with physical profile, provenance and storage history preserved; both manual drops reject active exclusive work | `PARITY` core custody | Adapter renders the existing local equipment/drop projections rather than minting generic item ownership. |
| Merge nearby drops | Compatible item entities can merge | Lot coalescing exists in inventory | `GAP-P1` | World item custody may coalesce compatible material to reduce entity count while preserving physical distinctions. |
| Despawn drops | Item entities eventually despawn | Matter conservation rejects silent deletion | `DIFFERENT+` | Do not copy magical matter deletion. If cleanup is needed, use explicit decay, scattering, garbage collection into an environmental sink, or no despawn for conserved matter. |
| Container slots | Chests/furnaces expose slot policies | Exact-local stockpiles and their familiar stacks/capacity are included in the player inventory projection; partial mass moves through canonical relocation while preserving physical cohorts. Explicit player placement from carried materials rejects active exclusive work, including validated placements committed after work starts; owner-level construction of existing stores remains available for scheduled state transitions | `GAP-P0` adapter UI | Render local containers and add typed machine-slot policy where processes require it; do not duplicate storage state. |
| Shift-click/quick move | Familiar transfer gesture | `validate_quick_move_player_stack` moves the maximum fitting mass of one projected stack between carried custody and one exact-local container while canonical relocation keeps storage/locality/structure and exclusive-player-work rules authoritative | `PARITY` core gesture | Adapter maps shift-click/open-container context to the existing action; destination choice remains presentation policy. |
| Drag/split stack | Familiar manipulation | Projected stacks resolve partial mass back into revision-bound exact lot slices inside inventory | `GAP-P1` UI | UI should express count/mass intent against the projection; inventory keeps exact partitioning and stale-state rejection private. |
| Capacity rejection | Full slots block transfer | Mass, phase, temperature, enclosure and reservation constraints | `PARITY+` | Surface the physical blocker clearly while preserving expected transfer gestures. |
| Equipment durability | Stack component durability | Separate equipment condition/maintenance | `PARITY+` | Better owner model. Hotbar/item projection should show condition without flattening it to generic stack damage. |

## 8. Crafting, recipes, tools, machines, and progression work

Minecraft has recipe grids and station-specific menus. Deep Hearth already models much richer physical processes.
The missing part is not recipe depth. It is the simple shell that lets ordinary craft actions reach those owners.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Personal crafting | 2x2 recipe grid | `player_manual_craft_options` projects carried-inventory recipes and current batch availability; `validate_start_player_manual_craft` accepts recipe + batch count with optional equipment, privately selects exact durable input lots, and returns conserved outputs to carried custody; freshness-sensitive inputs use an explicit revision-bound stack choice | `PARITY` core shell | Adapter renders recipe/amount/tool/stack choices; lot IDs and owner bookkeeping stay private. |
| Crafting table | 3x3 recipe grid | No generic station UI | `GAP-P1` | A primitive work surface can widen recipes/capabilities without requiring Minecraft's exact 3x3 semantics. |
| Shaped recipe | Grid positions matter | Process input selection is commodity/mass based | `OUT-OF-SCOPE` as universal rule | Use shaped arrangement only when geometry is meaningful. Do not force physical processes into pattern puzzles. |
| Shapeless recipe | Ingredient set | Material transforms can already resolve exact inputs | `PARITY+` | Familiar recipe presentation can map to canonical process inputs. |
| Cooking/furnace | Fuel + timed recipe + output | Thermal processes and exact energy stores are much richer | `PARITY+` model | Present simple fire/cooking interactions without exposing energy bookkeeping unless it matters. |
| Tool efficiency | Tool class/tier modifies break speed | Capability and condition resolve actual work | `PARITY+` | Integrate with block hardness and direct breaking. |
| Tool wear | Durability decrements | Condition/wear curves and maintenance | `PARITY+` | Keep. |
| Repair | Anvil/grindstone/material repair | Explicit maintenance with replacement matter | `PARITY+` | Familiar repair action can compose maintenance owner. |
| Enchanting | Magic modifiers/XP | No magic progression | `OUT-OF-SCOPE` | Materials, maintenance, knowledge and technology intentionally replace enchantment as capability growth. |
| Experience levels | Generic XP currency | Information/capability/material progression | `OUT-OF-SCOPE` | Do not add abstract XP solely for parity. |
| Recipe book | Discoverable recipe browser | Commodity handbook/reverse indexes exist | `PARITY+` direction | Present them as handbook/recipe UI with authored possibility separated from current opportunity. |
| Automation | Hoppers/redstone/furnaces | Physical production, power and future logistics networks | `DIFFERENT+` | Do not copy redstone as universal automation. Provide physical transport/control networks while preserving familiar local switches, containers and machine states. |

## 9. Health, hunger, hydration, temperature, damage, death, and rest

Minecraft's survival model is intentionally abstract: health, food level, saturation, exhaustion and a set of
damage sources. Deep Hearth already has a more physical survival model, but it lacks the general damage/combat
and rest shell that makes survival feel complete.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Health/vitality | Health points | Normalized `Vitality` | `PARITY` | Keep vitality as canonical health-like state. |
| Hunger | Food + saturation + exhaustion | Metabolic energy reserve with exertion costs | `DIFFERENT+` | Better causal model. HUD should still give an immediately readable food/energy condition. |
| Hydration | Not modeled in vanilla | Explicit hydration reserve and work loss | `PARITY+` | Keep. |
| Nutrition breadth | Minimal vanilla food distinctions | Nutrition categories/reserves | `PARITY+` | Keep only where consequences remain legible. |
| Thermal comfort | Mostly biome/status effects, not a body warmth reserve | Explicit thermal-comfort reserve and local heat response | `PARITY+` | Keep and connect to weather, shelter, clothing and environmental heat. |
| Starvation damage | Food depletion can damage | Explicit starvation vitality loss | `PARITY+` | Keep. |
| Dehydration damage | Absent | Explicit | `PARITY+` | Keep. |
| Drowning | Air meter/damage | Absent | `GAP-P1` | Add when spatial fluids exist. |
| Fire/burning | Fire ticks and damage | Thermal energy exists but player burning absent | `GAP-P1` | Add heat exposure/burn damage as physical environmental consequence. |
| Fall damage | Landing damage | Impact-speed-dependent vitality loss is accrued by authoritative 20 Hz landing and settled by survival; exact impact and save/load persistence are tested | `PARITY+` narrow | Add protection and other injury causes within the existing survival boundary. |
| Suffocation | Collision with solid blocks damages | Absent | `GAP-P1` | Add body-space occupancy safety and escape/recovery. |
| Poison/status effects | Timed effects modify attributes/health | No general status-effect owner | `GAP-P2` | Add domain-specific conditions when ecology/toxicity needs them; avoid generic effect soup if typed physiology can own the cause. |
| Natural regeneration | Health regenerates under food conditions | Diet-supported fractional vitality recovery requires sufficient energy, hydration and thermal comfort; it cannot offset simultaneous damage | `PARITY+` basic recovery | Add richer injury treatment and rest when those causes are modeled. |
| Death | Player dies and can respawn, inventory handling depends on rules | Fatal survival cancels/suspends work, clears pending attacks, and a validated respawn places the actor at a safe anchor or fallback while relocating conserved carried material and equipment into recoverable world custody | `PARITY` core | Expose death/respawn and recovery through the future interactive adapter; preserve exact custody. |
| Sleep | Bed sets spawn and skips/advances night under rules | Absent | `GAP-P1` | Add rest as recovery and time-management after world clock/shelter exist. Do not require instant night skip if it breaks environmental/production causality. |

## 10. Entities, creatures, combat, projectiles, and AI

Minecraft's sandbox is populated by entities with continuous transforms and AABBs. Deep Hearth currently has
domain records for equipment/stores and a player logistics record, but no generic spatial entity runtime.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Entity identity | Runtime entity IDs/UUIDs | Typed IDs per domain, no general entity | `DIFFERENT+` | Keep domain identity. Add a spatial actor/entity owner only for things with shared transform/lifecycle semantics. |
| Continuous transform | Position/rotation/velocity | Player body has persistent fixed-point 3D position, horizontal/vertical velocity and stance; residents still use bounded discrete patrol cells | `PARTIAL` | Reuse checked spatial vocabulary for future freely moving creatures, projectiles and vehicles. |
| Entity collision | AABB/block and selected entity interactions | Generated player-body collision checks full-cube terrain, built structures and temple castes; opening scouts avoid occupied route cells, but no general multi-actor broadphase or partial shapes exist | `PARTIAL` | Add shared actor spatial indexing and shape-aware collision without replacing existing body authority. |
| Item entity | Dropped stack in world | Absent | `GAP-P0` | First generic entity-like custody case. |
| Passive animals | Spawn, wander, flee, breed | Absent | `GAP-P2` | Ecology should eventually own populations/reproduction. Basic wildlife is needed before the world feels like a survival sandbox. |
| Hostile mobs | Spawn/AI/attack | Finite kobolds forage, steal, guard, sound alarms and inflict limited nonlethal contact injury when equipped; no general spawning or pursuing mob system | `PARTIAL` | Complete one coherent physical threat family before adding broad creature rosters. |
| Melee attack | Reach, cooldown/damage/knockback | Fixed-point target rays, prepared and ordinary primitive strikes, control-tick cooldown, stamina, wear and resident balance staggering; no lethal player damage or full knockback | `PARTIAL` | Extend physical injury and defense without introducing a parallel action clock. |
| Armor | Damage mitigation equipment | Equipment exists, protection capability absent | `GAP-P2` | Model material/protection/coverage rather than armor points only. |
| Shield/block | Contextual defense | Absent | `GAP-P2` | Add when combat merits it. |
| Projectiles | Arrow-like entities with flight/collision | Absent | `GAP-P2` | Fixed-point ballistic projectile owner can reuse kinematics/collision. |
| Pathfinding | A* over loaded world navigation types | A bounded explicit traversal-edge graph supports opening resident routing, but no general pathfinder over generated collision terrain exists | `GAP-P1` | Derive navigation from voxel collision and movement capabilities rather than hand-authoring broad world access. |
| Spawning | Local conditions + caps | No ecology/entities | `GAP-P2` | Prefer ecology/population causes over arbitrary caps where feasible, while still bounding active entity cost. |
| Despawn | Rules reduce far mob count | No entities | `DIFFERENT+` opportunity | Persistent ecology can aggregate far populations instead of deleting creatures solely for performance. |
| Riding/vehicles | Entity passengers, boats, carts, mounts | Absent | `GAP-P2` | Later logistics can reuse transform/attachment primitives. |

## 11. Fluids, fire, heat, light, weather, and environment

Minecraft spatially simulates water and lava as block-derived fluid states with scheduled flow. It is not volume
conserving in the way Deep Hearth intends. Deep Hearth has finite fluid stores and much stronger energy accounting,
but no world-space fluid or environment field.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Water occupies world cells | Fluid state at blocks | Finite fluid stores only | `GAP-P1` | Add voxel/world fluid occupancy distinct from container stores. |
| Flow | Scheduled local propagation | No world flow | `GAP-P1` | Flow finite volume through cells/porous media/channels with deterministic scheduling. |
| Source blocks | Water can regenerate under rules | Finite non-refilling water reserve | `DIFFERENT+` | Do not copy infinite source creation. Recharge must come from hydrology. |
| Fluid level | Local flow amount maps to visual height | Store volume only | `GAP-P1` | Spatial fluid cells need bounded fill/volume state and surface height. |
| Waterlogging | Blocks can coexist with fluid | Solid block cells exist, but no spatial fluid occupancy or block waterlogging state | `GAP-P1` | Model pore/contained fluid or explicit waterlogged state for compatible geometry. |
| Buoyancy/current | Entity-fluid interaction | Absent | `GAP-P1` | Couple fluid density/velocity to body movement. |
| Lava | Flowing hazardous fluid, block reactions | General molten materials exist in foundry, no world lava | `GAP-P2` | World molten material can reuse thermal/material physics. No need for Minecraft's special source semantics. |
| Combustion | Fire/campfires/furnaces consume fuels with simplified rules | Exact fuel matter to thermal energy and terminal mass accounting for campfire | `PARITY+` model | Preserve matter/energy accounting. Add world ignition, flame exposure and visible fire. |
| Fire spread | Random/scheduled ignition of flammables | Absent | `GAP-P1` | Add material ignition/combustibility when environment owner exists. |
| Smoke | Particles/campfires; little atmospheric simulation | Absent | `GAP-P2` | Ventilation/air quality can eventually make smoke causal rather than visual only. |
| Block light | 0-15 propagated light | Local finite fueled light and obstruction affect sight and resident deterrence; no neighbor-propagated block lighting | `PARTIAL` | Extend the authoritative 0..15 light assessment into propagation for caves and interiors. |
| Sky light | Propagated sky exposure | Generated direct skylight uses calendar day phase, opaque-column obstruction and living seasonal canopy shade; indirect propagation is absent | `PARTIAL` | Add bounded indirect sky propagation while retaining exact direct occlusion. |
| Dynamic visual light | Limited vanilla behavior | Shader budget supports dynamic lights but no backend | `GAP-P2` | Visual lights augment, not replace, gameplay visibility/light truth. |
| Day/night | 24,000-tick cycle | Calendar phases change generated skylight, night vision, resident scavenging and authored outdoor temperature | `PARITY` core | Carry current light/weather and event cues into the rendering adapter. |
| Rain/thunder | Dimension weather state affects world | Seeded regional wind/temperature fronts drive survival exposure, natural spring exchange, forage scent and scout hydration; rain/thunder and general wetness absent | `PARTIAL` weather | Add finite precipitation, wetness and their physical consequences rather than visual-only effects. |
| Biome climate | Temperature/precipitation/environment parameters | Intended, not implemented | `GAP-P1` | Generate climate fields that actually feed survival/ecology/hydrology. |
| Seasons | Vanilla lacks ordinary seasonal cycle | Four authored seasons change outdoor temperatures, deciduous shade and perennial crop opportunities | `PARITY+` | Extend seasonal effects only where they yield meaningful physical decisions. |

## 12. World generation, biomes, geology, structures, and discovery

Minecraft deterministically derives terrain, biomes, caves, aquifers, ores, structures and decorations from the
seed plus world settings/data packs. Deep Hearth has an explicit seed and strong geological information models,
and deterministic generated 16x16 terrain chunks, habitat-driven trees, rooted food, finite springs,
seeded ores and temples. The maintained six-edge opening remains a separate bounded gameplay sample.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| World seed | Deterministic world input | Explicit `WorldGenerationSeed` | `PARITY` | Keep explicit seed. |
| Procedural terrain | Density field resolves solid/air terrain | Seeded chunk columns and palette-compressed sections resolve authoritative soil/stone/air height terrain; broad landforms and caves remain limited | `PARTIAL` | Expand coherent regional geology and relief without inventing a second world geometry owner. |
| Height variation | Mountains/valleys/continents etc. | Seed-derived terrain height changes across generated columns, without regional mountains, watersheds or large landforms | `PARTIAL` | Extend relief with regional-scale terrain and causal drainage. |
| Caves | Carvers/density create underground space | None | `GAP-P1` | Add caves when underground mining becomes world-space rather than abstract deposit work. |
| Biomes | Climate sampling maps positions to biome definitions | Seed-derived damp grove, mixed woodland and dry scrub habitat affects vegetation, springs and local temperature; finite soil horizons follow relief and habitat; bounded soil-connected water and humus uptake; no distributed moisture or nutrient field | `PARTIAL` | Build a coherent regional ecoregion projection from shared geology and climate. |
| Surface rules | Terrain material varies by context | Physical excavatable soil horizons follow relief and habitat, preserving exposed rock, ore and ruins | `PARTIAL` | Extend the soil model with causal weathering, transport, moisture and nutrients. |
| Aquifers | Worldgen water tables/flooded caves | Finite springs exchange conserved standing, pore and root-zone water; soil-mass-weighted paths attenuate moisture; additional fruiting and daily woodland growth compete for real water; no aquifer network, distributed flow or external recharge | `PARTIAL` | Hydrology should own actual water tables, recharge and spatial flow. |
| Ore placement | Seeded geological/worldgen placement | Hidden geology/deposits can be generated in controlled paths | `DIFFERENT+` | Keep geology as causal owner and extend it regionally into terrain chunks. Avoid independent scatter-noise ore blobs where geological structure can explain them. |
| Structures | Villages, camps, dungeons, etc. | Seeded temple districts and persistent guarded corridor features exist, alongside player-built structural elements; no general settlement generation | `PARTIAL` | Integrate other material-backed generated settlements only when ordinary discovery and interaction justify them. |
| Vegetation features | Trees/patches placed by feature passes | Standard stone chunks may generate a seed-positioned tree only on physical soil with a clear two-cell trunk; growth integrates species, seasons, habitat, remaining root-floor soil, monthly sampled crown light competition and funded daily spring uptake and monthly mineral release from finite humus; excavation, transplant and uptake history preserve exact wood; living mycelia digest natural and dropped timber into biomass and recoverable organic humus through connected soil; monthly spring-dependent hydric stress constrains biomass and recruitment, and root-loss, drought and age mortality transfer exact timber into deadwood, and annual adults recruit inherited-species juveniles in compatible clear soil with explicit external biomass input, including successive generations on vacated origins; all receipts distinguish birth identity | `PARTIAL` | Extend seed transport, dynamic soil, continuous canopy optics and full vegetation geometry; adze-based timed chopping exists, and existing juveniles can be locally transplanted through a bounded capability. |
| Feature placement pipeline | What, where, biome ownership separated | No general generator | `PARITY+` opportunity | Preserve separation among generator definition, placement rule and regional/ecological eligibility. |
| Chunk generation stages | Progressive chunk statuses allow partial work | None | `GAP-P0` | Use staged generation so terrain can stream before every expensive ecology/geology detail is complete. |
| Discovery | Player sees/loads world by travel | Generated local world supports continuous movement, bounded line-of-sight observations, windborne forage scent and field prospecting; no renderer/streamed open-ended exploration | `PARTIAL` | Make loaded/rendered local terrain the primary discovery interface; preserve acquired geological evidence. |
| Spawn selection | Safe-ish valid world spawn | Caller supplies opening spawn | `GAP-P1` | Generate/select a valid spawn from terrain, water/food opportunity and collision safety without guaranteeing a scripted resource checklist. |

### Better-than-Minecraft generation target

Deep Hearth has a reason to differ from Minecraft most strongly in generation semantics. Minecraft's terrain,
biomes, ore features, aquifers and ecology are related enough to make a compelling world, but many systems are
still independent generators. Deep Hearth's design can derive more of the world from shared regional causes:

`tectonic/geological province -> lithology + relief -> drainage + soil -> climate exposure -> ecology -> local resources`

That gives prospecting, water, agriculture, erosion, structures and industry a common explanation. The requirement
is not to simulate Earth for its own sake. Each added field must change a player decision and have a bounded
generation/runtime cost.

## 13. Structures, gravity, terrain support, redstone-like reactions, and automation

Minecraft is a construction sandbox but most blocks ignore structural load. Deep Hearth already has a much
stronger structural owner. The parity challenge is to make that depth compatible with rapid block building.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Stack blocks freely | Most solid blocks can be placed without support analysis | Secondary use places timed 3.25 kg timber posts/framing and one supported 6.5 kg board cover panel; other shapes/materials remain unplaced | `GAP-P0` shell | Extend this familiar gesture across simple authored shapes while structural simulation rejects/settles impossible builds instead of turning placement into engineering UI. |
| Gravity blocks | Sand/gravel-like blocks fall | Solid terrain blocks and separate structural load physics exist, but unsupported terrain blocks do not fall | `GAP-P1` | Loose materials should fall or fail based on material/cohesion/support, not a hardcoded tiny list. |
| Structural failure | Most Minecraft blocks never fail by load | Support/load/failure physics | `PARITY+` | This is a major differentiator. Keep failure readable and recoverable. |
| Terrain support | Terrain implicitly supports blocks | Terrain support absent | `GAP-P0` | World terrain must contribute structural support before structures can integrate with actual ground. |
| Joints/panels | Block adjacency usually implies connection | One solid supported cover-panel geometry exists; general joints/panel families are absent | `GAP-P1` | Add explicit connection semantics where material/geometry needs them; ordinary masonry/block contact can use simple defaults. |
| Deconstruction | Break block and get drops | Primary break dismantles one isolated local grounded member through timed work and recovers its exact embodied matter; dependents, cascading demolition, and salvage loss remain absent | `GAP-P1` shell | Extend the familiar break/recovery gesture across supported assemblies with explicit salvage/yield consequences rather than instant deletion. |
| Redstone signal | 0-15 neighbour-propagated signal network | No generic control network | `OUT-OF-SCOPE` exact mechanic | Physical electrical/mechanical/control networks replace redstone. |
| Switches/buttons | Immediate local player control | No direct block controls | `GAP-P1` | Basic switches/valves/levers are still familiar world interactions and should exist even though network physics differ. |
| Pistons | Blocks move block states | No terrain mutation machinery | `GAP-P2` | Later actuators can move supported world blocks/assemblies through canonical world transactions. |
| Hoppers | Item transfer automation | No general logistics network | `GAP-P2` | Conveyors/chutes/workers/containers can provide the same automation category with explicit transport cost. |

## 14. Persistence, saves, chunk storage, networking, and data-driven content

Deep Hearth's trusted-state semantics are stronger than Minecraft's general save admission, but there is no
actual save-file/chunk storage adapter or streaming persistence yet.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Save world state | Chunk/level data persisted to disk | `SaveEnvelope` serializes current `AppState`; bytes/storage adapter absent | `GAP-P0` product shell | Add durable file adapter with atomic replace/recovery policy. |
| Chunk-local persistence | Region/chunk storage supports world streaming | Whole small state model | `GAP-P0` | World owner needs chunk-granular persistence and dirty tracking. Do not serialize an enormous world as one monolith. |
| Trusted load | Minecraft validates through codecs and runtime assumptions | Exact schema, derived-index rebuild, whole-state validation before promotion | `PARITY+` | Preserve strict admission for every chunk/owner attachment. |
| Compatibility | Minecraft migrates old world data | Current-schema only by policy | `DIFFERENT+` | Solo development explicitly does not need backward compatibility now. Keep migrations absent until there is an active supported save contract. |
| Autosave | Periodic/background saving | Byte-storage adapter absent | `GAP-P1` | Add snapshot/copy boundary so IO never observes half-mutated owner state. |
| Crash recovery | Region/save semantics limit damage | Absent adapter | `GAP-P1` | Durable writer should preserve last known-good world/chunk data. |
| Multiplayer protocol | Client/server packets | Absent | `GAP-P2` | Singleplayer parity does not require networking. Keep command/read boundaries serializable enough to add it later. |
| Data packs | Many definitions/data-driven registries | Rust-authored validated registries | `DIFFERENT+` | Internal typed authoring is acceptable now. External data/mod loading can follow when content iteration needs it. |
| Resource packs | External assets/models/textures | Authored Rust/assets shader setup | `GAP-P2` ecosystem | Not required for core gameplay parity, but renderer assets should remain decoupled from simulation identity. |
| Commands/creative tooling | Rich command system and creative mode | Test fixtures and direct APIs | `GAP-P2` | Add explicit developer/world-edit tooling when runtime world exists; never expose test-only mutation as player authority. |

## 15. HUD, menus, feedback, audio, particles, and accessibility

The core can be physically correct and still fail parity if the player cannot read or manipulate it. Minecraft's
immediacy comes from constant low-latency feedback: crosshair, hotbar, hand animation, block cracks, sounds,
particles, damage flashes, hunger/health, item tooltips and menus.

| Granular mechanic | Minecraft | Deep Hearth now | Verdict | Required Deep Hearth position |
| --- | --- | --- | --- | --- |
| Crosshair | Persistent target reference | Absent | `GAP-P0` | First-person adapter. |
| Held item view | Active hotbar item rendered/animated | Absent | `GAP-P0` | Show active tool/item and action feedback. |
| Hotbar HUD | Quick selection + counts/durability | Absent | `GAP-P0` | Projection over carried custody/equipment. |
| Health/food HUD | Immediate reserve status | Read-side survival assessments only | `GAP-P1` | Present vitality, hydration, energy and thermal warnings without exposing raw bookkeeping by default. |
| Block info | Player learns target via visuals/tooltips/debug | Definitions exist but no world target UI | `GAP-P1` | Target tooltip/handbook link should identify material/form/block and meaningful state. |
| Inventory screen | Familiar grid/menu | Absent | `GAP-P0` | Required by familiar interaction shell. |
| Crafting UI | Grid/result/recipe book | Absent | `GAP-P0` first craft path | Compose canonical crafting. |
| Container UI | Chest/station screens | Absent | `GAP-P0` | Compose storage/machine owner operations. |
| Action progress | Breaking/use animations | Timed work records | `GAP-P1` | Project progress from canonical schedule. |
| Sounds | Footsteps, block break/place, tools, mobs, UI | Engine audio absent | `GAP-P1` | Add material/state-driven sound events at adapter boundary. |
| Particles | Break debris, smoke, hit, weather, etc. | Absent | `GAP-P1` | Derived visual feedback, never simulation authority. |
| Damage feedback | Screen/animation/sound | No general damage UX | `GAP-P1` | Required when damage exists. |
| Settings/keybinds | Rebindable controls, sensitivity, video/audio settings | Absent | `GAP-P1` product shell | Adapter owns controls/settings. |
| Accessibility | Subtitles, UI scales and other options | Absent | `GAP-P2` | Plan early enough that feedback is semantic, not hardwired only to color/sound. |

## 16. First-day loop and content-category parity

Mechanical parity does not require Deep Hearth to reproduce Minecraft's exact blocks, mobs or dimensions. It does
require enough content to exercise the substrate through the same recognizable first-day loop.

| Player need | Minecraft example | Deep Hearth target | Verdict now |
| --- | --- | --- | --- |
| Orient | Look around generated terrain | Camera + visible terrain + local resource clues | `GAP-P0` |
| Move | Walk/sprint/jump across blocks | Continuous movement with encumbrance/exertion | `GAP-P0` |
| Acquire wood/stone | Break logs/stone, collect drops | Empty-hand gathering of local loose roots plus pointed terrain excavation and conserved pickup | `GAP-P0` world-source/adapter breadth; core verbs exist |
| Make basic tools | Inventory/crafting table recipes | Familiar recipe action over exact material transformations | `GAP-P0` shell, crafting owner exists |
| Carry items | Hotbar/inventory stacks | Hotbar/stacks projected over exact mass custody | `GAP-P0` shell |
| Store items | Chest | Material-backed container with slot-like UI and mass/storage constraints | `GAP-P0` shell, storage owner exists |
| Eat | Hold/use food | Contextual selected-food use with human-scale serving | `PARITY+` core verb; adapter absent |
| Drink | Vanilla has no hydration requirement | Empty-hand use of one local finite drink source | `PARITY+` core verb; adapter absent |
| Survive night/environment | Light, shelter-ish construction, hostile mobs | Darkness, weather/thermal exposure, shelter, fire, basic threat | `GAP-P1` |
| Place shelter blocks | Right-click blocks into world | Contextual log framing plus material-backed grounded and supported panels with structural and exposure consequences | `PARITY` shell; broader placement/shapes remain `GAP-P1` |
| Use fire | Furnace/campfire/torches | Exact fuel/heat plus cooking/light/warmth | `PARITY+` heat core, `GAP-P1` world effects |
| Save and return | World persists | Validated persisted world chunks and player | `GAP-P0` file/world adapter |
| Explore farther | Stream new chunks/biomes/resources | Deterministic terrain/climate/geology/ecology streaming | `GAP-P0` |

The initial parity milestone is complete only when a fresh player can spawn into generated terrain with empty
carried custody, look around, walk and jump freely, break a visible material, see/pick up the resulting matter,
select it or a tool in a hotbar, craft through a familiar inventory surface, place a basic block or structure,
use food/water/fire/storage, survive ordinary darkness/environmental pressure, save, reload, and continue. Every
action must flow through the same production owners used by deeper simulation rather than through a temporary
Minecraft-like facade.

## 17. Deliberate non-parity

Some Minecraft mechanics should not be copied because Deep Hearth already has a stronger causal replacement.
These differences are acceptable only after the familiar action category remains available.

| Minecraft mechanic | Deep Hearth replacement | Reason |
| --- | --- | --- |
| Count-only inventory with no weight | Exact mass/volume-compatible custody plus familiar stack/slot projection | Transport and storage become physical progression rather than arbitrary slot pressure. |
| Universal infinite water-source behavior | Finite hydrology, storage, recharge and transport | Water infrastructure and geography remain meaningful. |
| Most blocks ignore structural support | Material/support/load/failure model | Construction creates engineering decisions and recoverable failure. |
| Tool tiers and per-block hardcoded harvest rules | Material hardness plus equipment capability/condition | One physical vocabulary scales from stone tools to industrial machines. |
| Furnace recipe abstraction | Explicit heat, phase, energy, equipment and process owners | Thermal progression has real scale, loss and material consequences. |
| Generic XP/enchantment capability ladder | Knowledge, materials, maintenance, instruments, infrastructure and technology | Capability comes from physical causes rather than a generic currency/magic modifier layer. |
| Redstone as the universal automation substrate | Mechanical, electrical, fluid, logistics and control networks | Automation should inherit physical transport, power, maintenance and failure costs. |
| Item despawn as cleanup | Conserved matter or explicit environmental sink/decay | Performance cleanup must not silently violate the material model. |
| Remote chunks largely stop simulating | Deterministic activity levels and coarse continuation where beneficial | Persistent settlements/industry should not depend on camera proximity, while detailed local simulation still needs bounded cost. |

## 18. Implementation order implied by the audit

This is a dependency order, not a promise that every row becomes a separate subsystem.

### P0: block-world substrate

1. Refactor time so one authoritative fixed game tick is suitable for responsive movement and calendar scale is
   independent.
2. Add compact block definitions/states, chunk columns, 16-cubed sections, palette-compressed cells, sparse
   physical sidecars, dirty/activity summaries, and chunk-granular persistence boundaries.
3. Add deterministic seeded terrain generation and streaming sufficient for ordinary walking-world continuity.
4. Add continuous fixed-point player transform, gravity, swept collision, jump, crouch, sprint, step-up and
   terrain contact.
5. Add camera raycast, reach, primary break, secondary place/use, and rendered/spatial world-drop presentation over the existing conserved projection and pickup path.
6. Add adapter hotbar/inventory/container/crafting rendering and input bindings over the implemented projections and actions.
7. Add section meshing, camera visibility, block model/shape rendering, indexed texture integration, block/sky light
   and a graphics adapter sufficient to inspect the actual world through a day/night cycle.
8. Add save-file/chunk storage adapter and reload proof for the generated world/player state.

### P1: recognizable survival sandbox

1. Basic weather plus environmental thermal effects beyond the implemented overhead-cover exposure reduction.
2. Spatial finite water and player swimming/drowning.
3. General damage beyond current fall impact: protection/armor, fire/suffocation, death/corpse/respawn/recovery.
4. One coherent wildlife/threat slice with entity transforms, pathfinding, melee and drops.
5. Fire as world light/heat/ignition plus existing exact fuel accounting.
6. Terrain support, dependent/cascading deconstruction with salvage consequences, partial block shapes and common world controls.
7. Audio, particles, action progress and readable HUD feedback.

### P2: sandbox breadth after the first-day shell

Agriculture/ecology, richer mobs, ranged combat, vehicles, generated structures, advanced block mechanisms,
transport automation, multiplayer/networking, external data/resource packs and broader accessibility/tooling can
then expand the sandbox without delaying the foundation again.

## 19. Acceptance questions for every future foundational mechanic

Before declaring a Minecraft-adjacent mechanic complete, answer all of these:

1. What familiar player verb does Minecraft expose here?
2. Can a new Deep Hearth player perform that verb without learning internal owner terminology?
3. What state is authoritative in Deep Hearth, and is there exactly one owner?
4. If Deep Hearth differs, what concrete player or engineering benefit justifies the difference?
5. Does the difference preserve ordinary responsiveness and recognizability?
6. Can the player observe the state needed to make the decision?
7. Can the player recover from an ordinary mistake?
8. Does persistence preserve every future-affecting fact?
9. Is derived rendering/UI/cache state rebuildable rather than duplicated authority?
10. Is the common case compact enough for millions of world cells or many entities?
11. Does the mechanic reuse material, energy, fluid, labor, information, support and capacity owners rather than
    adding a parallel simplified simulation?
12. Has real gameplay, not only an owner unit test, demonstrated the familiar loop?

If the answer to question 2 is no, deeper simulation is not a substitute. If the answer to question 4 is no,
prefer the familiar convention until a measured or experiential reason to diverge exists.

## 20. Vanilla system-family breadth decisions

The earlier sections cover the substrate. This table closes the remaining obvious Minecraft system families so
that omission is an explicit decision rather than an accidental one. `GAP-P2` here means "later recognizable
sandbox breadth," not "copy Minecraft's exact content."

| Minecraft system family | Deep Hearth position | Priority / decision |
| --- | --- | --- |
| Trees as block structures | Tree trunks block movement and vision; primary break with a selected carried stone/copper adze now starts timed chopping, with survival exertion, durable save/load work, and exact conserved log parcels upon completion. Chopping condition wear is applied for completed or interrupted work; a tool too worn to finish is rejected. Compact tree records are not separate block logs | `PARTIAL; GAP-P1` |
| Leaf decay | Foliage persistence should follow plant structure/health rather than a special leaf-distance counter if ecology can own it | `GAP-P2` |
| Sapling growth | Generated juvenile trees gain biomass in four age/size stages of 4, 18, 40 and 22 kg per biological year, with a 1,600 kg cap; species and seeded site potential scale biological time; transplanting existing juveniles preserves accumulated growth and changes future site rate; no seed planting, dynamic water/nutrient response or self-seeding yet | `PARTIAL; GAP-P2` |
| Crop farming | Required eventually because agriculture is a core settlement economy | `GAP-P2` |
| Farmland hydration | Replace binary nearby-water rule with soil moisture/hydrology when available, while retaining readable irrigation behavior | `DIFFERENT+` |
| Bonemeal-style growth boost | No need for magical instant growth; fertilizers should act through nutrients/growth rate | `OUT-OF-SCOPE` exact mechanic |
| Animal breeding | Required eventually through ecology/domestication rather than item-triggered heart mode alone | `GAP-P2` |
| Hunting | Required as a wilderness food/material option once wildlife/combat exists | `GAP-P2` |
| Fishing | Useful wilderness food/resource verb; implement with actual water/ecology when justified | `GAP-P2` |
| Villages | Settlements/workers are central to later progression but should use the same economy/logistics owners as the player | `GAP-P2` |
| Villager trading | Trade is intended later; prices/availability should arise from settlement economy rather than a disconnected trade table | `GAP-P2` |
| Wandering trader | Not mechanically required | `OUT-OF-SCOPE` |
| Beds | Rest, spawn/recovery and shelter interaction are important | `GAP-P1` |
| Spawn point | Need a persistent safe player return/respawn location once death loop exists | `GAP-P1` |
| Sleeping through night | Rest may advance time, but skipped intervals must preserve production/environment semantics | `DIFFERENT+` |
| Torches | A basic portable/placeable light source is required | `GAP-P1` |
| Lanterns | Later durable lighting content, not a distinct substrate | `GAP-P2` |
| Doors/trapdoors | Common partial blocks and contextual open/close state are useful parity tests | `GAP-P1` |
| Fences/walls | Common connected collision/model state is a useful block-shape parity test | `GAP-P2` |
| Slabs/stairs | Common partial geometry/orientation is a required block-shape capability even if content arrives after cubes | `GAP-P1` capability |
| Signs/books | Useful communication/UI objects but not foundational for solo survival | `GAP-P2` |
| Chests/barrels | Basic storage UI is required; physical storage definitions already provide deeper constraints | `GAP-P0` shell |
| Furnaces/smokers/blast furnaces | Simple player-facing thermal stations should compose the existing thermal/energy owners | `PARITY+` owner, shell incomplete |
| Brewing/potions | Chemistry/medicine can provide later equivalents; no need to clone potion recipes | `OUT-OF-SCOPE` exact system |
| Enchanting | Replaced by material/tool/knowledge/maintenance progression | `OUT-OF-SCOPE` |
| Experience orbs/levels | No generic XP currency required | `OUT-OF-SCOPE` |
| Advancements/achievements | Useful guidance/recording layer, not simulation authority | `GAP-P2` product feature |
| Recipe unlocks | Handbook discovery may reveal authored processes, but physical capability must not depend on an abstract unlock | `DIFFERENT+` |
| Boats | Useful once world water transport exists | `GAP-P2` |
| Minecarts/rails | Later transport/logistics technology can provide equivalent routed vehicles | `GAP-P2` |
| Horses/mounts | Later domestication/transport | `GAP-P2` |
| Elytra flight | Not needed for baseline or intended progression | `OUT-OF-SCOPE` |
| Portals | Not required for a single persistent-world progression | `OUT-OF-SCOPE` unless future world design adds a physical reason |
| Nether/End dimensions | Not required for mechanical parity; Deep Hearth can remain one physically coherent world | `OUT-OF-SCOPE` |
| Explosions/TNT | General impulse, fragmentation, terrain damage and structural failure are useful later | `GAP-P2` |
| Falling sand/gravel | General loose-material/support behavior should supersede hardcoded falling-block classes | `DIFFERENT+`, capability `GAP-P1` |
| Snow layers/freezing | Climate-driven phase/deposition can eventually produce analogous terrain changes | `GAP-P2` |
| Fire blocks | World ignition/spread required with material flammability | `GAP-P1` |
| Lava-water reactions | Material/thermal phase interactions can provide later physical equivalents | `GAP-P2` |
| Redstone dust | Do not clone as universal logic wire | `OUT-OF-SCOPE` exact system |
| Levers/buttons/pressure plates | Familiar local controls and sensors remain useful even with physical networks | `GAP-P1` |
| Pistons | Later actuator capability over world blocks/assemblies | `GAP-P2` |
| Hoppers/droppers/dispensers | Later transport/control equipment should provide equivalent automation categories | `GAP-P2` |
| Note blocks/jukeboxes | Decorative/audio content, not foundational | `OUT-OF-SCOPE` for parity gate |
| Maps/compasses | Navigation tools become valuable once world exploration exists | `GAP-P2` |
| Coordinates/debug screen | Developer/debug projection is useful but should not be the ordinary navigation mechanic | `GAP-P2` tooling |
| Creative mode | Valuable world-building/debug adapter, not survival authority | `GAP-P2` tooling |
| Spectator mode | Useful debug/inspection mode later | `GAP-P2` tooling |
| Difficulty modes | Challenge presets may tune authored pressure, but owner physics should remain coherent | `GAP-P2` product feature |
| Gamerules | Add only when a real customization need appears; avoid a bag of invariant-breaking toggles | `OUT-OF-SCOPE` as a blanket system |
| Commands | Developer/admin command surface can be layered over canonical operations | `GAP-P2` tooling |
| Data/resource packs | External content extensibility is later ecosystem work | `GAP-P2` |
| Multiplayer | Not required for first singleplayer parity; architecture should not preclude it | `GAP-P2` |
| Realms/server hosting | Product/service scope, not simulation parity | `OUT-OF-SCOPE` |
| Scoreboards/teams | Multiplayer/minigame infrastructure, not core survival | `OUT-OF-SCOPE` |
| Boss fights | Content breadth after combat/entity substrate | `OUT-OF-SCOPE` for parity gate |
| Raids | Settlement/combat content, not substrate | `OUT-OF-SCOPE` for parity gate |
| Beacons | Abstract area buffs do not map cleanly to the physical design | `OUT-OF-SCOPE` |
| Ender storage | Nonlocal magical storage conflicts with physical logistics unless future fiction explicitly justifies it | `OUT-OF-SCOPE` |
| Shulker-like portable nested storage | Portable containers can exist, but mass/volume must remain conserved and nested custody explicit | `DIFFERENT+`, later |
| Keep-inventory rule | Death recovery policy may be configurable, but default custody should remain physically explainable | `GAP-P2` policy |
| Mob griefing toggle | Environmental/entity damage should use coherent ownership; debug/custom policy can follow later | `GAP-P2` policy |

## Reference implementation sources

The external comparison was checked against these current Java Edition references:

- [Minecraft Java Edition 26.3 release notes](https://feedback.minecraft.net/hc/en-us/articles/48913133328013-Minecraft-Java-Edition-26-3)
- [How Java Minecraft Works](https://minecraftdocs.dev/), verified by that reference against Java Edition 26.3
- [Server tick](https://minecraftdocs.dev/systems/server/server-tick)
- [Chunk anatomy](https://minecraftdocs.dev/systems/world/chunk-anatomy)
- [Blocks](https://minecraftdocs.dev/systems/blocks/)
- [Scheduled ticks](https://minecraftdocs.dev/systems/world/scheduled-ticks)
- [Fluids](https://minecraftdocs.dev/systems/world/fluids)
- [Movement and collision](https://minecraftdocs.dev/systems/entities/movement-and-collision)
- [Items and inventories](https://minecraftdocs.dev/systems/items/)
- [Items and stacks](https://minecraftdocs.dev/systems/items/items-and-stacks)
- [Containers and menus](https://minecraftdocs.dev/systems/items/containers-and-menus)
- [Section meshing](https://minecraftdocs.dev/systems/rendering/section-meshing)
- [Lighting](https://minecraftdocs.dev/systems/world/lighting)
- [World generation](https://minecraftdocs.dev/systems/worldgen/)
- [Density functions](https://minecraftdocs.dev/systems/worldgen/density-functions)
- [Features and placement](https://minecraftdocs.dev/systems/worldgen/features-and-placement)

These references describe Minecraft; they do not own Deep Hearth behavior. Refresh external details when a future
decision depends on them.
