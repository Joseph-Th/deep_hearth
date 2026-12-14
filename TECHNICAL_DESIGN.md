# Technical Design

**Role:** Implemented subsystem and physical-contract authority.

Use [`README.md`](README.md) for routing,
[`ARCHITECTURE.md`](ARCHITECTURE.md) for cross-cutting engineering rules, and [`STATUS.md`](STATUS.md) for
runtime scope. Source and adjacent tests own concrete edge cases and typed errors.

Read only the section for the subsystem being changed.

## Contract map

| Change concerns | Read |
| --- | --- |
| Time, save versions, runtime state owners | Global runtime facts; Runtime owners |
| Units, checked arithmetic, conservation | Physical quantities |
| Materials, inventory, geology, knowledge, mining | Materials, inventory, and geology |
| Jobs, crafting, ore processing, thermal work | Production and processing |
| Equipment, labor, survival, energy, fluids | Equipment, labor, survival, energy, and fluids |
| Structural support, loads, failure | Structures |
| Coordinates, textures, shaders, renderer boundary | Spatial and presentation boundaries |
| Trusted-load graph validation | Trusted load |
| Cross-owner custody, reservations, and continuation | Cross-owner edge atlas |
| Definitions, reads, planning, and command surface by subsystem | Subsystem control index |

## System control model

Implemented systems exchange a small set of authoritative flows:

| Flow | Contract |
| --- | --- |
| Matter | Moves through explicit custody; creation/destruction requires an authored physical source/sink. |
| Fluid | Finite stores own volume; withdrawal/consumption, same-voxel manual decant, immediate one-voxel downward gravity feed, and carried-jar terrace pours and scoops from natural springs are explicit. Player-tended transfers refuse exclusive work and a prepared melee stance at admission, and bind both work and combat revisions through commit. Generic transport is absent. |
| Energy | Finite stores and work records own stored/reserved energy; losses are explicit sinks. Player-tended combustion, energy-store assembly, upgrades, and disassembly reject both exclusive work and a prepared melee weapon, with combat-revision-bound commit; headless owner execution remains available. Combustion fuel obeys the shared hand-safe temperature limit; commodity selection skips hot cohorts, while an exact selected stack rejects them. |
| Labor | `PlayerWorkState` owns exclusive timed attention; survival supplies physiological work budget. Each durable hold increments the work revision at admission and release; trusted load requires odd revisions for active holds and even revisions for idle attention. Active tree felling requires a carried adze throughout the interval, not merely one located at the player's voxel. Admission, completion, and trusted load share the same reach bound: a cardinally adjacent column, at most one metre above or below the tree's base. Direct control also requires a reachable trunk ray hit. Only fresh edible gathering into the carried stockpile, within one authored direct batch, may proceed with deficient reserves; normal deficit damage and death cancellation still apply. Admission and loaded-work validation share this exception. Voluntary personal-work cancellation reuses the owner interruption plans and releases attention atomically at the current clock. Gathering and dismantling return unused inbound reservations; excavation and mining preserve source matter and release capacity; prospecting, felling and manual generation preserve elapsed equipment wear without granting incomplete outputs. Excavation additionally settles the exact uncharged control-rate exertion tail via the same survival settlement as fractional completion. Service retains material committed at admission and proportional earned condition recovery. Construction retains embodied inert planned members, and sleep retains only earned recovery. Manual material transformations instead suspend with the durable PlayerPaused reason, retaining WIP, equipment and output reservations and remaining active ticks; support changes and ordinary elapsed time cannot clear this reason. Explicit local resume rechecks support, output access, attention, survival budget and the executable schedule, restores the existing job and consumes its reserved resume revision. Production revision headroom includes both completion and explicit resume obligations, without charging extra inventory revisions. Admitted direct consumption is not voluntarily cancellable. A raised, prepared melee weapon excludes timed player attention, including eating and drinking, and explicit material-backed tool assembly, upgrades, and disassembly; these operations bind combat revisions at validation-to-commit transitions. Headless material owner execution remains available. |
| Information | Hidden geology becomes actor-usable only through acquired `GeologicalKnowledgeState`. |
| Support/load | Structures own support; endpoint owners contribute source-separated load. |
| Capacity/time | Reservations, occupancy, and persisted schedules protect delayed work from double booking. |

Trace cross-system mechanics flow-by-flow from owner to owner. Each delayed handoff has an explicit
custody or schedule owner.

Truth-class vocabulary and the resolve/validate/commit control grammar are owned by
[`ARCHITECTURE.md`](ARCHITECTURE.md#agent-legible-control-grammar). This page names the concrete owners, flows,
operations, and persistence obligations that implement those roles.

### Planning topology

`CraftingRegistry` owns deterministic reverse indexes for manual producer/consumer relationships.
`Registries::new` derives and validates cross-registry `ProcessTopology`: one execution family per process,
typed equipment and energy roles, nominal provider definitions, and compatible energy stores. Equipment/energy
assembly, upgrade, maintenance, and recovery relationships remain with their domain definitions.

Keep these claims separate:

1. **Authored possibility:** immutable definitions and deterministic reverse indexes.
2. **Current state:** authoritative ownership, custody, condition, support, knowledge, reservations, and schedules.
3. **Current opportunity:** request-scoped production resolution over legitimate observable state.
4. **Authorization:** validation against the current mutable dependencies.

Topology queries are exhaustive and stably ordered for their declared narrow key. A bounded current-state
search must expose its bound and must not turn an incomplete search into a claim of unavailability. Derived
topology rebuilds from validated definitions and is not persisted as world truth.

Powered ore and thermal planning envelopes are disposable feasibility evidence over the same physics used by
their exact resolvers. Exact selected matter, destination legality, current provider state, and mutation
authorization remain with the canonical resolver/validator path.

### Temporal stepping contract

The calendar owns the four discrete daylight phases, their actual durations and next-phase
forecasts. Weather, skylight, crop daylight exposure and adapter watches share this projection;
a short valid day can omit a phase rather than assign it a nonexistent tick.

`advance_control_tick(registries, state)` is the canonical 20 Hz direct-control mutation. It advances one
`ControlTick`, integrates any active generated-world player body, and every 72nd call executes the same
slow-simulation transaction used by `advance_tick`.

Active horizontal input charges load- and displacement-dependent locomotion exertion on both grounded
and airborne control frames. Neutral momentum does not charge active effort; the separate jump impulse
is charged once on a grounded launch, not on held input during ascent.
Exact voxel-face arrivals settle the corresponding momentum on the contact frame, including when
the full proposed displacement fits exactly. Read-only traversal clearance still accepts a flush
destination if no displacement is clipped.

`advance_tick(registries, state)` is the atomic headless/process helper for exactly one next slow boundary only
when no generated-world player body has active control-rate physics. It fails with
`ControlSteppingRequired` rather than skip gravity/collision. Direct-control adapters and generated-world body
continuation therefore advance through `advance_control_tick`. A stationary player supported by a temple
resident also requires control stepping on that resident's next movement beat: the occupied support can
depart during the slow phase, and the final 20 Hz sample must begin the fall. Intervening quiet beats
retain fast-forward equivalence.

A slow `TickOutcome` carries the exact released player work, including interruption and when the control
frame subsequently admits another work hold. Release is an observable event distinct from a physical
output receipt and does not itself assert successful completion.

On exceptional slow/control boundaries where a later body-motion rejection could
otherwise leave earlier owner updates committed, the control orchestrator uses
one privileged in-memory snapshot of the complete root and surface indexes.
The staged transition replaces the root only after success. Ordinary steps
do not pay this copying cost; the public `AppState` and global surface owner
still expose no production `Clone` or whole-world data access to adapters.

A known due tick is a bound, not permission to skip intervening semantics. Semantic fast-forward requires a
separate authoritative transition with proved equivalence across every skipped phase. For automatic pickup,
current inventory admission alone does not prove that a slow boundary is inert: due output may create a
compatible lot or release reserved identity and revision headroom. If an eligible local drop remains blocked
only by ingress availability and scheduled inventory settlement may change it, retain the boundary control sample.

Control-rate excavation exertion is settled at slow boundaries and at off-boundary completion. Active-work
reserve validation therefore accounts for all exertion after the last settled boundary, including elapsed but
unsettled control time.

Production completion reserves equipment and energy revisions through derived per-job demand counters,
including suspended jobs. A completing cohort releases only its own obligations; structural demand is
recomputed against current output support. Blueprint creation and cancellation, equipment support
changes, unreserved fluid load changes, and direct player-work admission recheck available revision
capacity at commit: a later admission may reserve future completion steps without changing the
current owner's revision. The shared player-work commit checks its own deferred equipment, energy,
and structural writes; atomic construction includes immediate planning and materialization writes
in the same structural budget.
Already-promised settlement steps remain available to their owning jobs. Mining indexes retained outputs by destination and awaiting
settlement status, so local settlement and support changes need not search unrelated jobs. These indexes
are reconstructed from durable records and independently validated; they add no persistent save fields.

Buffered structural breaks retain the exact target member, player body origin,
view direction and active quick-access selection. Buffered contextual use also
retains its resolved physical action and destination: a grounded timber voxel,
a supported timber member and destination, a combustion store, or a combustion
assembly definition. The due slow boundary revalidates that action through its
owner; it cannot redirect construction into combustion, redirect fuel into a
different store, or choose a replacement construction destination. An unchanged
held gesture (same origin, selection and direction) continues the existing
request even on its exact due boundary; settlement consumes that sample once.
A changed hand, origin or direction may submit fresh intent; a different
command can supersede a queued request. Without new intent, a changed
selection or position cancels the old request at its due boundary. Buffer
admission tokens are bound to their exact control sample as well as survival
and logistics revisions. Current-schema saves require both the contextual
target and the selection field. Neither delayed action may execute under a
different hand context.

Direct-control hand gestures are arbitrated within each 20 Hz sample. A primary
combat command suppresses a concurrent selection drop even if combat rejects;
weapon preparation and its cancellation each require a distinct frame from
dropping the weapon. Primary excavation may first reserve its selected tool,
so a concurrent drop then receives the owner's busy rejection. A drop
preempts concurrent secondary use, gathering, or storage placement and clears
obsolete buffered gestures; missing or dead actors still receive the individual
typed rejections for their submitted actions.

### Cross-owner edge contract

Each implemented cross-owner handoff has these contract elements where applicable:

- source and destination owners plus stable identities;
- canonical admission boundary;
- exact quantity/relationship transferred or reserved;
- capacity, exclusivity, support, information, and lifecycle prerequisites;
- mutable dependencies bound against staleness;
- custody/schedule owner while delayed;
- atomic rejection boundary, typed committed outcome, and trusted-load obligation.

The [cross-owner edge atlas](#cross-owner-edge-atlas) records implemented edge families rather than every
operation over an existing edge.

## Subsystem contract card

The control index below routes each subsystem through immutable definitions, authoritative reads, planning or
resolution, and canonical mutation/continuation. Source and adjacent tests own concrete edge cases and typed
errors.

### Subsystem control index

This is a routing index, not a duplicate behavior specification. Use it to find the correct abstraction level,
then read the owning section/source for exact semantics and errors.

Generated-world targeting distinguishes structural interaction from physical contact: a materialized
full-cell panel remains selectable for its own dismantling, but blocks melee contact into or beyond
its occupied cell. Unembodied plans do not obstruct either ray: a pointed structural break
prefers reachable embodied matter even behind nearer empty plans, and only selects the closest
plan when no physical member is hit. The empty plan cannot provide a placement support face or
occupy generated air, so a pointed timber post may use the actual terrain behind it. Bounded
structural footprint checks use the existing horizontal index and exact intersection tests,
including for broad geometry.
On the 20 Hz direct-input frame, selected log, handle and board placement checks
the currently carried stack, visible target and unoccupied placement geometry before
buffering. Invalid aims and missing materials reject immediately. Full-footprint
cover panels also reject occupied loose-matter cells and living forage roots,
including fruit-depleted shrubs. Narrow timber posts may share those cells under
the canonical structural footprint rules. A feasible construction still waits
for canonical slow-tick admission and revalidation. A log pointed at an embodied
structural support remains a construction gesture even if that support occludes
the terrain ray and a local fire could accept fuel. Explicit supported-timber placement
accepts an exact carried stack and reachable empty destination at a slow boundary.
A bounded eye ray must reach that destination, and the same structural plan validator
requires active face-adjacent support, valid occupancy, physical materials and attention.
This admits upper framing and overhead panels on level terrain without a support-face
pointing workaround; preview and commitment share the same read-only admission.
Selected food, local drinking, and surface gathering now admit on the
20 Hz input frame through their canonical inventory, fluid, and labor
validators. Valid actions immediately hold player attention and reserve or
withdraw actual matter; subsequent eating, drinking, and gathering installments
still settle on the slow simulation clock. Invalid or already-satisfied use
reports its outcome immediately, without buffering an unnecessary request.
Explicit resource, gathering-method, food-stack and drinking-source choices
retain their canonical admission outcomes during active work. Repeated held
contextual use remains silent until the current work releases.
A catalog-selected surface gathering option retains the source, the privately
authored method and its surface revision through the direct-control frame.
The gathering owner revalidates that exact choice before reserving work;
source-and-amount gestures without an option remain ambiguous when several
authored methods are feasible. No explicit gathering is buffered across ticks.
Durable hotbar bindings to depleted food do not authorize a meal.
When carried food has multiple physical freshness cohorts, a selected-use
gesture chooses the sole cohort currently admitted by the eating validator;
multiple viable cohorts remain ambiguous and require an explicit stack choice.
An already-satisfied reserve creates no executable meal, even if several
fresh stacks are present; it reports the canonical no-op rather than a false
physical-choice ambiguity. One observed but inadmissible cohort still reports
its canonical rejection. Exact-lot and explicit multi-portion meals share
one admission path for the clock boundary, player attention, and source access
before resolving material selections. A dead or otherwise unavailable player
cannot inspect stack mass or lot membership through meal validation.
When selected fuel is usable by multiple co-located combustion stores, direct
use selects a store only if the canonical fuel validator admits exactly one.
Full or occupied stores cannot mask that sole usable destination; multiple
admissible stores remain an explicit choice, and a lone blocked store retains
its specific rejection.
The empty-hand contextual action does not let an inadmissible local withdrawal,
a full hydration reserve, or an unusable gathering source block an otherwise
valid local gather. The drinking owner allows a sub-serving sip only when it
exhausts the actual finite source; this final remnant is a real admissible water
choice and therefore competes with gathering or other viable water sources.
When the admitted player's hydration is full and gathering offers no action,
multiple local water stores yield the same no-op rather than a false source
ambiguity. A surviving logistics-only fixture without a survival actor does
not acquire that satisfaction state.
Those stores remain observable; without gathering, the direct drinking path
reports a source-specific rejection when withdrawal is impossible or an
already-satisfied outcome when no drink is needed. Any admissible drink,
including a complete final remnant, and a gatherable source remain explicitly ambiguous.
At a simultaneous voxel-face crossing, physical tree trunks take occlusion priority over
otherwise selectable adjacent air targets, as do solid blocks and embodied full-cell panels.
Material-backed storage enclosure construction checks live opening and temple resident occupancy
at both direct placement and in-place assembly; neither operation may embody a container around
a resident. Validated enclosure construction is bound to its control tick as well as the relevant
owner revisions, so a later resident movement cannot make an old placement token safe to commit.
A material-backed storage enclosure cannot be placed or assembled on a living rooted
forage patch, even after harvesting depletes its fruit, while its underground
reserve remains nonzero. A final unharvested fruit crop still occupies its site;
a provenance-only perennial with neither fruit nor living roots does not.
Generating full-cube terrain into an unloaded column also refuses depleted
perennials with live root biomass; trusted-load validation rejects such buried
roots rather than treating them as physically absent historical parcels.
New tree trunks and trusted standing-tree checks likewise treat depleted-but-living
roots as occupied cells, even when no fruit is available to gather.
Materializing a full-footprint structural member also refuses the physical
roots after fruit depletion; otherwise an ordinary construction would create
an impossible overlapping-matter state that cannot survive trusted loading.
Natural regrowth checks actual enclosure occupancy. Trusted-load promotion rejects
a saved enclosure relocated onto living roots or remaining fruit after rebuilding
the derived location index. The local inventory/logistics occupancy projection
blocks scout traversal but does not pretend a storage box is a
full-cell opaque wall: player bodies and campfires may share its voxel, and
finite light, sound, sight, and sky visibility retain their actual terrain
and materialized-structure occlusion rules.

Standard stone-terrain chunks contain persistent weathered-soil blocks above bedrock.
Seeded terrain relief and habitat resolve the horizon: steep rock has no soil,
dry or stepped ground has one soil cell, and moist level ground has two. Temple
structures and shallow ore exposures retain their actual material. Soil is a
distinct material with density 1,450 kg/m³ and excavation resistance 2 MPa.
Excavation transfers finite soil mass to loose soil, not stone or pottery clay.
The renderer resolves exposed soil faces from the stored block state. The world observation owner exposes ore-bearing block faces in a bounded twelve-cell horizontal and six-cell vertical neighborhood using actual generated section palettes and block states. Only a clear stance-dependent eye ray to an illuminated exposed face yields a mineral commodity and voxel coordinate; no seed-derived hidden position, grade, reserve mass, or remote extraction authority is returned. This projection is distinct from survey-authorized weathered copper deposits.
A chunk may generate one deterministic, seed-positioned living tree when its
actual floor is soil and its two-cell trunk is free. Natural shrubs, tubers and
fungi also require soil; perennial regrowth and juvenile relocation inspect the
remaining substrate. Exposed subsoil can support roots; bedrock, ore and built
floors cannot. The whole-cell collision model is retained.
Annual staple cultivation transfers 100 g of fresh pure raw grain or legumes
from one exact carried cohort into dormant rooted custody on adjacent clear
soil. After ten days, a viable spring, summer or autumn front can settle a
single crop: 320 g baseline at full soil and light, up to 400 g with a finite
basin-backed bonus, scaled by actual light and root-floor mass. Sites yielding
no more than the seed investment remain dormant. The excess above seed mass
is explicit atmospheric photosynthetic input; dry seeds remain harvestable
with ordinary freshness clocks. Harvesting exhausts the plot; replanting
requires another seed transfer. This is a lumped annual growth model.
Before maturation, a local seed recovery transfers the entire original 100 g
back to the pack with its original profile, provenance and accumulated ambient
age. The closed plot retains a zero-assimilation history and spends no harvest
fertility; fallow recovery resumes at clearing. A mature annual must be gathered
normally. Recovery requires fixed footing and enough capacity for the full seed.
Annual soil fertility is a dimensionless productivity index derived from ordered
completed annual harvests at the same cell, not a mineral-mass owner. A grain
harvest reduces it by 25 percentage points and a legume harvest by 12.5, down
to 40%. Fallow time after the complete harvest restores 100 percentage points
per 30 days, capped at 100%; no recovery accrues during a growing crop. Yield
uses fertility at sowing, scaled before light, soil and moisture, and trusted
load checks the historic cap and nonoverlapping cultivation. The index does
not model fertilizer additions or separately tracked nitrogen, phosphorus or
potassium.
The world owner persists these
sorted roots in one X/Z/Y-ordered spatial index (serialized as canonical arrays with
duplicate-strict loading). Local skylight and canopy queries bound both horizontal
axes before visiting tree records, while trunk lookups use the same owner index.
The world treats trunk cells as solid for movement, lighting, interaction occlusion,
construction, storage placement and loose surface custody, and refuses generation
that would intersect an admitted actor or any embodied structural member, including
narrow posts that do not block an entire movement cell.
Inert structural plans do not occupy a trunk cell. The same physical-material clearance
applies to sapling relocation and trusted-load validation.
Standing wood grows as a four-stage lazy elapsed-time projection: baseline rates
of 4 kg/year for juveniles, 18 kg/year for saplings, 40 kg/year for pole trees
and 22 kg/year approaching maturity, up to 1,600 kg dry wood. Species scale
those rates with exact rational clocks: willow 1.5x, alder/birch 1.25x,
oak 0.75x, pinyon 0.5x and juniper 0.4x; young pioneer trees use 1x.
Site potential scales biological time to 50%, 75% or 100% according to
seed-derived habitat and the natural soil horizon at the planting elevation.
Damp deep sites are favorable, damp thin and mixed deep sites moderate,
and remaining sites poor. Seasonal weights for deciduous species and pioneers
are 150%, 150%, 100% and 0% (spring through winter); evergreen species use
125%, 125%, 100% and 50%. The mean remains 100% over the 360-day game calendar.
A biological year for physical growth rates is 365 days.
The remaining represented mass of the actual root-floor soil further scales
growth in parts per million. Completed excavation checkpoints affected trees
before applying the reduced fraction; accumulated wood is invariant at the cut.
Transplanting likewise settles prior growth and derives the new fraction from
the actual destination soil. Near-empty soil can leave a rooted tree dormant.
Generated woodland samples crown exposure on each 30-day boundary, after
daily water, organic turnover, mineral uptake and population settlement.
For each living tree, the sampler observes the square footprint of its
biomass- and species-dependent crown (1 to 49 columns, at root Y + 2 + radius).
The ordinary physical sky query excludes opaque terrain, full-cell structural
members, overlying trunks and unknown columns. Neighbor crowns at equal or
greater height contribute the same distance- and season-dependent shade as
the outdoor light field; the focal tree does not shade itself. Crown edges
can overlap even when the trunk columns are outside each other's crowns.
The daylight integral uses actual calendar phase durations and is averaged
across the footprint, then expressed as a fraction in parts per million.
The product of that fraction and remaining root soil scales the baseline
growth clock; the same light fraction also scales daily water and monthly
mineral growth ceilings. Complete darkness stops subsequent growth. A light
transition preserves elapsed biological time, including fractional stages,
and never shrinks or retroactively awards wood. All trees observe an immutable
front snapshot; only changed fractions create receipts and a single world
revision. Active chopping and reserved world revision capacity are protected.
Newly materialized trees start with the seed-derived full-exposure clock
until sampled; a transplanted tree retains its sampled fraction until the
next front. Changes between fronts take effect at the next sample.
A separate root-change timestamp preserves the root-damage stress duration
across optical checkpoints. This is a bounded monthly direct-light
approximation, not continuous ray-traced foliage or cloud transport.
A daily moisture-backed contribution uses the same soil-connected spring
survey and exact liquid withdrawal as rooted forage. Following weather
exchange and forage settlement, trees within spring footprints compete in
stable root-coordinate order. Eligible trees require an open crown column,
remaining root-floor soil, active seasonal growth and unused biomass
capacity; an active chopping target retains its admitted growth schedule.
The maximum contribution is 25% of one day's site- and season-weighted
biological time, attenuated by sampled light, soil mass and delivered saturation. Each
microliter actually withdrawn buys one million effective sixteenth-ticks
of growth credit, an authored coefficient rather than plant physiology.
Water stays in finite root-zone liquid custody, not wood mass; subsequent
discharge uses the shared fluid owner. Without water or spare owner revision
capacity, trees retain ordinary dry growth subject to accumulated hydric stress. Both owners settle one batch
under their own revision. Baseline growth remains analytic across
undiscovered terrain; daily bonuses accrue only in generated woodland.
A monthly hydric observation follows actual water and mineral allocation,
before mortality, recruitment and the next light sample. Only trees that
have demonstrated sufficient delivered spring saturation become reliant on
that represented supply; a tree without such evidence retains its dry-site
baseline. Delivered saturation uses the same finite surface and soil liquid
and weighted soil paths as the growth-water survey, excluding liquid already
in root-zone custody or the second soil horizon. A connected empty basin delivers zero. Losing the path
does not reset established reliance, and transplanting retains accumulated
stress. Authored species thresholds on the delivered saturation scale are
300,000 ppm for willow, 250,000 for alder, 180,000 for birch, 140,000 for oak,
60,000 for pioneer, 50,000 for pinyon and 40,000 for juniper. Summer demand
is 150% of the threshold; winter evergreen demand is 50%, while dormant
deciduous trees neither accumulate nor relieve stress. A deficient active
month adds one stress unit, or two below a quarter of demand. Sufficient
delivery recovers two units, down to zero. The integer stress scale is
bounded at eight: each unit reduces subsequent light-weighted biological
productivity by one eighth, including funded growth ceilings, and stress
above two prevents recruitment. At eight units the tree is eligible for
drought mortality in the same monthly settlement; ordinary custody and
work reservations can defer removal. Recovery is prospective and does not
restore missing biomass. Observations only change future growth, reserve
one world revision per nonempty front, and skip active chopping. No water
is withdrawn merely for an observation. This is a spring-dependent stress
approximation, not a whole-landscape soil-water or transpiration budget.
Monthly mineral uptake adds a second funded contribution to woodland growth.
Living trees in connected soil can process a real loose humus parcel at least
30 days old. One percent of the processed mass is the authored available
mineral fraction; the remaining 99% becomes separately gatherable
mineral-depleted humus, which cannot fund further uptake. Both natural
decomposition outputs and ordinary player-dropped humus qualify. Enclosed
stock, reserved gathering, frozen or hot substrate, inactive growth,
obstructed crowns and active chopping are excluded. Candidate trees are
bounded by live humus footprints; root coordinates determine allocation
order and each chooses the lowest-resistance reachable parcel, then ID,
within six full-soil-equivalent steps. Ambient temperature must be 5-37 C.
The monthly biological-time ceiling is another quarter of the ordinary
site/season clock, scaled by sampled light, remaining root soil and path resistance. Each
milligram of incorporated minerals funds 100 effective sixteenth-ticks.
The actual new wood must accommodate the minerals even at the biomass cap.
The atmospheric assimilation ledger deducts incorporated mineral mass from
both standing and felled wood, preserving net initial-system matter. Both
surface revisions, the residue IDs and one world revision are reserved
before mutation; monthly uptake follows daily water and organic decay.
Trusted load reconstructs seed growth, cuts, transplants and interleaved
water, nutrient, hydric and light transitions (in that order at equal ticks), and
verifies actual humus losses, residue identities and spring-owned withdrawal
totals. Light receipts identify the sampled crown, blocked column bitmask
and contributing neighbor identities, residences, radii and leaf habit.
Replay checks the neighbor trees' actual historical growth and residence,
calendar exposure arithmetic, chronology and resulting growth checkpoints.
Hydric receipts record the biological identity, root, observed spring identity, available and delivered saturation and the resulting stress state. Replay checks the seasonal/species transition, historical soil-path upper bound, spring creation date and location, chronology and exact growth state. Historical saturation is retained observation evidence, not a complete replay of intervening fluid transfers.
The overhead obstruction mask is retained observation evidence; the world
does not reconstruct every historical structural roof or unknown column.
Stage boundaries retain fractional time in one integer scale, including
during dormancy and relocation. Histories grow with actual events, not
physics ticks. Root-floor mass, reachable water and the authored available
mineral fraction are coarse productivity constraints, not resolved root
physiology, elemental chemistry or distributed soil nutrient transport.
Woodland population fronts follow funded growth. Every 30 days, a tree with
at most ten percent of its root-floor soil remaining for at least one
90-day season can die; any intervening soil change or transplant restarts
that conservative stress interval. Severe hydric stress also admits drought mortality. Senescence uses species-specific authored
lifetimes (70–300 calendar years, varied deterministically by ±10%) and an
approximate initial age of one year per 20 kg of seeded wood. A natural death
removes the two-cell trunk and canopy, transfers its exact existing wood into
one ordinary recoverable log drop and retains a cause, time and output
identity. Active chopping, dependent fixed footing and unavailable reserved
owner capacity defer death rather than orphaning custody. The fallen wood is
eligible for the normal fungal decomposition cycle after aging.

At the beginning of each subsequent 360-day calendar year, a surviving
adult with at least 150 kg of wood, at least half its root soil and an open
crown can establish at most one recruit. Seed, birth identity and year order
a full permutation of the 240 surface cells at Chebyshev distances four
through eight. Eligible microsites with recorded establishment take priority over
new ones; history never overrides present-day physical clearance.
The candidate must be on the actual generated natural surface, have a
species-compatible habitat, full root-floor soil, two clear trunk cells and
open sky, no conflicting actors, structures, resources, rooted vegetation
or pending floor removal, and no other tree within three cells horizontally
on both axes. Earlier parent roots reserve sites in stable spatial order.
Each successful recruit starts with 1 kg of newly assimilated environmental
biomass, a real birth date and its parent's species. This explicitly adds
reproductive input to the external biomass ledger, not initial-world mass;
ordinary growth and later felling continue under the same accounting.
No seed inventory or intermediate seed flight is represented. Births retain
parent identity and residence; trusted load checks the adult's historical
growth, parentage, compatible candidate, historical soil, birth time and
nonoverlapping residence alongside transplant and felling histories. The
biological identity is the pair (origin coordinate, birth tick), with tick zero
reserved for seeded trees. Births, parentage, transplants, felling, and funded
water and mineral growth receipts use this identity; successive generations
can establish on a vacated woodland origin after the tree and its obstructing
material are removed. The new tree has independent biomass, growth and resource
history. The world retains every generation's reproductive input even after
felling. No ungenerated forest population is advanced.
Seed-derived moisture and elevation create damp groves, mixed woodland and dry scrub.
Living woodland includes alder/willow in damp groves, oak/birch in mixed woods,
and pinyon/juniper in scrub, plus young pioneer trees. Initial species derive from
immutable origin and original seed-grown biomass; recruits inherit their parent's
species and retain it through transplantation and trusted saves. Crown widths differ;
pinyon and juniper retain partial winter shade while deciduous trees lose it.
All species retain the same four growth stages, but reach them at different
ages, changing canopy development and the wood yield of physical felling.
Seeded berries
and nuts retain finite, conserved perennial roots. Independent understory sites
introduce one-time starchy wild tubers and seasonal edible fungi in biome-
specific proportions. Where a district has no seed-compatible tuber or fungal site, a separate hash gate permits finite dry grain heads (180 to under 500 g) or legume pods (160 to under 400 g), with the same soil and occupancy checks. Scrub favors grain, groves legumes, and mixed woods either. These are one-time seed-food opportunities, not sowable seeds or renewable crops; gathering exhausts the represented food matter. All use ordinary hand gathering, distinct nutrition,
spoilage and exact material custody. Grain and legumes provide no hydration. Fungal colonies also hold a finite mycelium
reserve. After their first fruit withers or is harvested, cool spring and autumn
weather fronts can transfer more stored fungal biomass into new mushrooms.
Shade and natural spring moisture improve yield without minting food or water;
fungi can fruit beneath a canopy or roof without daylight. Living mycelia also
participate in finite organic substrate turnover. At 30-day boundaries,
a colony can digest one exposed pure organic substrate parcel resting on a connected soil floor
within six full-soil-equivalent path steps and three cells vertically. The
shared resistance solver rejects rock, air, unknown terrain and depleted soil.
Above-freezing, non-hot weather admits 250 g/month in damp groves, 125 g in
mixed woodland and 62.5 g in dry scrub for logs before path attenuation.
Boards have 1.5 times the log rate; wood chips and scrap have twice the log rate. Rejected nut fragments, tuber trimmings, grain chaff/rejects and rejected legume fragments have three times the log rate; edible food and preserved provisions do not qualify.
The parcel must have remained in surface custody for at least 30 days and
have a represented temperature of 0-37 C. A colony chooses
the least-resistant reachable source, then lowest resource ID; earlier colony
IDs reserve their source for the front. Actual substrate mass decreases. Up to
one-eighth becomes living mycelium, bounded by the vacancy in the original
colony biomass capacity. The remainder becomes a hand-gatherable organic
humus parcel at the donor site. Healthy full colonies produce residue only;
exhausted mycelia cannot resurrect. Digestion is not a reward tied to harvesting.
Naturally fallen trees, felled logs and ordinary dropped logs, boards, wood chips, scrap and rejected nut, tuber, grain and legume preparation fragments participate;
carried matter, stockpiles, assembled equipment and structures do not.
A reserved gathering source or recipient is excluded. Two surface revisions
and the exact residue IDs must fit after outstanding work reservations.
Decay follows forage settlement, so new mycelium funds only subsequent crops.
The surface owner records donor and recipient pre-masses, exact split, output
identity, observed surface revision and month; trusted load checks decreasing
substrate, cumulative harvest and assimilation, output provenance and historical
soil connectivity. Movable organic substrate and humus retain revision-ordered adjacent
relocations so later dragging does not relocate past transfers. The gross mass
ledger conserves timber, mycelium and residue milligram for milligram; biochemical
respiration, element-specific reactions, vapor and thermal exchange during decay
are outside the represented model. Humus remains loose organic matter in contact
with soil; available mineral release can fund the monthly woodland uptake above.
Moisture potential uses a bounded face-connected search through actual generated
soil from each spring's floor and banks (maximum 12 full-soil-equivalent
steps and three cells of vertical separation). Rock, air and unloaded terrain
interrupt connectivity. Step cost is the ceiling of full soil mass divided by
remaining soil mass; an intact detour can outrank a shorter depleted path.
The least-cost path attenuates the spring's available-water fraction. The
strongest reachable potential is used rather than summing sources; equal
potentials resolve in stable spatial order. Footprints are derived lazily
within a single immutable terrain snapshot, not saved. Living perennials need
soil during trusted-load validation; regrowth scales by remaining floor-soil
mass. A sub-milligram crop leaves the root reserve dormant.
Spring infiltration occupies actual remaining floor-soil pore capacity, modeled
as 40% of a full cubic metre scaled by remaining dry soil mass and capped by the
basin capacity. A second retained-water compartment uses the same capacity law
for the actual soil cell two voxels beneath the basin. On drying fronts, shallow
water above the authored 250 mL retention film can percolate downward, at most
62.5 mL per front, before the usual surface infiltration. On cool returning
fronts, the ordinary surface discharge precedes a bounded 62.5 mL upward
recharge into remaining shallow pores; deep water is not directly drinkable or
available for the root-water survey until recharged. Solid rock has no modeled
pores. Excavation of either horizon cannot strand stored water: partial cuts
check retained capacity at admission and commit, and active cuts reserve their
post-cut capacity against subsequent infiltration or percolation. Exact water
and thermal custody remain in the fluid owner. The moisture-backed yield
increase (at most 25% over the dry crop) now requires one microliter of water
per additional milligram of crop. The fluid owner draws shallow soil water
first and then standing water into a separate, temporary root-zone liquid
compartment capped by the basin capacity. Later crops on the same front plan
against the remaining balance in stable surface-resource identity order.
Only the funded whole-milligram increase may ripen. Exact-temperature mixing
can limit the withdrawal; no rounding sink creates or deletes heat. The dry
crop remains possible without an available basin or optional fluid revision.
On a returning weather front, shallow soil water discharges first, followed by
root-zone water within the same 250 mL exchange budget. Weather settles before
crop and woodland allocation, preventing newly withdrawn water from immediately
returning on that front. Crop withdrawals share one fluid revision and are
applied only after the surface revision is checked. The daily woodland batch
observes the remaining water after crops and uses its own reserved revisions. This is a bounded liquid root-zone
custody model, not plant tissue hydration, atmospheric vapor, evapotranspiration,
precipitation, distributed water transport or a biochemical assimilation model.
Opaque overhead geometry counts as complete shade for fungal yield.
Late exploration discovers already-senesced first mushrooms, not free fresh food.
Element-specific mineral pools, humus incorporation into soil horizons, rain-driven growth,
actual foliage geometry, wildlife, forage reproduction and manual seed planting remain unmodeled. A bounded
`validate_transplant_juvenile` capability relocates an existing natural sapling below 10 kg
between two soil-supported, collision-free locations in distinct cardinally adjacent columns within one metre vertically of the same living,
grounded, motionless player with no active work or prepared strike. Transplanting preserves the complete tree's wood, original seed-derived identity,
sprouting timestamp and accumulated biological growth, with one atomic world revision; it creates no new
sapling, seed, log parcel or inventory item. Both admission and commit check local
obstructions, including harvested-but-living perennial roots, actor position, time,
combat and owner revisions. The surface root-position index makes that check
local even when the surface retains many depleted historical parcels.
The surface owner also admits `validate_transplant_shrub` for stripped living berry
and nut shrubs and harvested living fungal colonies on the player's cell or in cardinally adjacent columns within one
metre vertically of the player's footing, moving to another reachable adjacent column.
Local displacement is limited to one or two horizontal cells, with vertical displacement
no greater than the horizontal distance. Admission and commit share grounded, idle, stationary actor
and rootable, unoccupied destination checks. The original resource identity,
biomass and harvest ledger are preserved; recovery restarts from the move tick.
The origin-chunk index is independent of the current position index, so chunk
generation and trusted-load seed validation cannot treat relocated plants as
new seed sites. Current saves retain ordered local relocation histories;
validation checks continuity, time, revision uniqueness, generated endpoints,
seed identity, current occupancy and commodity-specific post-move recovery. Fungal decomposition receipts resolve both the substrate and the colony at the observed surface revision, preserving prior uptake evidence after relocation. The garden projections
share the actual seasonal, thermal, light, site and recovery gates, not a
promised yield. No manual seed planting, renewable crop biomass, distributed
root-volume model or timed uprooting work is modeled. The canopy radius
attenuates direct skylight but does not create a leaf collision body. Overlapping
crowns accumulate diffuse shade up to the full 15-level skylight scale.
Attenuation remains strongest in the trunk's nearest ring, concealing adjacent
understory food at dusk under a mature crown, then decreases toward its rim. Rooted
forage scales the finite next crop with the daylight surviving crown shade
across all four phases of the modeled day; available midday sun can support a
small understory crop even when dim morning and evening light is blocked.
The root reserve remains intact when no phase admits light or when the
projected fruit batch is below one milligram.
Ordinary primary-break control pointing at a standing trunk starts exclusive tree-felling work
with a selected carried stone or copper woodworking adze. A slow-tick schedule scales with
woody mass (stone: 1.5 kg/tick; copper: 3 kg/tick, minimum eight ticks), charges physiological
exertion, and is persisted and trusted-load validated. The selected adze is occupied for
this work and cannot be reassigned to production, mining, maintenance, or other owners.
Completion reserves one future world revision, one surface revision, one resource ID, and
one equipment revision. Chopping wears stone adzes by 120 condition ppm/active tick and
copper adzes by 55 ppm/tick. Work cannot start if the selected tool would reach zero
condition before completion. The persisted equipment trace binds its starting condition
and definition, and trusted load rejects forged traces. The rooted tree remains solid while
work progresses; a fatal interruption before completion releases labor without harvesting
matter but settles proportional elapsed wear. Chopping due on the fatal tick still finishes
before death releases attention, matching the other due-work owners.
On the scheduled completion the world-to-surface felling transaction atomically transfers
its exact current wood mass to a finite loose-log parcel after checking world, logistics,
survival and surface revisions and the player's continuous position. Surface placement
validates the output against the world after that specific tree is removed, without
admitting loose matter into any other standing trunk. An ordinary held break
cannot complete harvesting instantly. The lower-level `validate_fell_tree` is crate-internal
world-custody admission, not an alternative public player action. A persistent world assimilation
ledger accounts for wood accumulated from the environment, including wood already felled.
Each harvested tree leaves a compact, root-indexed and timestamped provenance receipt,
including its original seed site when transplanted. Relocations append a strictly
replayed sequence of original seed identity, source root, destination root and tick.
Trusted load rejects missing, out-of-order, remote, future or inconsistent relocation
history, reconstructs initial biomass and growth from the immutable seed identity,
verifies each natural origin appears at most once across living and felled records,
and audits the cumulative ledger. Both natural and transplanted roots must have physically supported,
clear trunk cells, valid sprouting dates and seed-backed origin/mass provenance.
The diagnostic matter `total()` is net of this verified external input while `world()` and
`surface()` report their full physical masses. Felling does not add instant wood to player
inventory, and the bounded opening's original fallen-timber gathering
remains a separate, unchanged source.

Generated terrain cannot materialize through an existing opening resident's body.
Controlled graph-proxy residents may predate generated ground. An authored patrol edge
can remain graph-only when neither endpoint has generated terrain; if either endpoint is
generated, both must have authoritative terrain and actual standing clearance. Scout and
watchman movement wait at a mixed generated/ungenerated edge without moving cargo,
leaving tracks, or spending a deployment ration. Generating the missing terrain restores
movement only when the ordinary physical and deterrence checks permit it.
Full block excavation cannot remove a floor beneath either resident, including when
the occupant changes after excavation validation; the scout and watchman also avoid
a floor already reserved for complete removal. Partial cuts retain collision and
remain admissible.
The ordinary held-pick batch selector preserves that same distinction: when a full
cut would undermine an occupied resident, rooted tree, finished storage enclosure,
or embodied grounded member, it retries smaller amounts through the exact mining
validator. The last represented milligram remains solid and protected rather than
making the entire cell unmineable or permitting unsupported construction.

An opening den watchman's food-funded patrol takes exactly 20 g of fresh local
food from recoverable surface custody. One sufficient parcel is preferred;
otherwise multiple fresh fragments can fund the same complete ration, with
larger fragments selected first and stable source IDs breaking ties. Before
deployment the feeding owner reserves every surface revision and checked
per-material terminal-consumption ledger update. Insufficient fragments,
spoilage, or exhausted revision capacity leave all den food untouched; the
scout's outstanding meal keeps its earlier claim on the same finite custody.
A ready watchman may spend that same ration on a bounded off-route escort
instead of its stationary watch. It sees a fed scout on the first side cell of
a two-edge outbound route, steps to the junction, then follows to the side
post only while it sees the scout at the farther cell. The scout alone performs
the ordinary finite stockpile extraction; the watchman clears the return
edge before the scout hauls its parcel, then returns home. Both use distinct
physical cells, real traversal, light and body clearance. If the scout turns
back early the watcher vacates the junction; blocked returns wait rather than
teleport. The escort's directly adjacent, unobstructed warning of a locally
perceived threat makes the scout retreat and abandon cargo. No remote goal,
threat, or cache content is disclosed by the locally visible escort posture.
Save schema 151 persists the paid den agreement (including optional hauling or foraging duty and renewable supply authorization) and the escort side post. The escort requires a matching scout detour,
paid watch schedule and exact departure tracks. The existing consumption
ledger, 20 g ration and 100-tick recovery bound remain authoritative.
A local empty-handed `offer_den_passage` requires a hungry scout, both existing
residents at the den, mutual physical sight, safe standing, and no recent assault.
A fresh player-dropped food parcel at the visible den must finish the outstanding
meal. The same feeding transaction debits the exact parcel into the existing
consumed-matter ledger, then clears the meal credit and sets a paid stand-down.
For 100 slow ticks the residents suspend unsolicited raids and patrols while
advancing normal scout cadence; the admission requires neither meal nor drink to be due
before expiry. Drawn melee equipment in their direct sight, actual contact or
explicit local termination ends it without refund. Trusted loads bind the
agreement to its timestamp, historic source, debited mass, meal ledger, resident
positions and deadlines. Only a locally witnessed agreement is observable.
`offer_den_haul` instead prepays a single delivery under the same agreement.
Admission requires an unoccupied, supported, unlit visible den-to-junction
edge and exactly one player-dropped cool nonfood parcel of at most 1 kg.
The scout waits on its normal cadence until the exact parcel and route are
available, moves it through the surface relocation owner, and returns empty
on a separate real edge. A changed or retrieved parcel withdraws the task.
Neither cargo nor food is reserved from the player. The save binds the
parcel, mass, cursor, and delivery/return times to actual ordered tracks;
locally visible delivery emits a distinct receipt. Blocked returns wait,
and agreement expiry or cancellation resumes ordinary patrol logic without
teleporting the scout. `offer_den_forage` instead pays for a bounded fresh
natural food harvest from the visible junction. It uses the existing harvest
batch, recovery interval, cache capacity, route clearance and illumination.
The scout walks outward, then returns with one exact recoverable portion via
the surface owner's conserved forage transaction. Source depletion, reserved
harvesting, lost cache space or unsafe light can cause empty-handed return.
No source is reserved against the player. Trusted saves bind source revision,
original site, harvest ledger, parcel identity, and real departure/return
tracks; rooted crop ripening and transplantation preserve historical custody.
A renewable `offer_den_provision` authorizes future 20 g scout meals from
one exact player-dropped parcel, after the initial outstanding ration is paid.
The existing aligned meal clock sets the renewal deadline. A real meal debit
renews the agreement and opens one optional explicit haul or forage request;
work must fit the next meal and drink deadlines, and is never an automatic
order. Water due at the den uses the canonical full remaining drink withdrawal
and temperature-dependent schedule; inadequate supply, unsafe care or an
absent scout ends the agreement and returns to ordinary care/patrol logic.
`authorize_den_supply` changes future consent to one other fresh player-dropped
parcel with no immediate consumption, retaining the previous paid meal record.
The save validates the authorization time, parcel identity, mass and original
site, paid meal record and each separately ordered duty's time and tracks.
These are not general recruitment or permanent friendship.
The scout's short-range loose-food detours compare physically recoverable
one-parcel servings with the **remaining** credited meal shortage, not an
unconditional full 20 g ration. A sufficient nearby intact parcel avoids an
unnecessary second traversal edge; if only an inadequate portion is nearby,
a farther intact serving or full recoverable split can justify the journey.
Side and far candidates use the same indexed-cell freshness, capacity, and
ration ranking. The actual returning scout's portable pickup and bulk-source
ranking use that same remaining meal requirement, rather than selecting a newer
oversized parcel over an earlier sufficient one at the chosen cell. Non-food
salvage retains its separate distance-first policy. Food identity throughout
resident planning, custody transfer, and den eviction comes from the authored
survival food registry, not the raw-food form: winter provisions receive the
same ration priority and purity, temperature, and freshness checks as raw food.
The scout's short two-edge search is shared by water, wild food, loose parcels,
precision salvage and exposed stockpiles. It includes destinations reached by
continuing past the normal patrol tip, not only side branches. Wild-forage
planning also compares food on the normal tip itself with junction, side-branch
and two-edge servings. Precision-salvage planning includes the normal tip when
comparing intact components against oversized sources and when assessing
whether den eviction is necessary. Den food eviction considers that same bounded
route envelope, checking the scout's den-relative visibility and safe access to
both the intermediate step and the destination before discarding inert stock.
Eviction forecasts retain actual den occupancy, including deposits exceeding the
500 g scout cache limit. A release first offsets that excess before creating
usable capacity; meal and intact-component ranking use the real released mass,
including the bounded split batch. Visible salvage can still justify incremental
clearing when no single release creates space.
Choosing the tip alone retains the ordinary patrol route rather than persisting
a redundant detour. Prolonged water deprivation suppresses optional salvage and
industrial den eviction, but preserves food-serving comparison and food-driven
den eviction when no usable water route is available. Drinking settles before
den care, so a completed ration can restore industrial eviction eligibility on
that same visit. The finite-water route planner uses
the **current junction's** local sightline to judge player deterrence at both
one-edge and two-edge destinations.
A hypothetical intermediate step cannot reveal a player before the scout actually
arrives there. Each completed walking edge independently rechecks the current
player threat, terrain, illumination and fluid availability before further movement
or drinking. Thus newly visible danger causes a real retreat without speculative
omniscience or an unsafe water withdrawal.

| Surface | Definitions / immutable input | Authoritative read / observation | Plan / resolve | Mutate / continue |
| --- | --- | --- | --- | --- |
| Root simulation and time | core definitions, typed quantities/time | `AppState::control_tick()`, `AppState::tick()`, immutable owner accessors | per-phase `decide_*` is crate-owned orchestration | `advance_control_tick` is the canonical 20 Hz step and owns active body physics; at a slow boundary it settles prior locomotion exertion into the slow transaction, then decides current body motion from the post-transaction state before direct interactions observe that committed body state; a fatal slow tick clears any buffered direct intent inside the slow transaction before state validation, and the corresponding control step reports the canceled intent as `PlayerDead`; `advance_tick` atomically advances one slow boundary only when no generated-world body requires those intervening control steps, including when due structural dismantling could remove embodied floor beneath the player's horizontal footprint and cause immediate 20 Hz falling; unrelated dismantling retains safe neutral fast-forward; direct clock/owner applies stay crate-private |
| Registries and built-in content | `Registries` plus domain registries; `build_registries` validates cross-references | public immutable `Registries::*()` accessors; derived authored topology may provide goal-directed reverse lookup | callers inspect authored possibilities; topology never claims current legality or ordinary reachability | none; registries and derived definition indexes are immutable after construction |
| Block world | `WorldRegistry` block/state definitions, excavation profiles, canonical `CubeFace`, fixed-point `ViewDirection`, authored eye/reach geometry, plus persisted `WorldGenerationProfile` | `AppState::world()`, generated chunk/section records, exact block lookup/represented mass, and bounded actor-safe `raycast_player_block` | `validate_generate_chunk` / `validate_generate_player_neighborhood` derive deterministic terrain; targeting derives stance-specific eye origin and visits every cell touched at an exact ray edge or corner, resolving solid occlusion before air-space interactions; exact excavation admission binds the first hit, original fixed-point aim, authored mining physics, portable tool, batch mass, and one durable output-custody route; trusted load replays the exact bounded ray from the held actor's stance and continuous eye origin, rejecting invalid aim, occluded or unreachable targets instead of trusting the saved cell coordinate alone | excavation reserves tool occupancy and attention, then chooses reserved carried custody only when the complete batch fits; otherwise completion creates one finite loose surface-resource drop at the player's admitted work voxel. Sparse cell mass preserves partial excavation, but complete removal of terrain directly beneath a stationary completed storage enclosure is rejected at validation and rechecked at start commit. The start/completion receipts expose selected/landed custody, and trusted load validates future surface revision/identity headroom plus persisted drop position/kind. Local player-created drops auto-transfer as much mass as currently fits on control time, preserving any remainder in the same world custody. `PlayerDirectControlInput` can switch one of nine persisted semantic quick-access slots before resolving primary/use/drop on the same control sample; slot selection and item binding require living player admission, and their commits reject survival-stale authorizations; every requested primary, secondary, or drop action checks live player admission before contextual resolution and reports typed unadmitted/dead outcomes instead of guessing missing equipment or selection. During exclusive work, held terrain excavation and contextual-use input remain silent to preserve chaining and one-shot semantics; combat presses retain their authoritative typed rejections, while explicit storage-placement requests return the storage owner's `PlayerBusy` rejection instead of disappearing from the control result. Buffered contextual use retains a required selected material commodity and resolved physical target; empty-hand and equipment use cannot enter that buffer. A second held structural break or contextual use with unchanged exact continuous body position/selection/aim keeps its existing one-shot buffer; changing those inputs replaces the old context before the boundary. Queued actions are rejected if the body moves even within the same voxel before execution, so old gestures cannot resolve from a different physical origin. Explicit combat and storage placement replace obsolete buffered structural break and contextual use respectively, rather than allowing a previous action to fire later. Dropping the active selection also cancels buffered structural breaking and contextual use, including on the due boundary; concurrently held contextual use cannot requeue work on the same drop step, even if the dropped material is later recovered through automatic pickup. A simultaneous primary action retains its normal priority and can prevent equipment drop by reserving the active tool. Primary excavation derives applicable canonical mining methods from the newly selected carried tool and pointed target, then selects the best authorized throughput; when the full tool batch exceeds current labor, condition, schedule, or output-custody limits, it searches for the largest admissible positive mass through the same exact admission validator rather than rejecting a smaller feasible extraction. Secondary use shares one generated-air/body/object placement-target resolver: finished storage uses its storage owner, while one visible wood-log stack on an adjacent terrain top face derives the authored basic timber-post geometry and delegates to atomic grounded construction. When the pointed post would intersect the player's own body, a compatible colocated combustion store may instead accept the log as fuel through the energy owner; without one, the structural rejection remains. Valid post targets retain their placement priority. Broader block placement, side-supported structures, rendered item entities, richer shapes, and residency/unload remain open |
| Inventory and storage | material/form/storage definitions | `AppState::inventory()`, stockpile/lot records, revision-bound `MaterialStackProjection`, and `project_player_inventory` for living-player carried stacks/equipment/hotbar plus exact-local stationary equipment and containers; dead players receive a typed `PlayerDead` rejection rather than an obsolete inventory view, while logistics-only capability fixtures remain observable | feature owners construct exact lot selections internally; `validate_quick_move_player_stack` checks canonical ground locality and player liveness before reading destination capacity, then derives the maximum fitting carried↔local mass and delegates deterministic lot slicing and relocation to canonical owners; all direct ground-to-carried selections, including stack and quick-move gestures, reject exact selected material traces hotter than the existing 353.15 K unprotected handling limit before any custody mutation, while carried-to-ground deposits remain permitted to release already-held hot material; equipment pickup/drop remains its own carry validator; pointed equipment placement resolves the visible terrain top face, checks stationary grounded actor, clear unoccupied destination and unreserved fixed footing, and changes only the destination of the same validated drop transaction. Pointed pickup observes the first unobstructed reachable nonlocal equipment cell with an empty hand after existing utility controls. It requires a unique item and stationary grounded actor, uses the same pickup transaction with a private visible-site access proof, and leaves ordinary exact-local pickup unchanged. Both pointed operations recheck the exact ray observation and bound control tick before applying capacity/custody changes. New presses place or take; held gestures do not repeat them | no second inventory/item owner exists: feature-specific validators still own matter transfer and equipment custody; adapter presentation consumes projections/actions only |
| Surface gathering | `LaborRegistry` gathering methods plus finite loose surface-resource records; each method separates a familiar direct-use batch from its larger legal batch ceiling | `AppState::available_surface_resources()` for exact-local resources, `available_player_world_drops` for exact-local dropped-inventory presentation, and `available_adjacent_surface_resources` for traversal-gated orientation | `player_surface_gathering_options` exposes exact-local method, source mass, physical temperature, and the already-observable unprotected-hand thermal blocker; the catalog, previous option's food-value/start, direct gathering start, and carried-capacity preflight reject dead players with typed `PlayerDead` before reading obsolete local resource custody, while logistics-only fixtures remain queryable; explicit gathered-source gestures and unselected empty-hand use report unsafe heat on the control input frame without queuing an invalid slow-boundary action; `PlayerSurfaceGatheringOption::food_value` binds the current surface revision and exact-local resource, excludes non-food, impure or consumption-temperature-unsafe sources using the same survival-owned food eligibility as forage scent and resident feeding, and otherwise gives direct-batch energy, food category, hydration tendency, **current actual freshness** from physical source history, and an authored fresh ambient shelf-life baseline (not the source's remaining life or a carrying-capacity guarantee). `validate_start_player_surface_gathering` derives carried custody for deliberate hand gathering and rejects both loose drops and natural opportunities hotter than the same 353.15 K handling limit before player-work admission or inbound inventory reservation; trusted-load validation also rejects in-flight hand gathering if the source's persisted temperature violates that same bound. Empty-hand use counts physical sources before method choices, rejects competing sources, drinks or methods, and caps batches to free carried space; when a real drink is actionable, only gathering options admitted by the canonical work validator compete with it, including revision, storage-profile and resource-budget checks. Explicit and contextual gathering preflight inbound capacity on the input frame instead of buffering known failures. Due buffered work rechecks current capacity. Drops exclude natural opportunities | `advance_tick` atomically depletes deliberate gathering into reserved inventory; control ticks transfer up to current carried capacity from one local `Drop` only when its temperature is at most the existing 353.15 K unprotected hand-assembly limit, leaving hotter parcels untouched and any capacity-limited remainder conserved under the same surface identity. Ineligible hot-only drops do not force 20 Hz stepping during neutral slow-tick advancement. An active hand-gathering job protects its exact surface source from scout relocation, splitting, foraging and tool abrasion, as well as protecting loose-drop sources from automatic player pickup, without blocking unrelated parcels; if its completion will leave potentially pickable matter, neutral fast-forward conservatively requires control stepping so post-completion pickup is not silently skipped. A surface-owned, ID-ordered per-position index makes local lookup independent of total historical resources; creation, relocation, and depletion maintain it. A second derived perennial-ID index limits regional fruit senescence and regrowth to rooted patches, including depleted roots, rather than scanning unrelated drops and old resources; a contiguous rooted-record view beside it makes that regional walk a sequential pass over only rooted patches instead of one map lookup per id, and derived-index validation requires it to equal the authoritative rooted records. Trusted load rebuilds both indexes from persisted records. Generated opportunities never auto-pick |
| Geological knowledge | prospecting methods plus hidden finite geology | `AppState::geological_knowledge()`, `assess_geological_knowledge`, knowledge map, `player_prospecting_options` region-scoped technique catalog | player/evaluator selects from authored footprint, evidence quality, projected work cost, accepted instrument definitions, and exact-local usable instruments; field prospecting authorization still revalidates runtime state | `validate_start_field_prospecting` -> tick records observations |
| Mining | `MiningRegistry` methods and physical hardness/tool constraints | `AppState::mining()` plus acquired geological knowledge; hidden `GeologyState` is not public | `resolve_mining_target` binds localized evidence and the best acquired physical hardness band when present | `validate_start_mining` uses acquired conservative hardness when present; unsampled localized attempts use hidden hardness only for opaque tool-sufficiency admission -> tick automatically lands ordinary output and exposes `TickOutcome::mining_output()`; physically blocked output remains internal recovery custody and retries on later ticks |
| Production | `ProductionRegistry`, `ProcessDefinition` | `AppState::production()`, job records, reservations/occupancy | operation-specific resolvers produce `ProcessResolution` / `Resolved*` | ordinary player execution uses `validate_start_player_process*` to require complete player admission, settled fixed footing, free player attention, and exact-local endpoint/resource access before capability-level `validate_start_process*`; commit rechecks the shared attention snapshot including terrain and structural revisions, without reserving ongoing player attention for unattended jobs; controlled capability probes may enter `validate_start_process*` directly -> tick completion |
| Equipment | `EquipmentRegistry`, capability/maintenance/upgrade profiles | `AppState::equipment()`, equipment records; `AppState::available_local_equipment()` resolves stationary or player-carried equipment at the actor voxel | `resolve_equipment_provider`, `resolve_equipment_maintenance` | `validate_pickup_equipment` / `validate_drop_equipment` move portable equipment between stationary logistics custody and the physiology-sized player carrying envelope; direct control composes the same drop validator for the active carried selection and exposes success/rejection without another custody path; assembly, upgrade, disassembly, and mount/unmount/relocate remain owner-level capability boundaries for controlled setup; once ordinary player admission exists they bind the living survival snapshot before mutation; mass-changing upgrade/disassembly and structural mounting require carried equipment to be dropped first; maintenance additionally reserves timed player work |
| Player labor | `LaborRegistry`, manual-power/prospecting/structural-construction definitions | `AppState::player_work()` | `project_manual_power` projects immutable future provider/store physics; `assess_manual_power_energy_envelope` and `assess_manual_power_destination_target` bind current provider/store state for exact read-only generation and post-work stored-energy planning; structural construction derives duration from exact member mass; runtime owner commands still own authorization, attention, survival budget, and revisions | manual power/prospecting/manual production/structural-construction commands -> tick; attention lifecycle is crate-owned |
| Player admission | survival physiology plus root survival/logistics/inventory/world owners | pre-admission owner state only | `validate_admit_player` binds authored full reserves, fixed-point body placement, collision-free current world state, and physiology-sized carried capacity against one snapshot | `ValidatedPlayerAdmission::commit` prechecks survival/logistics/inventory/world freshness, then establishes survival, body state, and carried inventory custody atomically; controlled spatial-proxy fixtures may seed survival without claiming locality |
| Survival | `SurvivalRegistry`, physiology, food/drink definitions | `AppState::survival()`, `assess_survival`, `assess_food_freshness`, `assess_player_resting_provision_runway` (living-player conditional hunger/thirst warnings at basal rates, unavailable during scheduled intake), and `assess_player_unheated_comfort_runway` (living-player current overhead cover plus conditional open/roofed runways, unknown cover unresolved) | consumption validators derive bounded direct intake and physiological schedule; selected-lot/stack food and selected-vessel drink target adapters reject terminal player vitality with canonical typed `PlayerDead` errors before reserve-satisfied `Ok(None)` projections, including through default full-use gestures; `validate_eat_stack_to_full` resolves one revision-bound projected food cohort to private lot slices | `validate_eat` / `validate_drink` -> tick; ordinary initialization is owned by `validate_admit_player`, while survival-only initialization is fixture-scoped |
| Energy | `EnergyRegistry`, store definitions, carrier/power contracts | `AppState::energy()`, store records, explicit energy accounting | process/manual-power resolvers use `validate_energy_supply` / `validate_energy_sink` as part of their plan | assembly/upgrade/disassembly remain owner-level capability boundaries for controlled setup; once ordinary player admission exists they bind the living survival snapshot before mutation; reserved consumption/release and passive loss apply through canonical owners/tick |
| Fluids | `FluidRegistry`, fluid definitions | `AppState::fluid()`, store records, fluid accounting | consumers validate exact egress internally; no generic routing planner exists | support validators and canonical consumers; same-voxel thermal decant, vertical gravity feed, and carried-jar terrace pours exist, routed pumping/chemical mixing absent |
| Structures | `StructuralRegistry`, profiles and geometry plus `LaborRegistry` hand-setting method | `AppState::structures()`, `analyze_structure`, `StructuralAssessment` | owner-specific support/load validation plans final aggregate load; the two-step plan/start API remains available, while stack-facing player actions compose one revision-bound carried or exact-local unmounted supply stack with either reachable grounded geometry or a non-empty stable set of face-contacting active supports and precheck planning, exact materialization, survival/attention, and timed work before mutation | support/load commits through inventory/equipment/fluid/structural owners; atomic stack construction from carried or exact-local unmounted storage inserts the inert member, embodies exact matter, and starts hand-setting only after all prechecks succeed. Locality and inventory revisions are prechecked at commitment; mounted supply stockpiles remain excluded because atomic new-member placement does not yet include their support-load mutation. Structural construction/dismantling uses the same authored eye-to-target interaction-reach envelope as familiar first-person targeting, still rejects body overlap, and does not grant remote world access. Supported framing establishes every validated support edge in the same plan revision, so unsupported non-grounded state is never exposed; in-progress supported work survives trusted save/load and remains Planned/non-load-bearing. At completion it activates only if at least one linked support is still Active; if every retained support has failed, hand-setting ends without activation, while the exactly embodied material remains in a Planned member for ordinary player dismantling and recovery. One failed post in a multi-supported plan does not invalidate an otherwise active support. Selected logs place ordinary framing; selected boards may place one 1 m² × 10 mm, 6.5 kg supported timber cover panel from the same ray/stack path. Exact-cell construction also admits the same panel directly over a solid terrain foundation when no structural support is selected. Both use the existing full-cell collision approximation, timed materialization, and ordinary dismantling; contextual terrain use of boards still selects fuelwood-rack placement. Local member support choices also permit immediate linking and detachment of existing face contacts when both members are within the actor's interaction reach, the supported member is active and non-grounded, and player attention is free. New support requires an active bearing member. Safe load-path reconfiguration rejects cycles and any proposed new damage. A separate explicit collapse choice for a damaging detachment authorizes the canonical synchronous damage cascade only when the current prediction exactly matches the observed warning. Stale choices are rejected before a single revision commits. Failed members retain their location and embodied matter; ordinary timed dismantling still requires cleared dependencies and external loads. This is not falling-debris motion. Redundant members can also be freed without moving members or creating joint matter. Load analysis still uses the existing axial model; broader panel families/joints, plate bending, and general terrain-support physics remain absent. |
| Initial wilderness generation | surface-resource records, fluid-store records, logistics locations/opening-access edges, one kobold colony patrol, and `WorldGenerationSeed` as explicit fresh-world input rather than persisted random state | adjacent resource and drink projections expose only opening-edge immediate-neighbor opportunity, while `available_nearby_kobold_scouts` exposes scout position, noticed-drop history, and any presently carried parcel's material/mass only within two voxels of the admitted player through unobstructed authoritative terrain; opaque generated blocks and missing block truth conceal the scout, including diagonal corner occlusion; exact surface mass and fluid volume remain exact-local | `validate_generate_initial_wilderness` derives a bounded six-edge horizontal opportunity graph: forage and a water branch lead to a work junction with stone and timber leaves; a scout den on one leaf begins moving after 180 slow ticks (10.8 minutes), thereafter stepping every five slow ticks (18 seconds), via the junction toward the other leaf | commit prechecks surface, fluid, logistics, and pristine kobold state before establishing custody, locations, traversal, and colony. Movement uses persisted route edges, and on generated terrain both the departure cell and destination must retain a solid floor and two-block air clearance. An opening scout or watchman stranded by subsequent excavation stays at its actual cell until the supporting floor returns, rather than walking through unsupported air or losing carried custody; den food-disposal and expendable-cache eviction also require supported source footing, preserving exact den custody until the floor is restored. Generated-terrain scout hydration and scheduled den feeding likewise require the resident's physical source footing before their finite water or food custody is consumed; a missed meal still advances its original deadline and records hunger, while unmet water remains due until a supported visit resumes. On generated terrain, optional junction metal-pry fitting and mobilized ground-stockpile raids likewise require an actually supported scout at the source cell: undermining a worksite prevents progress and inventory extraction until support returns; ungenerated authored routes retain graph-only movement and close-contact retreat. An obstructed first step keeps a scout at the den, while an outbound scout already away from home turns back over the preceding authored edge if its next destination loses standing clearance or becomes brightly lit; blocked retreat paths still halt physical movement. The local committed step can disclose a barrier-induced turn without exposing any remote position. Any positive exposed loose parcel can induce an early return when den capacity remains; a portable parcel at most 1 kg and fitting the den moves whole, while larger piles are split into at most 250 g daughter parcels at one physically adjacent return step. At the same detour distance, a whole parcel that fits the den takes priority over one requiring a split; food-form matter then precedes inert cargo within each transfer-cost tier, with stable surface identity breaking ties. A reachable one-edge nonfood detour still takes precedence over a farther food cache. A bulky pile can attract an adjacent detour, but the scout must physically reach that source before splitting any portion. Along its return the scout moves at most one parcel per step through the canonical surface owner, preserving ID, mass, composition, provenance, age, and recovery through ordinary pickup. Splitting a larger Drop also uses the canonical surface owner: two reserved revisions create one source-derived daughter parcel at the adjacent destination and subtract the exact mass from the original ID, leaving both lots recoverable and without duplicating matter. A living player within one horizontal voxel of the scout forces it toward the den without new theft and makes it abandon any already-carried parcel at its present location, even if its retreat path is blocked. Either this encounter or local bright firelight establishes a persisted 40-slow-tick caution period, refreshed on further danger, during which the scout stays in the den rather than immediately renewing its outbound patrol. Caution expires and ordinary scavenging resumes even if the player left; local scout sightings expose wary behavior without leaking the deadline or remote position. This provides a noncombat defense without revealing remote patrol events. One persisted parcel ID connects consecutive steps; trusted load checks route and surface custody even after legitimate player interception. A hungry scout encountering newly edible local food on its return may exchange its already-dragged inert parcel for one fitting loose food parcel, a conserved split of an oversized food drop, or a ready finite forage opportunity. The inert parcel stays at the exact intermediate cell for normal player pickup; the food is transported only across each actually traversed route edge, and a failed food transfer continues the old inert haul instead of dropping it invisibly. Food substitution adds no independent scouting clock or teleportation. Arrival at the den releases the carried parcel into local surface custody. In the absence of portable drops or a nearby living player, the scout takes up to 100 g from one finite, fresh, edible, temperature-safe food opportunity on an adjacent return leg. Freshness is assessed from the source's actual ambient-storage history at the authoritative scout step; an expiring patch is rechecked when the scout arrives, not reserved as loot. Junction forage produces a source-derived loose parcel directly at the den. Once junction food is exhausted or no longer edible, and the persisted forage cooldown permits, the scout can seek a fresh finite food opportunity one or two authorized edges beyond the junction. One-edge forage produces a conserved loose parcel at the junction; a two-edge goal is rechecked for freshness on arrival, then on the real return step yields one parcel at its adjacent intermediate cell, which is hauled through the junction and home without teleportation. A source that spoils or disappears before arrival cancels the last leg without harvest. Existing portable edible loot retains priority over wild foraging, while an already-carried inert parcel is displaced only by a successful food transfer for a hungry scout. When hungry and searching for edible loose food, the scout prefers a complete recoverable ration over any partial ration, then the largest recoverable partial serving when no complete ration fits. Intact cargo wins at equal ration value, and shorter routes win when these food priorities are equal. The return-edge transfer and bounded route comparison use this ordering, including when den capacity limits every available serving. Ordinary mixed scrap remains distance-first until a physical scout report unlocks the separate manufactured-copper salvage priority. The scout checks its chosen far target again on arriving at the intermediate cell: it continues only while that source remains recoverable, locally visible, physically clear, unlit and unguarded, and no higher-priority local pickup or ready meal has appeared. An intermediate full ration from one bounded split shortens a planned distant bulk raid, but does not defeat an intact distant serving whose transfer requires no split. A hungry scout recognizes a fresh intermediate wild-forage opportunity on this real step and can harvest it during its homeward return; forage on its persisted cooldown cannot redirect the raid. The informed scout retains a farther whole precision-copper goal over newly exposed ordinary stone, while a nearer intact precision part can shorten the trip. Player interception or spoilage reopens nearby split scavenging without a phantom delivery or new route memory. Live light, terrain, player occupancy, and finite den space gate the diversion. The bounded search checks position-indexed local resources for usable loot before evaluating more expensive lighting and clearance along eligible routes; stale world-resource history is not scanned. Logistics keeps the strictly ordered persisted undirected opening-access edges as its sole route authority and derives a nonpersisted voxel-to-neighbor adjacency index. Generated opening commits and test-edge fixtures update the index; trusted load rebuilds and validates it. Scout one-/two-edge searches thus enumerate only adjacent cells in stable coordinate order, not every distant traversable edge, while topology and save schema remain unchanged. A nearby guarded patch cannot be harvested. Source depletion and new loose custody are reserved as one conserved surface transaction, including material profile, provenance, and ambient storage age; a persisted next-forage deadline enforces a minimum 100 slow ticks (six minutes) between successful catches. The den has 500 g of physical staging space measured from all available `Drop` matter at its voxel, including player-created parcels. Resident feeding checks only the den's position-indexed local drops on the existing five-tick scout schedule: every 400 slow ticks (24 physical minutes), a scout at home and unthreatened may eat up to 20 g of fresh, edible, temperature-safe food. A whole locally available serving sufficient to finish the current ration takes precedence over smaller food fragments. An insufficient serving remains a real consumed amount and accumulates toward the same 20 g ration across separate physical home visits; the resident stays hungry only until those portions total 20 g. The scout takes at most the remaining required amount from any later larger parcel, preserving surplus in local surface custody. This bounded partial-ration credit is required persisted colony state (0 g when fed, strictly less than 20 g while hungry), validated on trusted load. This field is required, and earlier save shapes are rejected rather than silently defaulted or upgraded. It never changes the original 400-tick meal clock or backlogs missed scheduled meals. Consumed material leaves finite surface custody through its canonical depletion operation and enters the colony-owned, material-keyed terminal consumption ledger, included in world matter accounting. Kobold progress response is grounded in an actually sighted mechanical/electrical energy store (including a discharged installation) or a stationary equipment definition requiring structural support, even before that equipment is powered or mounted. Both types use logistics-owned local spatial indexes, the existing two-voxel block-occluded sightline, and the sparse scout clock. Carried tools, unlocated machinery, campfire heat, and unseen distant industry cannot mobilize a colony. The first witnessed tick remains pending, with the scout carrying the information on its real patrol; only a completed movement ending at the den commits the separately persisted mobilization report. An occupied or blocked den route delays mobilization, including any upgraded work. While recent physical tracks survive, trusted load also checks the report timestamp against the actual final edge into the den. After reporting, the mobilized scout takes up to 500 g rather than 250 g of a real split salvage parcel, or forages up to 200 g rather than 100 g on a 50-tick instead of 100-tick recovery interval, still bounded by its carry limit and 500 g den. The reported industrial knowledge also changes route priorities: a fed or food-unsuccessful scout seeks exposed, manufactured copper windings and other precision copper parts at an indexed adjacent or two-edge branch before generic stone scraps, even when the copper is one edge farther. The informed scout considers the patrol junction itself and one or two further route edges, preferring an intact precision component over splitting a nearer oversized precision pile and the shorter return route when transfer costs are equal. A junction target uses the ordinary homeward edge without recording a detour. Den care surveys the same observed salvage sites once: existing space for any intact component prevents unnecessary eviction, and the smallest intact component determines which real release can fit a whole part. These remembered servant-era priorities are not a remote inventory scan: local and far targets must have actual available loose custody, fit the finite den or be split at the source, and pass real route, terrain-occluded sightline, lighting, and player-clearance checks. The scout still rechecks a far goal before arrival and carries the same source ID through every return leg. A player who recovers the copper through ordinary pickup can interrupt the attempted raid and leave the scout to scavenge less valuable loose matter. After reporting, a den without enough room for an intact locally visible precision copper part can release one lower-value inert drop on an ordinary 400-tick, meal-less den-care deadline; already adequate free capacity never triggers eviction. The homebound scout cannot assume the future view from the junction: only locally sighted, reachable, unguarded and unlit salvage justifies a release. Once it actually reaches the junction, the same indexed two-edge search may find distant copper. Among expendable den parcels, the scout includes existing free space and the finite 500 g cache limit when selecting the smallest release that can fit a whole visible precision component; when no release can fit one it frees the largest possible space for a physical split. Clearance uses the real den-junction relocation operation and preserves the released parcel's exact mass, ID and player recoverability. Food and already manufactured copper are never sacrificed for that salvage exchange; spoil disposal and reachable edible food take precedence. At the next junction step the informed scout ignores its own ejected inert cache while the high-value target remains accessible, then physically brings that target home. If the target disappears, regular scavenging resumes rather than inventing replacement cargo. No extra decision deadline or historical-world scan is added. These adaptations change finite acquisition, not inventory custody, illumination avoidance, or physical route authority. The same opening colony contains a second resident watchman sheltering at its den from world generation, locally visible through the same two-voxel terrain-occluded sightline even before its first funded watch; no one is spawned by mobilization. It witnesses nearby living intruders while home as well as when deployed, retains an undelivered alarm when the scout is away, and warns only when both residents physically meet at the den. A delivered warning makes the scout cautious even without a mobilization report or watch ration, but can order a later outer picket only after the colony has both reported industry and already funded an actual watch. After the scout's den report, and only with an actual unguarded and unlit den-junction edge, this resident can consume one full 20 g fresh local meal and walk one real edge to watch the junction. Scout feeding has first claim: an overdue hungry scout still returning from a far raid reserves available den food, even when not physically home yet. A guard seeing a living intruder from its den at the edge of the same two-voxel sightline stays home with its unspent ration; a visitor beyond sight or concealed behind terrain does not suppress departure. Once that player withdraws, the watch can launch on the ordinary five-tick cadence. Already deployed guards still use close-range danger and their physical return route. It remains for at most twenty slow ticks before attempting a physical retreat, withdrawing sooner from nearby living player pressure or bright light; an occupied den prevents its return rather than teleporting it. One finite meal funds one sortie and a minimum 100-tick recuperation window. Underfed or scout-hungry dens, visibly threatened homes, blocked routes, and mere unreported machinery sighting yield no new patrol. The watchman has independently persisted deployment, cooldown, pending alarm, next outer-picket order, physical route-leg state and its own eight-entry recent directional trail; it neither duplicates the scout's movable cargo nor rewrites the scout's twelve-entry track history. A player warning delivered after both industrial mobilization and a prior ration-funded watch also authorizes one later two-edge picket beyond the junction, subject to the same full 20 g food ration and 100-tick recovery. The next patrol moves den to junction, then out to its authored outer tip, then back through the junction and den by real five-tick movement legs; waiting for occupied, lit or guarded cells neither teleports the watcher nor claims its unvisited tip. A successful outward tip visit consumes the pending order, while food shortages, the player or the scout blocking the outer route, and early retreats leave the unused order intact. The outer post is not reached on a routine or merely industrial-alerted watch. Outbound and return positions remain distinct from the independently moving scavenging scout. The watchman physically reserves whichever junction or outer-tip cell it actually occupies: the scout waits or retreats rather than overlapping, and the guard waits for an open next edge. A deployed guard that actually sees a nearby living player through the same block-aware local line of sight retains a warning and tries to retreat to the den. Only with the scout also physically at home does the warning extend its existing forty-tick caution deadline; a player-occupied den blocks the return and leaves the warning pending rather than being telepathically shared. Scout movement back to the den can deliver a pending warning once both residents reunite. Light deters the guard without fabricating a witnessed player. Local sightings can show a guard carrying an undelivered warning. The local sightings query distinguishes Scout and Watchman roles, including the sheltered resident before its first funded sortie; all sightings still require authoritative local line of sight. The existing local track observer returns real scout and watchman departures, each with its originating role; walking or fleeing watch traces are appended only on completed, adjacent, light-safe and unblocked movement, not while standing guard or planning a blocked retreat. Watchman spoor follows den-junction-tip edges only, uses a separate eight-entry ring and fades after 120 ticks without global cleanup. Trusted load checks owner role, chronological continuity, saved current position, canonical edge, legal activity kind, recent schedule and a mobilization report before any watchman trace; remote observer queries disclose neither resident's route. Saved watch times are strictly checked for schedule, mobilization-order and expiry envelope. Older save shapes are rejected. Further recruits, expanding populations, lethal or ranged combat, master species, resident equipment, and long-range alarms are not implemented. Missed or partial meals keep the resident hungry until a complete cumulative 20 g ration has actually been eaten: it prioritizes reachable fresh food parcels and foraging patches over inert caches, while normal scavenging continues when fed or no reachable food exists. The actual local return-cell choice suppresses inert hauling only if fresh edible food can be gathered or moved there; in the absence of local provisions, even a hungry scout can carry real exposed inert cargo. This also prevents re-hoarding a just-cleared stone cache instead of harvesting reachable den provisions. An unattended fresh junction patch can turn a hungry scout home early rather than sending it to an inert cache. If it returns with food between regular meal deadlines, it consumes up to the still-missing portion of its current ration on the next five-tick scout step at the den without advancing the original meal clock or backlogging missed servings. Spoiled food is not eligible for future scout raids; on a scheduled meal tick or later five-tick hungry home visit, the scout may carry one spoiled parcel onto its actual adjacent junction, only if the scout is not sheltering warily, the parcel meets its carry limit, and the edge is free of player, deployed sentry and bright light. That parcel keeps its original identity, mass, provenance, and aging, remains recoverable, and is not rehoarded. On a scheduled meal tick or a subsequent five-tick hungry home visit, a scout whose den lacks room for its next locally accessible meal may release one inert portable parcel onto the real den-junction edge, even when the cache is slightly below its 500 g limit or the resident just consumed a partial serving, but only for fresh food visible from the den at the junction or an adjacent traversable, unlit and unguarded branch that can currently be collected: wild opportunities require an expired forage cooldown, while loose edible parcels do not. The scout sizes its shortage to the lesser of the fresh source mass and the still-unmet portion of its 20 g ration, including food just eaten on that home visit, then subtracts actual free den capacity. A partial serving that already opens enough room for the remaining meal never triggers a pointless raw-stock eviction. It prefers a sufficient physical release, protects working alarm components and manufactured precision copper when alternatives exist, then minimizes sufficient released mass or maximizes progress when none suffices. An oversized pile contributes only one real split batch to the release estimate, and an intact transfer wins a tie rather than an ineffective discard. The chosen den parcel must free positive capacity for that food. At home, the scout only anticipates a guarded branch when it can actually see the player from the den; a guard visible only from the junction affects the next physical scouting step. This action respects standing clearance, player and sentry occupation, and the current light field; the original parcel retains its source ID, full mass, aging and provenance, stays player-recoverable, and is not counted as newly discovered player loot on that step. Empty, occluded, guarded or blocked food branches and food already fitting in the den's free space do not trigger clearing; industry-driven cache clearing still requires the scheduled meal deadline, and the regular meal clock remains unchanged. Eating, disposing of spoiled food or clearing inert cargo frees capacity for further physical forage, while remote stockpiles remain private and untouched; nearby witnessed den care emits a local event. The meal deadline, hunger state, first witnessed-machinery time, delivered mobilization report time, consumption ledger, and bounded scout activity traces are persisted and validated; save schema 115 rejects older shapes. The scout will not take cargo that cannot fit; a den filled during a return trip forces the scout to leave the original parcel at its last reachable location. Foraged food is truncated to remaining den space; a full den halts further source depletion without consuming cooldown. Player recovery through normal local automatic pickup frees space and permits later forage. Guarding the source physically obstructs access, and the loot is recoverable with ordinary pickup. The same scout movement uses `assess_local_illumination`: approaching a cell at light level 3 or more turns an already-outbound scout home, while an already-illuminated scout retreats toward its den and relinquishes existing dragged matter. A bright blocked outbound destination also refreshes its forty-tick caution if the scout can retreat. Block-aware occlusion and dynamically fading combustion energy therefore make a player-built, fueled campfire a temporary alternative to standing guard; no durable light or enemy-vision state is invented, and fading brightness eventually admits return foraging. From the junction, a scout first searches adjacent authored traversal edges for positive unattended loose matter while den space remains; failing that it may plan one further edge toward another recoverable camp cache. Two-edge drops, food patches, and inherited precision salvage must be visible from the junction through the current generated terrain, rather than inferred through opaque corners; clearing a blockage can expose a new real option on the next patrol without a remote knowledge store. Both paths carry portable parcels whole or split bulky piles at the visited source. Search visits only traversable neighboring cells and their available loose resources, never scans all historical world resources. Within either reachable distance tier a whole den-fitting parcel is preferred before split-required piles, then food precedes inert matter, with stable source ID resolving ties; an admissible unlit, physically clear intermediate branch is retained as an explicit route leg. The authored outer patrol stop remains immutable. Within equal route distance and transfer cost, edible loose parcels precede inert parcels, with stable surface-resource identity breaking ties; the destination must also have standing clearance, no living-player occupancy, and illumination below the deterrent threshold. Only a successfully moved step starts the separately persisted detour, including an optional second destination; before traversing the final edge the scout rechecks for positive available loose matter and remaining den capacity. Player pickup or new hoard occupancy cancels an obsolete two-edge raid, returning the scout one physical cell at a time instead of entering an empty cache. The local movement event distinguishes such a cancellation without exposing remote plans. The scout otherwise reaches step three and returns cell by cell with the same source parcel, clearing the plan at the den and restoring the authored patrol. The same player, terrain, illumination and den-capacity gates apply at each leg; bulky distant piles require source-local splitting and cannot bypass the finite carry or den limits. Trusted load rejects missing, untraversable, or cursor-inconsistent two-edge detours; required goal and caution fields are persisted without legacy migration. Trusted load checks nonempty caution deadlines for five-tick alignment, earliest possible encounter and no more than 40 ticks beyond current authoritative time. A nearby player can still scare the scout off before it lifts the parcel. Both public sighting queries and committed movement-event visibility use the same two-voxel opaque-block-aware sightline check: face-center paths cannot pass through full rock, diagonal corners must have both intervening voxels transparent, and absent generated terrain fails closed. Authored graph-only fixture worlds without generated voxels retain distance-based local sighting. Remote or occluded steps do not emit a player event. This is a bounded two-edge graph search rather than general pathfinding, combat, pursuit, ecology, hydrology, or unrestricted remote discovery |
| Manual crafting overlay | `CraftingRegistry`, manual craft definitions, optional-or-required equipment profile | inventory, survival, authored craft definitions, optional equipment instance; `player_manual_craft_options` projects carried recipe/batch availability. Manual/powered crafting and equipment assembly, upgrade, maintenance, and energy-store upgrade catalogs require the shared player observation liveness gate before reading material availability: dead players receive typed `PlayerDead` rather than obsolete corpse-inventory options; logistics-only capability fixtures without a survival actor remain queryable | `project_manual_craft_hand_work` projects authored fallback duration; ordinary durable recipe inputs are resolved privately from carried custody while freshness-sensitive inputs require one explicit revision-bound `MaterialStackProjection`; `resolve_manual_craft` remains exact matter/equipment physics authority | `validate_start_player_manual_craft` / `_from_stack` compose familiar recipe + amount + optional tool into in-place `validate_start_manual_craft` -> equipment-reserving production job + player work -> tick |
| Powered crafting overlay | `CraftingRegistry`, `PoweredCraftDefinition` referencing one manual material transform, required MassFlow capability, carrier, specific energy, and wear | inventory, equipment, energy, production state; referenced manual transform remains material/yield authority | `resolve_powered_craft` binds exact selected matter, reuses the referenced transform's batch/output construction, resolves condition-adjusted machine throughput, and validates finite carrier-compatible stored work | ordinary starts use `validate_start_powered_craft`, which requires a living fully admitted player and exact-local access to both stockpiles, the machine, and the energy store before creating a production job with reserved equipment/energy and no player-work claim; capability-only evidence resolves first and enters generic production admission directly -> tick |
| Ore-processing overlay | `OreProcessingRegistry`, manual/powered process profiles | inventory, equipment, energy, production state | `assess_powered_ore_mass_envelope` for one-batch current scale bounds; `project_powered_ore_order` for bounded replenished-work orders with carried wear and optional critical-band service; `resolve_comminution_process`, `resolve_screening_process`, `resolve_constituent_separation_process` for exact selected-lot legality; manual counterparts preserve an equipment-free fallback and may bind one authored condition-adjusted MassFlow tool/workstation | ordinary powered resolutions enter player-authorized `validate_start_player_process*`; capability-only evidence may enter generic production admission; manual start validators bind player work and reserve optional equipment through the same production job |
| Thermal overlay | `ThermalRegistry`, heating/melting/casting definitions | inventory, equipment, energy, production state | `assess_melting_lot_mass_envelope` and `assess_casting_lot_mass_envelope` for current homogeneous-lot scale bounds; `resolve_sensible_heating_process`, `resolve_melting_process`, `resolve_casting_process` for exact selected-lot legality | ordinary resolved work enters player-authorized `validate_start_player_process*`; capability-only evidence may enter generic production admission; tick applies outputs, wear, and energy consequences |
| Conservation/accounting | authored material/fluid/energy properties | `calculate_matter_accounting`, `calculate_fluid_volume_accounting`, `calculate_explicit_energy_accounting` | read-only reconciliation only | none; accounting never mutates or authorizes custody |
| Persistence | current save schema + registry schema | `SaveEnvelope` for output, decoded `LoadedSaveEnvelope` before trust | exact-version admission plus deterministic index rebuild/graph validation | `LoadedSaveEnvelope::into_state`; adapters own bytes/storage, not state promotion |
| Presentation definitions | texture/shader registries and authored assets | immutable definition access and deterministic bake/assembly results | deterministic renderer-neutral assembly | graphics resources/frame effects belong to adapters, outside `AppState` |

### Local kobold activity signs

An actually moved scout leaves a directional sign at its departed voxel on the existing
five-tick activity deadline: ordinary footsteps, carried-parcel scuffs, finite foraging disturbance,
or flight tracks. `KoboldColony` retains at most twelve strictly time-ordered signs with adjacent
real traversal endpoints. Trusted load checks schedule alignment, edge presence and the colony's
two-edge local travel envelope. No material is minted, moved, or destroyed by a trace.
`available_nearby_kobold_tracks` exposes only signs within the admitted player's two-voxel,
block-occluded sightline. Signs older than 120 slow ticks fade on observation with no per-tick
cleanup or map-wide scans. Their departure direction can lead toward a den but never grants
a current remote scout location, cargo manifest, or hidden resource inventory.

`available_nearby_kobold_footfalls` also derives short-lived auditory clues
from those same authoritative scout/watchman step records and the scout's
persisted water intake, distinguishing walking, hauling, foraging, splashing
and flight without exposing a hidden resident position or route. Movement
scuffs originate at the actual arrival cell; foraging and drinking originate
at the source cell where food or water was taken before that movement.
A real step after foraging or drinking has both arrival-cell footsteps and
source-cell activity, so a listener outside the shorter action-sound radius
can still hear the departing resident. A drink while hauling likewise remains
a separate splash instead of being lost under the hauling trail; an immobile
drink is audible without fabricating footsteps. A partial water serving records
its latest real intake independently of the completed-ration deadline, so
drinking while stationary or hauling is audible even before the full need is
met. Trusted load requires that unfinished intake time to agree with the
credited water, due time and actual scout cadence; completing the ration
clears the unfinished timestamp. The real intake time prevents
duplicates when the track already records that splash. Sound follows bounded
face-connected air corridors, not rock, standing trunks, built walls or
unknown generated terrain. Only events up to two slow ticks old can be
queried. Distinct kinds can share an original tick, so an audio adapter must
not deduplicate solely by timestamp. The scout likewise reacts to actual
grounded sprint-speed player movement audible from its current position, not
to remote player coordinates or stationary intent. Outdoor regional gusts
reduce footfall and running-hearing distance using source-local airflow at
the actual event time. Even under open sky, a windward wall or trunk blocks
wind at the sheltered source cell; it still needs a clear upwind air inlet.
Beneath a roof that inlet must also see the sky. An actual windbreak or
extended roof prevents that inlet, so sheltered caverns retain their
unmuffled sound path. Player wind cooling samples the actual foot and
stance-dependent eye voxels, including when airborne, against the same
physical-air rule used by footfalls and scent. The forage scent query uses the local available-resource index to identify fresh scent-emitting positions, skips air traversal when none exist, and prunes sparse-source routes whose remaining step budget cannot reach any unevaluated source even at Manhattan distance. Breadth-first traversal still tests physical air and evaluates each source at its shortest open route; resolved positions no longer extend the search. Dense source sets and unrepresentable coordinate boxes use the unrestricted bounded search. Local diffusion requires no source wind lookup, and obstructed cells are tested at most once per traversal. Missing terrain proves neither
an open airflow path nor a windbreak: sound and scent require confirmed airflow,
while thermal cooling grants protection only for confirmed obstruction.
Regional precipitation uses an independent slice of the existing twelve-minute front hash. Spring has four wet rolls out of sixteen, summer two, autumn and winter three. Wet air at or below freezing is snow; warmer roll zero is a downpour, otherwise rain. Falling rain, downpour and snow add up to 200,000, 400,000 and 150,000 ppm of cooling respectively, tapering to zero at 22 C and capped with total cooling at 2,500,000 ppm. Confirmed opaque overhead cover removes the precipitation surcharge, independent of lateral wind shelter. Seasonal living crowns intercept 10% per level of existing diffuse shade, capped at 60%, conservatively using the least shaded column over the entire body footprint at head clearance. This attenuates body wetting and the precipitation surcharge, not ambient temperature, wind, sky opening or collectible rainfall. The next settled survival tick and the actual conditional runway share this rule; hypothetical open/covered runways retain zero/full interception. Precipitation is derived; the player retains a normalized, persisted dampness index (not a volume owner). At each 3.6-second settlement, prior dampness increases generated-air cooling by up to 20% (bounded with the weather demand); exposed rain/downpour/snow add 1,000/2,500/500 ppm respectively, dry conditions subtract 1,500 ppm, and actual local heat subtracts up to another 4,500 ppm proportional to the survival heat threshold. Saturation is 0 to 1,000,000 ppm. Cover stops incoming moisture but does not erase it. The conditional unheated runway settles the bounded dampness transient before using the stationary thermal projection. Cooling and dampness share one precipitation-interception calculation from the same cover and wind samples. The current runway reuses an identical hypothetical open or covered exposure result, and an exactly stationary insulated sleeping state can advance the conditional projection directly to waking without changing the actual simulation clock. Respawn resets dampness; control-rate exertion and injury preserve it. Dampness is required in the current save schema. Opt-in water-vessel collectors intercept rain from the explicit external atmospheric boundary: an ordinary 0.02 m² opening admits at most 100 µL per slow tick in rain (5 mm/h) or 500 µL in downpour (25 mm/h), none in snow or dry air. A dedicated stationary stone rain basin has an effective 0.20 m² opening and ten times those ceilings. Each tick uses final terrain and structure sky exposure, actual grounded vessel custody and the local front temperature. At most one eligible vessel captures per horizontal column, with the wider aperture first and equal apertures ordered by stable store ID; full or thermally incompatible vessels are skipped. The historical receipt bound uses the maximum possible vessel aperture per allocated store ID; the spring pulse retains the ordinary rate. Mixing uses the largest exactly representable partial amount, with no rounding of weighted temperature. Pickup suspends collection; dropping resumes the setting, and dismantling removes it. Natural-water settlement combines capture and spring exchange under one fluid revision. Save schema 145 persists activation timestamps and cumulative admitted rainwater volume, a receipt rather than another fluid owner. Fluid totals increase by explicitly admitted external input. At a twelve-minute boundary, a natural spring that existed for the preceding interval and has confirmed open sky also receives one discrete pulse using the current front's rain rate and temperature. Its separate effective 0.02 m² aperture admits at most 20 mL (rain) or 100 mL (downpour), first to the actual standing-water capacity and then to remaining shallow pore capacity. Empty catchments are eligible; the existing exact exchange moves retained water through the two horizons. Rejected or overflowing rain is not admitted. One fluid revision covers the pulse, jar capture and internal exchange; the shared receipt includes both sources, and spring settlement verifies volume and volume-temperature moment conservation. This is sampled boundary capture, not continuous rainfall integration, general runoff or an atmospheric stock. Exposed spring basins also accumulate a separate frozen water-equivalent reserve of at most 20 mL per snowy front, bounded by basin capacity. Snow is modeled at the melting point with water's reference density and modeled sensible heat, without liquid latent heat. A warm front provides a latent-heat budget of up to 20 mL melt per degree above freezing, capped at 100 mL per front; only the exactly mixable amount admitted to standing water or shallow pores melts. Any rejected amount remains frozen. Roofs prevent new snowfall capture but do not prevent thaw from regional air temperature. The frozen reserve cannot fund drinking, fluid transfers or root uptake. Per-basin cumulative snowfall and current frozen volume establish cumulative melt; water accounting includes the frozen reserve once and reports rainfall and snowfall ingress separately, with latent heat of melt supplied externally. Save schema 146 requires the new fields. No general terrain snow layer, snow compaction, liquid freezing or continuous atmospheric heat transport is modeled.
Portable water jars use exact embodied crock traces and one litre capacity. A
hand-shaped 2400 g stone crock is a pre-kiln alternative to a 1600 g fired
ceramic crock. Pickup reserves the actual body mass plus full water capacity
in the pack (3400 or 2600 g); drop and trusted load derive that reservation
from the same validated body. Both share the existing local water routes, rain
aperture and liquid/temperature constraints. Empty dismantling returns exact
embodied traces. Stone watertightness is a lumped assumption, not a porosity
or fracture simulation. A stationary stone water bank embodies two to ten cool carved stone crock bodies (2.4 kg per litre) in one homogeneous fluid store. It may be assembled at full size or extended by one body at a time from a stationary stone jar. Additive extension preserves the store identity, existing contents, temperature and collection setting; the consumed trace is appended at the current inventory revision. It shares the jar's single collection aperture and transfer rules, cannot enter carried custody, and returns the original traces on empty dismantling. Reduction detaches one litre of capacity with 2.4 kg of body stock in reverse assembly order (splitting a homogeneous trace if necessary), preserving the first body's creation bound. The existing water must fit the reduced capacity and the selected local recovery destination must admit the detached mass. At 1 L the vessel becomes portable again; identity, water and rain collection persist. Loaded-state validation binds capacity to the exact body type and mass, checks initial body provenance against creation, and checks additional traces against the current clock. No separate volume or material owner is introduced. The distinct stationary 4 L rain basin embodies a 4800 g carved stone rain basin body and uses the same store creation, transfer, collection and empty recovery boundaries. Its form determines aperture and capacity without a new persisted setting. It cannot be picked up or resized. The construction recipe transforms 6000 g stone into the body and 1200 g chips; the empty recovered body may be salvaged to stone scrap.
The rule carries distant windborne berry and nut scent, while nearby food
remains smellable through
bounded face-connected air diffusion without revealing source coordinates.
Sheltered food emits only two air steps of local scent; calm but exposed air
can carry it one step farther without a directional plume.
No persistent ventilation network or general acoustic simulation is claimed.

### Opening-resident water need

The opening scout has an independently scheduled drinking need. Its first
60 mL serving becomes due at slow tick 980, after the first meal deadline.
Each real drink schedules a new need from the locally experienced air: normally
800 slow ticks (48 minutes); generated ambient air at/above 25 C reduces this
to 400 (24 minutes), locally reaching gusts at 20-25 C reduce it to 600
(36 minutes), and air below 5 C lengthens it to 1,200 (72 minutes). A roof
or cave shelters gusts only when it blocks the real wind inlet, not the
regional ambient temperature. An ungenerated column retains the baseline,
without inventing a remote weather forecast.
A missed serving stays overdue without awarding virtual hydration. If another
800 slow ticks pass without a real drink, the scout stops starting nonfood
cargo raids, exposed-stockpile theft, remote metal salvage and new tool fitting;
it can still seek water, collect food and deliver existing carried cargo. A
successful physical ration clears that restriction, making water denial a
recoverable alternative to combat. The scout
uses the existing five-tick patrol clock and real local traversal graph to
seek a source one or two edges from its junction. Sight, solid walls,
guarding players, artificial light, resident occupancy, and standing
clearance gate both the journey and its last physical step. Route choice and
mid-route continuation require a positive, temperature-safe serving whose
canonical fluid egress is currently admissible; a physically present but
unwithdrawable nearer vessel does not conceal farther usable water. Route
choice prefers the largest withdrawable serving up to the outstanding ration,
then the normal patrol tip and shorter branches at equal volume. At the actual
source the scout selects the largest admissible local withdrawal, with stable
store identity resolving ties. Each work slot transfers at most the remaining
ration through canonical fluid egress. A partial drink credits only the volume
actually consumed and leaves the deadline overdue. When another usable vessel
remains at the reached cell, the scout reserves its next scheduled work slot
there instead of leaving for optional work or a dry patrol. Threats override
the hold, and depleted or inaccessible vessels do not reserve it. Only the
completed 60 mL ration resets the need. The terminal water ledger is separate
from material consumption and included in whole-world fluid volume accounting.
Trusted load checks the water identity, cumulative full servings and partial
credit, actual intake timestamps, the weather-conditioned interval, the
resulting deadline and locally recorded drinking tracks. A drained store remains empty;
the scout remains in need when no viable source exists. Drinking can leave a
distinctive physical trail and short-lived splashing sound that respects
open passage and player-local observation. There is no free water, teleporting
container, drinking without physical presence, general enemy physiology or
rainfall-derived replenishment.

If a caller needs a surface not shown here, determine whether the missing surface belongs to the canonical owner
or whether the caller is crossing an ownership boundary it does not control.

## Global runtime facts

- `ControlTick` is the persisted high-frequency direct-control/kinematic clock at 20 Hz (50 ms). `SimulationTick` is the persisted slow physical/accounting/calendar clock; exactly 72 control ticks form one 3.6-second simulation quantum. `TickSpan` remains relative slow-simulation duration.
- The built-in calendar maps 24,000 simulation ticks to 86,400 seconds. Calendar acceleration therefore does not define the direct-control timestep. Outdoor skylight follows four integer day phases; perennial crop exposure weights their actual tick durations rather than assuming a valid calendar always divides evenly into quarters. The ripening transfer still draws only from finite root biomass.
- Rate-authored slow physics integrate against the 3.6-second physical simulation quantum. Slow-owned survival, production, mining-job, thermal, storage-age, and similar `TickSpan` schedules remain on that exact accounting clock. Responsive block excavation is an explicit exception: its authored `TickSpan` duration, exertion, and wear are converted to exact `ControlTick` substeps with cumulative rounding that preserves the whole authored total.
- Work scheduled directly in `TickSpan` may be admitted only on an exact control/simulation boundary. Validation tokens that create such slow work bind the exact `ControlTick`, so a validate/commit race across a 50 ms control advance cannot shorten the authored interval. Responsive operations that explicitly convert an authored span to exact control time, currently block excavation, may admit off-boundary while preserving the same physical total.
- Familiar one-shot direct input is not discarded merely because its slow owner cannot admit work on that control sample. Logistics may persist exactly one off-boundary direct-action request while reserving the revision required to clear it. Contextual use stores request tick, current voxel, active selection, and fixed-point view direction; structural break additionally stores the exact targeted member so delayed admission cannot turn into terrain excavation or a replacement-member action. The next slow boundary clears the buffer and re-resolves the canonical action against current owner state; changed locality, selection, or structural target yields a context-change outcome rather than stale authorization. Fresh same-kind boundary input supersedes older buffered intent. A persistable state may contain that buffer only before its due boundary.
- Runtime has no stochastic owner; authoritative results derive from persisted state and explicit inputs.
- The first terrain chunk uses an explicit caller-provided seed/state pair and persists that immutable generation
  profile. Later player-neighborhood demand derives missing chunks from the same identity without ambient RNG or
  caller-retained policy. Initial wilderness generation separately persists distributed opening resources/edges.
- Implemented authoritative physical calculations use checked integer arithmetic, not floating point.
- Dynamic scheduled work persists as explicit records.
- Known due simulation ticks may bound batched caller stepping, but do not authorize skipping intervening canonical control-tick semantics.
- `advance_control_tick` is the high-frequency mutation surface. It advances the control clock and, when the admitted player's current footprint has generated chunk truth, applies the authoritative vertical body step; every 72nd call also executes one complete slow-simulation transaction. `advance_tick` invokes that slow transaction atomically only when no generated-world body requires intervening control steps.
- `advance_neutral_control_span` respects a caller's nonzero control-frame budget: if the next slow boundary fits and the canonical slow-step guard allows it, advance to that boundary with its real outcome; otherwise execute one ordinary control frame. The same guard protects moving bodies, off-boundary work completion, pending direct actions, and other consequential control behavior. Callers observe each boundary before continuing.
- Deliberate cardinal short-ledge climbing is a transient control input. Logistics projects a generated, fixed, reachable face with a clear vertical body sweep and supported horizontal landing at most two metres higher. Continuous climbing samples move at a load-scaled speed and charge load-scaled exertion through the same slow survival settlement as motion. Each sample revalidates contact, clear space and occupancy. The controlled lift stops vertical motion at the ledge height before horizontal transfer; release returns to ordinary gravity without an extra upward impulse at that endpoint. No saved climb mode or extra movement clock exists. The jump-rise bound sums the authored discrete gravity and launch-speed trajectory at the exact carried load, without promising clearance or horizontal reach.
- The slow transaction decides all fallible phase work against one pre-tick snapshot. Its application stage
  prechecks shared-owner revisions before mutation; after the completion transaction succeeds, remaining
  phase applies are infallible and assertion-backed before the clock advances.
- `CURRENT_SAVE_SCHEMA_VERSION` is the only accepted runtime payload shape; `RegistrySchemaVersion`
  binds authored identities and physical definitions. The current schema persists seed-verifiable
  woodland biomass, scout drinking history and consumed-water custody, perennial root and fruit
  budgets, and finite spring catchment water with its exact temperature. Natural spring surface-to-soil
  exchange conserves water volume and explicitly modeled heat. When the preferred weather-front
  batch cannot mix at an exactly representable millikelvin temperature, the spring transfers the
  largest smaller feasible volume rather than abandoning a possible exchange; no fractional heat
  is rounded away. A persisted spring must occupy one
  generator-derived candidate site at its immutable authored capacity, with no second spring in the
  same two-by-two chunk district; subsequent drainage, refill, and terrain changes do not alter its
  original identity. Earlier save schemas are rejected rather than implicitly migrated.
- Untrusted save data enters through `LoadedSaveEnvelope::into_state`; the [Trusted load](#trusted-load)
  section owns the promotion and validation contract. Raw `AppState` has no public `Deserialize` path.
- Save encoding and storage are adapter concerns.

## Runtime owners

`AppState` is the root of generated state. Each subsystem owns its records, generated IDs, revisions, and
synchronized indexes.

| Root owner | Root read boundary | Caller visibility | Authoritative state |
| --- | --- | --- | --- |
| `EnergyState` | `AppState::energy()` | public read | Finite energy stores and embodied construction traces |
| `FluidState` | `AppState::fluid()` plus `AppState::available_local_fluid_stores()` | public read plus exact-player-local observation | Finite homogeneous fluid stores and support assignments, including the one generated finite opening-water opportunity; this does not imply general hydrology, refill, or remote source generation |
| `EquipmentState` | `AppState::equipment()` plus `AppState::available_local_equipment()` | public read plus exact-player-local observation | Equipment instances, condition, embodied traces, support assignments; actor-safe local observation excludes remote and unlocated instances |
| `StructureState` | `AppState::structures()` | public read | Members, topology, embodied matter, source-separated loads, damage |
| `WorldState` | `AppState::world()` | public read | Generated 16x16 chunk columns containing sorted 16-cubed sections with local block-state palettes, bit-packed indices, exact non-air/represented-mass summaries, sparse partial-cell mass overrides, and a revision; missing chunk means no generated world truth and a missing section inside a generated chunk means canonical air |
| `SurfaceResourceState` | `AppState::available_surface_resources()` plus `available_adjacent_surface_resources` | public exact-player-local observation plus living-player, traversal-gated immediate-neighbor orientation | Finite loose world-space matter, persisted `Opportunity`/`Drop` interaction kind, lifecycle, and depletion, including generated opening-graph forage/stone/timber and player-created excavation drops; exact remote state, arbitrary-voxel queries, and persistence remain privileged |
| `KoboldState` | `available_nearby_kobold_scouts` plus `TickOutcome::kobold_scout()` | public player-local sighting and event only | One opening den and deterministic three-cell patrol with bounded two-edge cache detours, conserved scavenging and foraging, player/firelight deterrence, and temporary caution and per-resident saved/recovering stance balance after physically local unarmed or crafted-weapon contact. A reported scout can defend with a fitted metal head at its worksite or on a bounded armed patrol after player contact, with local nonfatal contact and recoverable head wear; generated-terrain weapon readiness, visible defending stance, and the committed contact all require supported standing clearance at the scout's actual position, while ungenerated authored routes retain their graph-only contact rules. Opaque terrain conceals local sightings; blocked destinations interrupt travel. No lethal injury, general armed pursuit, or renderer body |
| `CombatState` | `PrimaryControlIntent::shove`, `PrimaryControlIntent::strike` and `ControlTickOutcome::primary_action()` | explicit player control-rate results | Persisted shared melee recovery plus optional saved ten-control-tick directional preparation, release or cancellation: 16-tick empty-hand shove, or selected, carried club/spear with authored reach, tempo, and equipment wear. Prepared strikes add 50% balance impact, double wear/exertion and twelve recovery ticks. All attempts debit checked survival energy/hydration (including misses) atomically with wear, recovery and resident response; preparation-locked equipment cannot be disassembled. The read-only melee readiness assessment checks remaining recovery, exertion affordability and both relevant owner-revision budgets before presenting an actionable attack. Armed melee wear uses the equipment owner's reservation-aware headroom, preserving revision space promised to outstanding production, mining and player-work completions; validation and commit both reject attempts that would spend those reservations. Physical aim and contact remain live admission checks. Both attack modes resolve bounded occluding eye-ray contact, unique opening-kobold identity, condition-scaled footing disruption and an observable stagger; no tissue damage or ranged attacks |
| `GeologyState` | `AppState::geology()` | core-only hidden truth | Finite hidden geological deposits and depletion; actor code must not enumerate this owner |
| `GeologicalKnowledgeState` | `AppState::geological_knowledge()` | public actor-safe evidence | Acquired bounded observations only |
| `InventoryState` | `AppState::inventory()` plus `AppState::available_local_ground_stockpiles()` | public read plus exact-player-local ground-storage observation | Stockpiles, material lots, reservations, routing, preservation, material-backed storage enclosures, stockpile support |
| `LogisticsState` | `AppState::logistics()` plus `AppState::available_adjacent_traversal_destinations()` | public read plus current-player opening-graph neighbors | Fixed-point player body with derived voxel locality, normalized persisted opening-access edges, finite carried-stockpile identity, sorted player-carried portable-equipment identities, nine semantic quick-access bindings plus selected slot, at most one slow-boundary direct-action buffer, stationary stockpile/equipment/energy/fluid locations, and world-space custody revision |
| `ProductionState` | `AppState::production()` | public read | Active jobs, schedules, routing, exclusive resource occupancy |
| `MiningState` | `AppState::mining()` | public read without hidden deposit identity | Mining work-in-process, blocked-output recovery custody, and schedules |
| `PlayerWorkState` | `AppState::player_work()` | public read | At most one active player-attention operation |
| `SurvivalState` | `AppState::survival()` | public read | Metabolic energy, hydration, vitality, nutrition, fractional vitality-recovery carry, terminal consumed matter/fluid totals, pending direct-consumption custody |

Cross-owner operations coordinate owner APIs; they do not mutate another owner's private storage directly.

Player-local resource, equipment, ground-container, nearby-tree, traversal,
habitat, overhead-cover, weather, and drink-source observations require a living
actor when survival is initialized. The root locality query enforces that condition without modifying
the authoritative logistics position: a dead body still occupies its physical
location and its carried matter remains recoverable at respawn. Logistics-only
capability fixtures retain resource observations, but resident sightings and
patrol reports still require a living survival actor. Generated-world local sight
for resources, water, residents, tracks and witnessed event details originates at
the stance-dependent continuous player eye shared with block targeting. An
illuminated lower cell at the local horizontal limit remains visible when both
eye-height and lower-height paths are clear. A low opening beneath an opaque
overhang does not grant a separate feet-height viewpoint.

Fresh-world walking-exit selection excludes movable resident support; a
dependable exit requires fixed footing under the destination voxel.

Resident water eligibility uses the same authored drink temperature range as player
drinking, while finite withdrawal and its structural load remain owned by the
fluid system. Trusted load admits only authored edible materials in the resident
food ledger. Its total modulo one ration must equal the scout's unfinished meal;
completed servings must fit the elapsed scout meal opportunities and the watchman's
recorded food-funded departure and recovery cadence. The water ledger likewise
cannot claim more completed servings than the earliest drink and shortest authored
hydration interval allow by the recorded last completion. These are reachability
bounds on existing custody, not reconstructed histories or extra save fields.

The survival owner's thermal comfort is a finite reserve. Generated air and overhead
cover determine cooling demand on each slow tick. Bounded resting thermoregulation
retains more basal metabolic heat as comfort falls; when demand is sustainable,
comfort settles at an equilibrium rather than inevitably exhausting. Ordinary spring
conditions are survivable, moderate work improves warmth, and freezing or windy
severe exposure can overwhelm resting regulation. Local dissipated heat and charged
physical exertion can restore comfort. A local fire transfers warmth only into
its own clear cell or a clear face-adjacent cell. Both warmth and artificial light
require generated terrain truth at both endpoints when either endpoint is generated.
Exactly spending the last reserve has one
tick of deficit grace; once the player is already at zero comfort, merely balancing
ongoing exposure
does not prevent cold vitality loss. Net warming must restore positive comfort
to stop that injury. Regional wind increases convective cooling only at body
levels it can reach. Outdoors, an upwind wall or trunk shelters the obstructed
level; under a roof, the same direct sky or unobstructed upwind sky inlet used by
local sound and scent must exist. A sealed covered space retains regional ambient
temperature but has no outdoor wind surcharge. The survival tick and conditional
unheated-comfort forecast use the identical physical exposure test.
The conditional unheated-comfort forecast advances the same integer cooling and
resting regulation as survival: a comfortable equilibrium has no finite discomfort
horizon (`None`), while an already chilly or cold player has an immediate
zero-tick warning even when the current weather entails no additional cooling.
Its alternative open/covered rates assume open or closed sky above both player
body samples and apply the same airflow rule with existing lateral obstacles
and upwind sky. They do not predict the construction or removal of a specific roof.
Actual roof availability remains separately visible, so missing terrain truth
is distinguishable from a physically stable warmth reserve.

A hungry scout at the junction compares the actual transferable mass of local food
with visible one- or two-edge forage before choosing a food detour. No junction food
is zero local yield, not a reason to skip that comparison: a reachable wild serving
can outrank a tiny edible drop on a competing side route. An intact portable drop
that completes the ration still avoids an unnecessary forage cooldown. Both
choices retain normal sight, deterrence, route, den-space and material constraints.
A due drink with a viable route takes precedence over optional metal fitting and
stockpile theft, including at an intermediate waypoint of a two-edge trip. The
scout selects that trip after resident care and watch movement, and rechecks
its continuation against current supplies and safety. Scout route admission
excludes the watchman's occupied exposed post, not the shared den. A missing
or unsafe water route does not by itself reserve a work slot.

Kobold junkworks use existing surface custody rather than minting an equipment instance: after a
physical industrial sighting has reached the den, co-located precision-copper salvage plus
stone-chip, shaped-timber, or recovered iron-scrap striker forms an improvised mechanical
alarm. The player-local
`available_nearby_kobold_junk_rig` projection exposes actual component identities only from a
visible den. `apply_watchman_tick` relays a witnessed warning only across the den-to-junction
traversal edge to an actually adjacent scout. Timber-braced mechanisms sound every third scout
clock opportunity; crude stone clappers every fifth, and more reliable iron chimes every second.
Missed beats retain the warning. Food-driven den-cache eviction prefers an expendable
parcel over the selected operational copper core or striker when either choice can make
room for the required meal. If no expendable parcel suffices, the finite alarm parts can
still be sacrificed for food; neither an extra reserve nor a machine ledger is invented.
Removing the copper core disables the device; removing a striker either exposes a weaker
substitute or disables it if none remains. A successful warning makes the scout retreat
through its ordinary route; it does not create a radio, energy source, or duplicate material.
For a scout two edges out at the authored tip, `relay_watch_alarm` requires both current
traversal edges and a second physically co-located copper-and-striker rig at the junction;
both rigs must sound on the same tick. `available_nearby_kobold_junk_relay` reports that
local arrangement from its own sightline even when the unseen den source is absent; it
does not reveal remote den contents. No second machine ledger, stored signal or energy
source is invented. The alarm remains pending if the path or either synchronized beat
is unavailable.
The committed slow-tick `TickOutcome::kobold_alarm_pulses` reports local, physical
percussion independently of a visible `KoboldScoutEvent`. The watchman must retain
a pending report and physically attend its den when its finite-material source rig
sounds on the authored scout clock. On a successful two-edge warning, an assembled
and synchronous junction relay also produces its own impulse. Local perception
follows a bounded 3-step timber, 5-step stone, or 6-step iron-clapper air route: generated
worlds use a face-connected search through non-colliding voxels, rejecting solid
rock, standing tree trunks and unloaded cells, whereas the pre-generation opening uses a short
Manhattan-radius approximation without inventing terrain. A bend may carry
sound without carrying light or a sightline; in that case the pulse has
`position() == None` rather than exposing the unseen rig coordinates. The
actual mechanism type remains audible. Missing parts and missed beats do
not create false impulses. This transient receipt is not persisted, because all
future-affecting warning state remains in the existing colony owner. Player pickup
can remove the actual junction parcels at control rate before the slow beat, so
observed sound and the scout's transmitted warning reflect the same final custody.
After mobilization, den inventory changes the scout's physical salvage objective: with a usable
precision-copper core but no striker, its existing bounded patrol and two-edge detour search
prefer shaped timber or stone chips over ordinary inert scraps. A usable striker on the
original outer post may outweigh a nearer rock pile only while the part is actually visible,
reachable, unlit, unguarded and den-fitting. Cache clearing protects assembled rig parts rather
than expelling the alarm it depends on. Once the den rig is complete, its scout stages a
selected copper core at the junction instead of delivering it into the den's loose cache.
A staged core without a clapper prioritizes a missing striker on real visible routes.
A scout with a weaker alarm may seek a visible, den-fitting iron-scrap upgrade on its outer
patrol rather than take nearer inert cargo. Without a staged copper core, it carries the
iron clapper home to improve the den; with a junction core, it leaves the clapper there
to improve the connected resonator. Substitutes change audible reach and cadence, and
removing iron immediately exposes any weaker remaining component. Source and junction
components remain the *same* surface parcel identities, selected deterministically from
actual local drops. The scout ignores those staged parcels
while the den signal exists, but can recover them again if the source rig is dismantled.
Other exposed salvage remains contestable. If a player removes relay parts, a
returning scout can stage replacement copper and timber from real accessible
spares on later visits, with ordinary player interception and exact conserved
custody even across save/load. No distant cargo is reserved or teleported.

A lower-caste pry worksite requires an actual portable wooden handle plus a
usable head: a stone chip or solid copper/iron ingot of at least 20 g, or
at least 40 g of loose iron scrap for a crudely clamped tooth. Smaller iron
scrap can still serve an alarm clapper, but not a structural pry head.
A fitted solid iron shoe outranks a fitted scrap tooth, then fitted copper,
then stone. Every metal head needs two actual work slots for its exact
handle/head identity; mere proximity cannot grant finished tooling. An
unfitted better head does not disable a fitted copper head; actual retooling
spends a work slot and may use the stone fallback until the new head is fitted.
The scout keeps one stone head as an unfinished-work fallback rather than
reserving an unlimited component cache.
Other spare parts remain contestable salvage. An inert precision copper relay
core does not disable the tool; only a working den alarm with an actual staged
junction core claims the clapper and worksite. The scout stages components on
real completed patrol steps and retains a handle while awaiting a head. Food
and viable alarm construction still have priority over tool upgrades.

A working pry kit can increase non-mobilized bulk splits from 250 g to 500 g
at its actual junction, bounded by finite den space. The scout uses the kit only
when it increases the recoverable cargo beyond the unaided batch; a mobilized
scout already capable of that batch, or one limited by remaining den space,
does not spend tool wear for the same yield. The selected parts remain
surface-owned and player-recoverable, with local observation through
`available_nearby_kobold_scrap_lever`. A stone wedge loses 10 g per assisted
split as recoverable chips; a copper ingot loses 5 g as recoverable copper
scrap; a fitted iron shoe loses 2 g and an irregular iron tooth 4 g, both
as recoverable iron scrap. The surface owner prevalidates both resulting
parcels and source-mass debits in one three-revision transaction. Abrasion
residue inherits the head's composition, temperature, provenance and age; the
metal residue keeps its authored scrap form rather than inventing a tiny
finished ingot. Failed wear or exhausted revision/identity headroom cannot
grant free assisted splitting. Ingot and stone heads need at least 20 g;
a scrap tooth needs 40 g to remain securely fitted. Below those limits the
kit falls back to an available stone wedge or ceases working. A fed scout
with an existing handle can pass nearer bulk for a visible, portable copper
or iron ingot, substantial iron scrap, or a missing stone wedge, provided the
route is physically clear, unguarded and unlit. A remote, oversized or concealed part never counts.

Metal fitting uses the resident's existing five-tick slow clock and holds the
scout at the actual junction for two consecutive scheduled steps, with no
scavenging, movement or free material conversion during those slots. Work
requires the selected wooden handle, a real copper or iron ingot or an
iron scrap tooth-sized fragment, an empty-handed, fed scout and no active
player, light or alarm pressure. Interruption cancels unfinished progress; taking or replacing a component immediately
invalidates any old activation. Unrelated spare parts do not interrupt a still-valid
active fitting or change its recorded handle and head; the exact pair completes its
second slot and remains the pair shown to a local observer. Persisted `pry_fitting` records exact parcel
identities, a started tick and optional consecutive completion tick. Trusted
load checks actual source identities, authored forms, source chronology, work
alignment, completion spacing and the in-progress resident's junction position.
The fitting record is shared by all fitted metal heads; it does not introduce another
persistent work ledger or require an additional save shape. Nearby players
may observe active unfinished work via
`available_nearby_kobold_pry_work`; remote observers learn nothing.
Fitting consumes scout time, not an invented assembly mass or equipment record.
The lever starts as a stationary worksite tool. A scout that has actually reported machinery
can defend it while standing at the junction or carrying its fitted parts on the main
outward patrol edge. A living player must occupy a visible, unobstructed face-adjacent
cell. In an authored opening without generated terrain, contact also requires
an existing traversal edge; in generated terrain, real world sight and physical
adjacency suffice without inventing a patrol edge for the player. Mere sight
beyond reach, a diagonal, a stone fallback or unfinished
fitting cannot cause contact. A staggered, contact-shaken or wary scout and
bright local illumination prevent the counterstroke. The attack occupies the
normal five-simulation-tick patrol work slot and emits one locally visible
`KoboldScoutEvent::defensive_contact` naming its exact metal head and vitality
loss. When the same step also relays a physical den warning, its scout event
retains `heard_junk_alarm` and the separate audible alarm pulses rather than
silencing that signal behind the defensive action. Iron shoe, iron scrap tooth
and copper fulcrum cause respectively 12,000,
10,000 and 8,000 ppm of bounded blunt player vitality loss. Each blow uses
the surface owner's two-revision abrasion transaction to shed the same 2, 4 or
5 g of recoverable head material as a split; absent physical wear or exhausted
headroom prevents the injury. The existing survival owner applies this loss
*after* ordinary slow-tick settlement; it cannot directly kill the player and
diet-supported recovery remains real. A locally visible scout sets its existing
`KoboldSighting::is_defending` flag only while that same fitted head is ready
for contact; removing the head or denying the report clears the warning.
A fed scout that has recovered from actual player contact may carry its completed
metal fitting on the physically admitted junction-to-tip edge, provided neither
food, water, other cargo nor a detour takes priority and the two parts together
weigh at most 1 kg. Both exact surface identities relocate atomically, using
reservation-aware revision headroom; this leg cannot also haul or raid ordinary
cargo. The completed fitting and most recent outward hauling track identify the
carried pair at the tip without another saved equipment ledger. A calm return
relocates both parts together; a blocked return retains them, and a frightened
scout abandons them and clears fitting. Picking up either part or wearing out the
head prevents further use. The same local contact and abrasion gates apply at
the tip. The controlled generated opening also supports ordinary manufacture of
the copper ingot, timber handle and flywheel that enable worksite defense without
fixture-provided machinery or weapon parts. There is no swept weapon hit volume,
blood model or general kobold pursuit.

In generated-world patrols, a scout's two-cell standing footprint requires
actual free space, including the player's airborne body cells, concealed temple
residents, finished storage enclosures, and embodied structural members whose
geometry covers the complete horizontal voxel footprint. Narrow posts occupy
only part of their bounding cells and need not obstruct a small scout. Inert
zero-material blueprints reserve construction geometry but do not obstruct movement.
Loose equipment, ambient stockpiles and placed energy/fluid stores are locality
rather than full-cube collision; lighting independently deters scavengers. The authored
pre-generation traversal graph retains its terrain-free opening rules.
Generated-world opening layout selection also checks both resident body cells
against embodied full-footprint members before placing the den and watchman.
Wilderness creation binds the structure revision at admission and rejects commit
if construction changes the clearance decision; slender supports and unbuilt
plans do not claim full-cell collision. The outcrop's one-voxel deposit uses
checked half-open bounds; unrepresentable input coordinates return a typed
validation error rather than panicking.
Exact stationary-occupancy checks use logistics-owned reverse position indexes
for ground stockpiles, equipment, energy stores, and fluid stores, rather than
scanning all distant asset locations during local resident movement. Ground
placements and player death-cache creation update the stockpile index alongside
their authoritative location custody. These indexes are never persisted:
trusted loading rebuilds them from the canonical locations and validation
rejects any live divergence. Multiple assets may still share one voxel.
Bounded stationary and surface-position queries share an inclusive voxel-range traversal
over their existing X/Y/Z-ordered B-trees. It seeks past excluded Y and Z runs rather
than filtering every entry in an X-only slab, preserving voxel and per-voxel identity
order without a second index. Chunk-column queries use representable inclusive horizontal
bounds and the full vertical coordinate range; half-open construction bounds retain their
exclusive endpoints. No derived index or query state is persisted.
Standing-trunk clearance reuses the bounded B-tree traversal in canonical X/Z/Y
root order, including the root layer immediately below the requested volume for
upper-trunk obstruction. Generated terrain intersection and authority queries
seek past excluded Z runs in the sorted X/Z chunk vector. Both operate on existing
records without enumerating missing coordinate space or changing diagnostic order.
The geology owner likewise derives a horizontal chunk index over immutable
deposit bounds. Local sight, survey, mining resolution, generation and
historical evidence replay query both horizontal axes and then exact geometry.
Depleted records remain indexed for historical evidence and generation overlap;
live queries still require available matter. Broad deposits use a bounded-memory
fallback, and result order remains persistent identity order. Trusted loading
rebuilds the index from canonical deposit keys and validates it before use.
Historical observation replay resolves its available deposits once and reuses
that set for abundance, hardness and mass checks. In generated terrain, survey
admission and active-work load validation require the entire requested region
to have generated world authority. Unknown columns do not count as empty
geology. All exclusive player-attention admission tokens bind the control
clock, survival, combat, work, logistics, world and structure revisions in
the shared labor owner. This covers the physical support and movement
checks for meals, drinks and timed work before any custody changes commit.
Geological generation admission and commitment preserve revision capacity owed
by the mining due-work index; mining admission rechecks this capacity before
reserving its output. Remote generation cannot strand an admitted extraction.
The stockpile position index also serves exact-local player ground-inventory
presentation and opening-scout clearance; only stockpiles with a finished
enclosure obstruct the small scout's body.
Prospective terrain generation checks the candidate chunk against indexed
available surface parcels, depleted but still-living perennial roots, and located
stockpile enclosures instead of scanning remote or inert historical custody for
every new column. Shrubs, understory, loose materials, exposed copper and
natural-water sites share one prospective ground-site clearance predicate for
stone footing, open headroom, trunks, stationary custody, full-cell structures,
reserved sites and living root footprints, including harvest-depleted roots.
Natural clay banks are a separate finite loose-material allocation in one third
of seed-selected chunks, contingent on a damp-grove site with exposed soil,
clear footing and a level approach. Each admitted bank holds 24–36 kg of
clay-rich earth; normal gathering moves its conserved parcels to inventory.
Bank creation runs after existing mixed, rubble and deadwood allocations and
before later surface/ore/water allocations. Already generated chunks retain
their material history; generation never refills a depleted bank.
A district's single seed-derived perennial allocation is never rerolled if an
earlier shrub record already exists, even after complete depletion. Trusted
load also rejects duplicate individually seed-plausible perennial records in
the same district rather than accepting manufactured extra biological mass.
Natural generation tokens containing an available original perennial crop
also expire at the first senescence boundary, even if no other owner revision
changes and no spring is planned. Revalidating after that boundary materializes
the same seed-bound biomass as dormant roots, not a refreshed harvest. Plans
without an unexpired original crop retain their ordinary revision and spring
clock guards; no additional per-tick invalidation is introduced.
If several objects conflict,
the earliest resource or stockpile identity still determines the reported cell.
Chunk-column lookup remains valid at the extreme representable voxel boundary.
Trusted-load enclosure burial checks instead visit located enclosure custody
once and query generated block truth at each location, without iterating
all world chunks. Diagnostics still select the earliest generated chunk,
then the lowest enclosed stockpile identity within that chunk.
Pointed construction rejects the scout and watchman's actual two-cell bodies even
when concealed from sight. Trusted load also rejects completed enclosures and
full-footprint embodied members intersecting either persisted opening resident;
unenclosed stockpiles, narrow posts and inactive blueprints remain non-obstructing.
Single-chunk and atomic neighborhood generation also protect the scout and watchman's
current two-cell bodies: full-cube terrain cannot appear at their feet or head, and a
prospective heavy temple caste cannot spawn across an existing opening resident, even when
the generated shrine floor cell is air. The resident need not reserve future patrol cells;
those remain subject to the existing movement-clearance decision. Both generation tokens
recheck the pair of actual resident positions at commit when either the original or
current resident lies in a proposed chunk, since a patrol can move without changing the
world or logistics revision. Distant patrol movement cannot stale unrelated streaming.
Trusted loading rejects any current resident inside generated full-cube terrain, outside the generated vertical world, or overlapped
by a live temple caste.

Newly generated solid terrain cannot bury an existing, available surface-resource
parcel in an ungenerated column. Single-chunk and atomic neighborhood admission
check actual collision shapes for those positions; absent or air-shaped terrain
does not obstruct exposed matter. Both generation plans bind the surface owner's
revision, so a newly placed or moved parcel makes an earlier plan stale before
any world mutation. Trusted save admission also rejects available surface
matter inside existing generated full-cube blocks, without rejecting depleted
history or valid parcels in ungenerated columns.
Surface-resource creation also excludes living tree trunks whose underlying
terrain voxel is air. Creation plans bind the world revision, so generation
or excavation changing block truth between validation and commit invalidates
the pending parcel rather than creating matter in newly obstructed space.
Generated-world full-cell collision is resolved by one world-owned query that
combines registered terrain shapes and standing-tree trunks. It distinguishes
solid cells, clear generated cells, and absent world authority: player motion
rejects unknown cells, while loose custody and storage admission do not claim
that an ungenerated column is already solid. Gravity-fed fluid transfers
likewise reject known physical obstructions and unknown generated terrain.
The atomic tree-felling parcel transition uses the same query except at the
named root being removed in that transaction, where its projected post-felling
terrain remains authoritative.
Identity-preserving scavenger relocations also use the surface owner's
world-obstruction test at their destination: a solid voxel or tree trunk refuses the
transfer without changing custody or revisions, while a cleared destination
allows the same conserved parcel identity to continue its physical route.
Incidental scavenger moves reserve surface-revision headroom beyond any
already-admitted player's deferred gathering commitment. A whole-drop move
that would consume the last promised revision stays at its original position.
Perennial senescence and ripening likewise defer when their revision would
consume later player-work headroom; once that work releases its reservation,
subsequent weather fronts may resume the conserved cycle. An unreserved,
fully exhausted surface revision still rejects a due change atomically.
Generated chunks also reject full-cube blocks intersecting already embodied
structural members. The prospective overlap scan is clipped to the finite
incoming chunk, not the potentially large authored member bounds, and atomic
player-neighborhood generation applies the same protection. Inert construction
plans and structures entirely above the generated ground remain admissible.
Prospective terrain generation also protects the occupied voxel of each
completed stationary storage enclosure from newly created full-cube rock.
Ordinary unenclosed ground stockpiles remain locality/custody rather than
terrain obstacles; fully built boxes above generated terrain remain valid.
Both single-chunk and atomic neighborhood generation tokens bind inventory
revisions as well as logistics, surface, structure and player-work revisions:
enclosing an existing ground stockpile without moving it invalidates earlier
terrain admission before it could bury the newly embodied storage.
Conversely, building an enclosure around a located ambient stockpile and
placing a finished player storage body reject generated full-cube terrain
at the target voxel. Their construction tokens also bind world revision, so
newly generated or excavated terrain invalidates stale placement before any
inventory, structure or logistics mutation.
Trusted save admission uses the same generated-chunk test to reject any
completed stationary enclosure already buried in solid terrain, returning
the precise obstructed voxel; encoded tampering cannot bypass the boundary.
Trusted save admission reuses the same chunk-clipped structural overlap test
against existing generated terrain, rejecting embedded built matter with a
specific obstructed voxel while preserving empty planned blueprints.
Materializing an inert structural plan now requires that its full bounds
avoid generated full-cube terrain, using the same finite chunk-clipped test.
Both standalone and atomic player construction tokens bind the world revision:
terrain changes after validation reject commit before consuming materials.
Structural materialization also checks real generated kobold occupancy. Heavy
temple castes reject any embodied member across their complete body footprint;
member admission checks only generated chunks intersecting the proposed footprint
(or existing generated chunks for oversized bounds). Trusted save admission
visits each generated sanctuary once, resolving both implicit home residents
and displaced castes to their current body cells. It rejects missing or solid
terrain and uses the stationary-custody and structural per-voxel indexes to
reject embodied infrastructure without scanning all settlement members for
each resident. A resident stranded by excavation of its supporting floor
remains admissible; missing footing is distinct from embedded body geometry.
Small opening residents reject full-footprint members but retain the existing
allowance for narrow timber posts. Empty plans reserve geometry without
creating actor collision, and forged saved overlaps remain inadmissible.
Generated-world player movement, initial admission, respawn-anchor selection,
and trusted loading likewise treat embodied, full-footprint structural cells
as solid across the continuous body. Narrow posts and inert blueprints do not
become voxel-wide walls. Player admission and respawn bind the structural
revision so a panel erected after clearance validation invalidates commit.
Generated-world respawn requires clear body space and fixed footing under the
exact destination voxel. Neither a moving resident nor an adjacent ledge is a
safe recovery platform. When the death body meets those requirements, its exact
position is the fallback. An unsupported generated-world death instead checks a supported position
directly above the original anchor first, followed by immediate collision-free,
supported horizontal neighbors at the same height or one voxel above or below.
Only then does it try the lower original column, followed by the death-cache
neighborhood. If none of those physical sites is available, respawn rejects
without changing custody or survival.
The death cache descends to the first fixed floor in its original column.
If a heavy resident occupies that landing, the same bounded supported-site
search checks nearby positions. If no safe landing exists, cargo is recovered
at the supported respawn point instead of intersecting a resident or floating.
This bounded search never materializes unknown terrain. The candidate check
shares the control-rate floor solver, while ungenerated authored opening
positions retain their non-terrain admission semantics. World revisions
invalidate earlier respawn clearance if the floor changes before commit.
The smaller opening scout and watchman are close-contact actors, not full-cube
movement obstacles: same-voxel melee and den recovery remain possible. Their
scavenging and patrol logic still avoids entering the player's occupied body.
This differs deliberately from full-body blocking by the heavy temple castes.
Both admission and respawn clearance also bind the simulation tick. A guardian can move on a
slow tick without changing the world, structure, inventory, or logistics revisions; a delayed
player commit rejects that stale clearance so the body must be checked against the resident's
current position by a fresh validation.

Generated terrain chooses exactly one temple-bearing chunk per eight-by-eight-chunk district,
including negative coordinates, from the persisted world seed. Its buried site is independent
of chunk loading order; the spawn chunk is not a guaranteed ancient-copper cache. The precinct
has a central hall, two physically connected workshops containing separate mnemonic archive
and motive-engine relics, four side service bays, a fifteen-step supported stone stair,
and an engraved surface threshold aligned above the last buried step. The two-by-two
bays are set into the north and south edges of the hall at horizontal offsets
(±2..3, ±4..5); their four finite components occupy the outer corners. A seed-derived
quarter-turn of their ordering distributes a tin identification plate array (3.655 kg,
500 ppm full-cube fill), an iron bearing housing (7.87 kg, 1,000 ppm), a zinc corrosion
panel (7.14 kg, 1,000 ppm), and a stone heat-treatment fixture (530 kg, 200,000 ppm).
The southern stair passes above one bay, and its solid support at offset (+3,+4), y=-17
must remain intact. Every bay retains two-block-high passages with stone floors.
Intervening host rock remains excavatable. The component bodies use exact registered
materials, authored break hardness and scrap/chip forms matching their input material;
no non-copper fragment is silently converted to copper. Iron (7,870 kg/m³, 1,811 K melting),
tin (7,310 kg/m³, 505.08 K) and zinc (7,140 kg/m³, 692.68 K) are registered with
specific heats, latent heats and structural strengths. Their stock and residual commodities
have distinct indexed object appearance bindings. Stock and reclaimed scrap
of each metal have separate electrical melting and thermal casting definitions,
using existing finite-power, thermal-transfer and equipment-condition resolvers.
Inputs are iron/tin/zinc ingots, stock blocks, chips and scrap. The output is
molten elemental metal, which can be cooled to ingots. No furnace operation is
unlocked without an equipment provider with sufficient heating power and maximum
temperature; iron requires 1,811 K, zinc 692.68 K, and tin 505.08 K.
The industrial furnace and cooled mold each have a 1,950 K operating limit.
The player-assembled graphite refractory arc furnace (66) and separate ingot
mold (67) also reach 1,950 K but handle at most 80 g with nominal 300 W heat
transfer each. The graphite refractory liquid vessel (15) holds at most 80 g
at up to 1,950 K; all three embody shaped graphite refractory blocks and prepared
construction parts. Manual process 117 shapes 500 g of pure graphite ore into
400 g consolidated refractory stock and 100 g chips. Process 118 recovers refractory blocks as chips; manual comminution 125 reduces up to 100 g of chips with a registered same-material crushed form to a 2–10 mm envelope, without changing mass, composition or temperature. Cobbing equipment increases throughput and incurs condition wear. Pure graphite chips thus supply the crushed graphite reductant; mixed material is not purified. The handbook lists only registered form pairs. The ordinary arc crucibles, stone molds and original
refractory liquid vessel retain the 1,450 K limit, so they cannot handle
molten iron. The graphite tier abstracts protected refractory operation:
oxidation, carbon pickup and liner heat distribution are not modeled.
All melting and casting uses the existing finite energy and sink, exact
composition, phase, condition, and output reservation validators. Six heavy industrial machine classes require mass-scaled
service stock: iron on the crusher, casting mold, dry screen, grinder and
separator, copper on the furnace's electrical servicing. Service returns
corresponding scrap and preserves existing time, condition and matter accounting.
A metal-abrasive-finishing capability belongs to the timber treadle and flywheel
grindstones. Two material-specific manual definitions require that capability,
consume exactly 1 kg of reclaimed iron scrap or cast ingot per batch, and
return an 800 g iron toolhead and 200 g loose iron chips. The 1 kg iron pick
assembly adds a 200 g replaceable wooden handle; its complete iron head can
be exchanged for new stock during timed maintenance. Mining capability values
are 55 g/s nominal throughput, 500 g per extraction batch and 900 MPa
hardness admission, with degradation and finite component repair.

Deep generated stone terrain contains sparse deterministic 4 m mineral lenses
between elevations -55 and -26. Each mineral lens is selected by the world seed
and a 3D 4 m lattice hash, independent of chunk generation order. A
stratified eight-mineral selection covers hematite (Fe2O3, 5,260 kg/m³),
magnetite (Fe3O4, 5,150 kg/m³), cassiterite (SnO2, 6,900 kg/m³), sphalerite
(ZnS, 4,100 kg/m³), galena (PbS, 7,600 kg/m³), pyrite (FeS2, 5,010 kg/m³),
natural graphite (C, 2,260 kg/m³) and quartz (SiO2, 2,650 kg/m³). All eight
have separate block identities, physical hardness, exact mineral mass,
ore-lump excavation custody, crushed-ore commodities and indexed presentation.
The upper-deep selection includes graphite and quartz; the lower-deep
selection favors magnetite and pyrite. A deterministic whole-lens choice
cannot change under chunk-order permutation. The authored ore form is loose, matching the excavated product;
rock cohesion is provided by its still-intact world block. Existing real ore
crushing and sizing resolvers accept the mined ore material without creating
any refined metal. Cassiterite and magnetite lenses also have seed-selected
40%-mineral, 60%-stone variants; galena lenses have 80%-PbS, 20%-stone variants.
Grade is fixed across each four-metre lattice
body. A compact block-state identity retains the authored mass fractions; the
full-cube represented mass uses reciprocal mass-weighted constituent density
rather than pretending that gangue has the ore mineral's density. Partial
excavation places the same exact composition in carried inventory or a finite
loose surface parcel, including across save/load continuation. Subsequent
crushing and grinding preserve that composition until selective separation
produces concentrate and physical tailings.
The reaction-reference table encodes ten atom-balanced
equations using integer atomic masses, positive molar coefficients and per-element
conservation; tests reject a missing CO/SO2 exhaust term. Cassiterite and hematite reduction and lead precipitation are executable. Seven other reactions remain reference equations.

One no-offgas equation is executable: PbS + Fe → Pb + FeS. The ore-processing
registry owns a shared chemical reaction process family and the production
registry owns its capability requirements. Input selection binds exact pure
crushed-galena matter and iron scrap/chips or direct-reduced bloom, in exact one-fifth-mole charge
units (47,852 mg PbS + 11,169 mg Fe). Five units equal the balanced full
mole (239,260 mg PbS + 55,845 mg Fe). This exact integer subdivision
fits the physically constructible four-pot arc furnace's 80 g batch bound. Both clients expose a one-unit local stack-selected charge with distinct output destinations. The constructible 120 kJ double-rack buffer consumes twice the components of the 60 kJ copper-rack buffer (640 g reinforcement, 108 g winding, 9.6 kg boards); it retains 150 W ingress and 300 W egress limits. It can be assembled directly or upgraded from an empty copper-rack buffer. One reaction consumes 106237.8 J, generated through ordinary finite manual power. A 100 g mined
80%-grade galena batch can be hand-broken and hand-picked as coarse 2–10 mm
fragments into 52 g pure PbS plus 48 g real, sulfide-bearing stone tailings.
The picked product is still crushed galena and supplies one 47,852 mg reaction
charge. Directly feeding the mixed mine output fails chemical purity admission.
The hand-picking step consumes player attention, exertion and water, and the
powered furnace needs local player authorization, installed support and
finite electricity; verified workshop setup does not establish ordinary
availability of all such industrial infrastructure. Reaction runtime rejects
missing reactants, invalid ratios, impure or over-temperature feed, inadequate
energy, unsupported equipment and incorrect output containment. The mounted
industrial furnace offers 100 g/s charge flow. The assembled four-pot arc
furnace offers 15 g/s and 80 g maximum batch capacity. Both need 1,325 K
operating admission and finite electrical supply; the single-pot 20 g
furnace cannot admit even the minimum balanced charge. A constant
mass-specific electrical work budget currently stands in for detailed thermal
reaction enthalpy and heat dissipation; this approximation is not a thermodynamic
simulator. Each fifth-mole charge yields exactly 41,440 mg molten lead at
1,325 K and 17,581 mg iron sulfide matte in separate material streams;
five charges produce 207,200 mg lead and 87,905 mg matte. The molten
lead must land in a heat-rated liquid store; matte can land in a solids store.
Reservations, equipment wear, output capacity and atomic completion use the
canonical production mechanism. Trusted-load replay reconstructs both output
masses, consumed electrical work, timing and wear from immutable input traces.
A distinct molten-lead-to-ingot process uses ordinary cooled-mold casting.
Cast pure lead ingots and reclaimed pure lead scrap can now re-enter a
separate electrical remelting process at lead's 600.61 K fusion boundary.
It accepts only elemental lead in ingot or scrap form: mixed-composition
ingots and galena sulfide are rejected rather than treated as metal.
The resulting molten lead must occupy a heat-rated liquid destination and can
be recast by releasing sensible and latent heat into a finite thermal sink.
The first 20 g stone arc crucible can remelt a small lead batch but cannot
silently accept the entire 41.44 g product of one precipitation charge;
larger foundry equipment or multiple legitimate batches are required.
Player-authorized local melting, exact conserved input/output masses, finite
electrical work, and resumed in-flight melting and casting are covered by
canonical process and trusted-save tests.
Sealed cassiterite reduction uses an exact half-mole charge: 75,354 mg pure crushed SnO2 and 12,011 mg pure crushed graphite yield 59,355 mg molten tin and 28,010 mg captured CO at 1,325 K. Its 120 g material-backed oxide furnace and 240 kJ quad-rack buffer admit the 235885.5 J batch. The molten product occupies a refractory liquid vessel; exhaust occupies a dedicated 60 g gas-only enclosure rated to 1,450 K. Gas mass and temperature are conserved in inventory and output reservations; an enclosure is mandatory, ordinary transfers and loaded dismantling reject gas, and trusted load validates the containment and replayed reaction. This is a bounded gas custody model, not a pressure, atmosphere, emission or gas-flow simulator. Hematite reduction uses an exact third-mole charge: 53,229 mg pure crushed Fe2O3 and 12,011 mg pure crushed graphite yield 37,230 mg solid iron bloom and 28,010 mg captured CO at 1,325 K, for 176148 J. The product remains a separate non-cast commodity, so neither ingot nor tool is silently granted. Cool process 116 transfers sensible heat to a finite sink using the existing mold's cooling capability; the exposed-ground cooling owner also admits iron bloom and iron sulfide matte, preserving lot identity, mass and provenance. Molten metal and captured gas remain outside this bounded passive model. Cooled bloom is admissible as a pure iron reductant and as an iron melting input for either the graphite refractory or industrial furnace. Other reduction/roasting, fuel enthalpy, ambient heat, alloying, heat treatment and survey discoverability still require runtime systems. The ore lens placement is not a registered
finite geology deposit and is not automatically discoverable via survey evidence.

Already-cooled captured gas can be relocated through an explicit closed coupling between two
distinct built gas-only enclosures at the player's fixed site. The authored sealed-cooling
target is the transfer temperature ceiling; hotter gas still requires a real thermal job.
The logistics validator uses the same exact lot relocation, reservations, capacity, support and
revision checks as other local custody operations. It changes neither temperature nor stored
energy and never opens carried or ambient custody. This is not a pressure or flow simulation.

The archive shell, motive-drive shell and external threshold use copper.
The active built-in registry schema is 192; saves with another registry schema
are rejected before material mass and identity validation. No older content
schema migration is available in this build. All seven devices are finite and inactive
until an explicit operation exists.
Heavy castes originate in separately observable temple room cells.
The seeded sanctuary is fixed before loading, but its residents acquire physical
occupancy only when that chunk is generated. Single-chunk generation and atomic
player-neighborhood expansion preflight the prospective warden and archivist
body cells against the entire continuous player footprint, already located
stationary custody, and embodied structural bounds, even where the new temple
floor and rooms contain air. The same finite body geometry is used by runtime
occupancy and admission. A distant generation-profile change cannot spawn an
invisible resident inside an ungenerated player location.
Both generation plans retain the structural revision that authorized this
check; materialization or other structural mutation before commit invalidates
the pending plan rather than bypassing prospective occupancy admission.
Archivists occupy a solid two-by-two-cell floor footprint and three-cell body
height; wardens occupy one-by-one-by-two cells. Player-facing temple sightings
use the same generated-world occlusion and finite light as ordinary scout
sightings. An unlit resident cannot be identified through darkness, but an
illuminated visible head or other exposed body cell is sufficient; the caste's
own geometric perception of intruders and other residents is unchanged.
A nearby living player can observe an archivist's ten-tick-per-step attendance
of its dormant archive on a 240-simulation-tick cycle. Its route uses actual face-adjacent cells,
shifting the full twelve-cell body west through the carved chamber and then
north to view the copper archive shell through a one-cell maintenance throat.
The archivist checks that physical block only when standing at the approach.
A missing shell, with the throat open, keeps it guarding the approach while a
living player remains local; concealment by stone or full-cube construction
prevents it learning about the breach. Its sighting shows a defensive posture
only when it can see that living intruder. It cannot reconstruct the shell,
operate machinery or obtain remote intelligence. On an interrupted excursion,
it retreats one actual cell per step, including after the player leaves the
sanctuary. The full body requires twelve clear occupancy cells and four
supported floor cells, and cannot overlap the player, stationary custody or
embodied structures. Saved sorted per-sanctuary excursion cursors are absent
at home; trusted loads reject nonexistent temples, early or invalid steps,
blocked bodies and duplicate entries. The new required cursor field advances
the semantic save schema, without migrating older saves. A warden follows a fixed
three-cell, face-adjacent defensive route on the existing five-tick kobold clock.
During quiet local presence it makes a 120-slow-tick inner-gallery inspection.
Every third inspection continues through the actual supported engine passage,
ending beside the dormant copper drive without operating it. At the actual
engine-tour endpoint, a supported warden may spend its work interval reseating
up to 100 g of pure, safely cool loose copper scrap from its own cell into a
partially excavated surviving drive housing. A living player must be within
eight cells, but a close visible threat interrupts service. Active excavation,
reserved gathering, blocked clearance and exhausted revision capacity prevent
the transfer. Existing surface custody and the world mass override settle
exactly the same mass, capped at the original housing mass; no extra machine
state or save fields are introduced. Intact or fully removed housings cannot
receive this patch. A lit worker and serviced face visible from the player's
actual eye position produce a local service receipt. This restores housing
material, not engine operation. If the actual housing block is absent and exposed as air, a locally attended guard holds
that position instead of returning; replacing it with opaque stone cannot
reveal a breach. At the central threshold, a warden seeing the real archivist
at its missing-archive vigil holds its ground instead of turning east. Both
responses require a nearby living player and physical observation; intervening
stone conceals the archivist's signal. Warden sightings mark this as wary,
while defensive posture still requires seeing a living intruder directly.
After the player leaves, wardens retreat through real neighboring cells.
The installed 8.96 kg archive and 17.92 kg drive are both reachable via the
normal player eye ray, carried iron-pick primary action, authorized finite
excavation batches, and exact carried copper-scrap custody. Partial removal
keeps the device present; only full timed extraction exposes an empty cell.
The resulting archivist vigil and warden watch use those same world cells,
without test-only breach mutations or a second machine-state authority.
The patrol's outward and return positions share geometry but keep distinct
persisted cursors. The round
cannot begin from a remote site or merely because a player is far above the
same buried column. It yields to actual intruder sight, blocked routes, missing
support, and occupant clearance. Local perception checks the guard's
floor and upper body against both occupied player-body levels, with the same
bounded opaque-block sight rays as other kobolds. Side approaches at the
ancestral post's depth can be challenged, but the original post defines the
outer boundary beyond which the guard will not pursue. The next defensive
step also needs to preserve sight of the currently observed intruder, so a
flank cannot induce a blind advance-and-retreat loop. Its movement requires
real air at body and head, full-cube support underfoot and clearance from the
actual continuous player body footprint, stationary equipment and stores, and
embodied structural member bounds. A stationary enclosure or built timber
member can obstruct an otherwise clear lane; a displaced guardian cannot
retreat through a newly occupied ancestral post. Both temple castes resolve
body obstruction and full-cell floor support through the world collision
predicate, not raw terrain labels: a living trunk remains solid inside an
`AIR` block and may support a resident that otherwise has sufficient room.
Unknown world cells cannot be treated as clear.
Loss of contact causes one-cell-at-a-time withdrawal, including an
interrupted engine inspection; nobody teleports from a side passage home.
Local sightings distinguish wary sentries from wardens actively challenging
a visible, living intruder on the guarded side.
The kobold owner persists only moving castes in strictly sorted per-temple
records. Trusted load rejects duplicates, nonexistent sites,
blocked/absent occupancy, invalid route cursors and constructed stationary objects
or embodied structural members intersecting generated resident bodies. A resident stranded by later
floor excavation retains its saved position but cannot move without support.
The normal post derives from terrain rather than a second creature ledger. Only the
player's currently relevant site and the sparse set of actually displaced wardens
are stepped; remote idle sanctuaries are not scanned or instantiated. This permits
homebound retreat to finish after the player leaves the chunk without inventing
offscreen reinforcements. Horizontal and vertical player-body sweeps, stance clearance,
grounding and read-only walk projections query identical temple-caste occupancy,
including concealed residents. Pointed player storage and structural placement also
reject occupied caste and opening-kobold cells even when the target geometry itself is generated air.
A warden checks both occupied body cells before moving into the player's space.
Ordinary player admission, trusted-state validation and the respawn anchor also check
that same occupied volume. Local sightings expose defensive posture and moving
position, not an implicit attack. Combat, general pursuit/pathfinding, physiology,
functional relic restoration and interpretation remain absent.

This table is intentionally ordered exactly as the fields in `SystemState`; the documentation checker rejects
owner additions, removals, or drift until the atlas is updated. A top-level directory absent from this table is
not a root runtime owner merely because it contains domain logic.

Public `AppState` access to these owners is read-only. Their mutable root accessors are crate-private and are
used only by canonical owner operations and tick application. This keeps inspection cheap for callers without
turning state records into a second command surface.

### Canonical custody chains

Several high-value chains are intentionally explicit because they connect much of the simulation:

```text
geology -> working mining job -> ready mining output -> inventory lot
inventory lots -> production job custody -> routed output lots
inventory traces -> equipment / energy store / storage enclosure / structural embodiment
player locality + carried rigid matter -> grounded planned structural member -> timed hand-setting -> active load-bearing member
finite loose surface matter -> timed same-voxel gathering -> inventory lot
explicit fresh-world seed + spawn voxel -> deterministic opening-graph forage/stone/timber -> SurfaceResourceState
explicit fresh-world seed + spawn voxel -> finite optional-branch water + six traversal edges -> FluidState + LogisticsState
explicit fresh-world seed + chunk coordinate + authored solid block state + material density -> deterministic mass-backed terrain chunk -> WorldState
player-eye target + carried tool + mining physics -> timed block excavation -> reduced cell mass + carried inventory lot or local loose surface matter
pointed terrain preview / explicit repeated cut -> same held-tool terrain admission (after tree and structural targeting priority) -> original block and tool revalidated per timed batch -> matching completion receipt; no extra extraction rate or hidden geological assay
pointed face + selected finished storage body -> validated adjacent generated-air placement -> located ground storage; exact-local pickup/drop <-> player-carried inventory lot
derived player voxel + persisted opening-access edge -> actor-visible adjacent opening destination/source orientation; generated world + control input + carried load + physiology -> 20 Hz collision-resolved logistics body motion + settled locomotion exertion. Read-only local walk and hypothetical-haul projections check living actor, grounded stance, motion, work, and control-boundary readiness before disclosing a hypothetical load-capacity blocker; a dead player receives `PlayerDead` rather than a misleading overload forecast
generated chunk truth + persisted player body + gravity -> 20 Hz vertical sweep/contact -> logistics body + pending fall impact -> survival vitality
inventory traces -> equipment @ player voxel -> optional structural support
exact-local equipment observation -> player tool/machine selection -> canonical owner action
inventory traces -> finite energy store @ player voxel
carried wooden handles -> timed grounded construction of each 195 g timber roller -> ordered contiguous straight shaft run with exactly one active/supported/undamaged roller per voxel -> opposed located mechanical stores -> one finite energy transfer per endpoint/roller per tick (50 W pre-loss shaft/source draw bottleneck, receiver input power applied after 80% efficiency per segment) + explicit friction sink; the least physically sufficient input delivers each whole-nanojoule output without spending additional energy on rounding plateaus; exact capacity-normalized charge comparison and friction-aware post-transfer equalization prevent reverse-gradient oscillation; co-located endpoint stores compete by greatest delivered work, then least input draw and stable store identity, rather than letting an almost-full first store consume the whole shaft tick; removal or overlapping rollers at an interior voxel interrupt transmission before same-tick settlement
carried timber flywheel stock -> timed grounded construction of each 1.95 kg 1:1 geared junction -> shared mechanical route arbitration. A roller has separate straight X/Z contacts; a gear joins the four horizontal contacts. The route search visits contact states and rejects paths reusing a physical member, retaining one discovered shortest route per port pair; straight gear-free runs retain their existing planner. All mechanical segments share the 50 W draw bottleneck and 80% efficiency per segment. No speed, torque, variable ratio or simultaneous power splitting model is implied.
carried copper conductor winding -> timed grounded construction of each 53.76 g copper segment -> horizontal face-connected graph between exterior electrical-store cells (600 W draw cap, 95% efficiency per segment); bends, branches and loops use one deterministic shortest path per unordered port-cell pair, discovered by breadth-first search from ports with available pre-tick charge. There is no search over all simple paths or alternate same-tick detours under contention; the existing aggregate-work arbitration grants exclusive use of cells and stores per tick. Same-tick dismantling and failures, as well as open conductor isolation contacts, remove cells before route discovery, including recomputing shortest surviving detours. Each contact shares the conductor's 53.76 g embodied stock and switches all four faces together. The persisted utility-blocked flag is valid only on completed exact copper channel or conductor geometry or crafted timber roller/geared-junction geometry; it means a closed water flap, open electrical contact or disengaged shaft coupling respectively. The shaft's existing timber stock can be taken out of engagement without moving the member or adding matter. A disengaged shaft member is excluded from line discovery in both pre-tick and effective topology; alternative usable routes remain eligible. All three controls use the same local living-idle-player, reach, fixed-footing and revision-bound structural transaction. A new empty-hand contextual-use press on a uniquely pointed utility member operates that transaction; repeated held use does not toggle the control or fall through to gathering at that target. New members start unblocked. Carrier-specific profiles and exact winding traces gate eligibility; idle endpoint reservations and charge equalization apply. Both disjoint carriers settle in one prebudgeted energy revision, with separate receipts. No voltage, logic automation, vertical contact or local heat from losses is simulated.
material-backed shaft dynamo or electric motor + colocated mechanical store and electrical store -> optional passive directional carrier conversion. Opposed engaged stationary converters at the same cell interlock both directions, including failed machines. Each converter includes an integral clutch, initially engaged and persisted by equipment identity. The local living idle player can disengage or engage it while standing on fixed ground, using a revision-bound equipment transaction. Disengaged machines neither convert nor interlock opposing machines; their condition and stored energy are unchanged by switching. Copper lift pumps and timber wind drives share this clutch transaction and persisted field. Trusted load rejects a disengaged clutch on all other equipment. Distinct sites may form lossy distributed loops but cannot amplify energy. Pre-tick idle ports and equipment are captured, then current ground clearance, custody, condition, availability and finite charge are rechecked after line transmission and water lifting. Exclude both endpoints of every settled line transfer and mechanical pump drives. Stable machine IDs arbitrate; each machine selects the greatest feasible whole-energy delivery among its available source and destination pairs, with ascending source and destination IDs breaking ties. A machine and its endpoints serve at most once per passive phase. This avoids continually refilling minor passive losses in the first small flywheel instead of charging a larger empty bank. Dynamo input is capped at 150 W with 75% floored efficiency; motor input is capped at 200 W with 80% floored efficiency. Source output power, sink input power and headroom further bound delivery; use the least input that produces the whole-nanojoule delivery. Precheck both owners' revision headroom, settle paired energy update and 1 ppm equipment wear, and expose exact intake, output and loss. Loss leaves the represented energy boundary as friction and electrical inefficiency. Local previews are independent non-reserving forecasts.
material-backed timber wind drive + exposed generated air + colocated idle mechanical store -> external ambient work receipt (8 W breeze, 24 W gusts at pristine condition; scaled by condition) after transmission, lift and conversion settlement. Requires open sky, unblocked upwind inlet, fixed footing and engaged clutch; no capture in calm. Recheck pre-tick eligible ports and current exposure, exclude other used endpoints, limit ingress to input power and post-dissipation headroom; greatest feasible delivery wins with stable store IDs breaking ties. Only the first productive drive per cell captures wind, spending 1 ppm condition per productive tick and exact owner revisions. Ambient work is explicitly outside the conserved stored-energy boundary; no modeled aerodynamic reservoir, torque, wind forecast, or implicit labor. Local charge watches project conditional net gain after line arbitration, passive losses and stable local converter arbitration; water lifts and intervening work can preempt. An exposed engaged rotor with an idle local mechanical port also authorizes a bounded watch while calm, including a colocated idle, engaged, non-opposed dynamo delivering to a compatible electrical receiver. This recognizes installed physical supply without forecasting wind or reserving energy. The watch remains conditional and stops for lost routes, target, attention/survival interruption or its time limit. A full flywheel can replenish drag losses.
carried raw logs/stone -> timed personal shaping (crusher body/jaw/drive handles/pick) + conserved chips -> assembled local tools -> directed excavation of a grade-bearing mineral block -> carried exact ore lot -> player-allocated finite ground bay -> same-voxel stack drop
player-local stockpile stacks + assembled equipment + charged mechanical store + destination headroom -> bounded comminution choices (20 Hz previews defer admission to the next slow boundary) -> validated exact-lot production start -> durable unattended job -> conserved grade and particle-size product in selected output bin
One bounded local reaction order retains original stationary route IDs, exact remaining lot membership/profile and count separately from active job custody. Only actual matching production completion receipts advance progress; after slow-tick settlement and clock advance one fresh player reaction admission may start the next charge. Failed admission waits for explicit local resume; cancellation removes intent, not the admitted job. Future feed, output capacity and energy are not reserved. Trusted load validates count, remaining feed shape and historical IDs, authored reaction and any active job association; changed feed remains a valid blocked intent, never an admission token.
finite fluid store @ world voxel -> exact-local observation -> survival-filtered drinking / structurally supported vessel
carried copper reinforcement -> timed grounded 448 g channel segment -> bounded cardinal run of 1-8 intact, singly occupied, supported cells at the inlet height -> clear lip and vessel one voxel lower. A carried water jar at the inlet can manually deliver exact volume through the existing revision-bound fluid transfer transaction; the route is rediscovered at validation and world/structure/logistics revisions invalidate stale authorization. Stationary unmounted natural basins or ceramic jars supply grounded unmounted natural basins or ceramic jars through the same topology. An optional slow-tick phase after natural water and biological uptake discovers adjacent inlets from the structural-profile and fluid-location indexes; each endpoint and segment participates in at most one transfer in stable source/destination order. The largest exactly mixable volume up to 10 mL fits current source contents and destination headroom; it settles through the canonical fluid-owner paired update with one revision per transfer. Revision exhaustion skips optional flows. Same-tick relay is excluded; broken, lifted, mounted or obstructed endpoints/segments disconnect. Every built copper channel includes a folded sluice flap accounted for in its embodied mass. The structural record persists its utility-blocked flag (initially false), valid only for completed material-backed channel geometry. A living idle player with fixed footing and unobstructed reach may change it through a revision-bound structural transaction; closed gates obstruct both manual and passive routing, and changing the structure revision invalidates outstanding manual-pour authorizations. Receipts expose committed volume, while local source and receiver previews report potential volume without reserving a route. Receiver previews reverse the bounded straight topology and check the same forward planners (including adjacent upper pump outlets); only an exact-local stationary ground jar or natural basin reveals feasible selected feeds before contention. The text collection watch uses the local receiver projection and ordinary control-tick advancement, stopping at target, loss of feasible supply or survival/attention/horizon interruption. The subvoxel channel grade is abstracted; no pressure, retained water or fluid branching is modeled.
material-backed copper water lift pump + ground spring/jar + colocated mechanical store + clear riser and adjacent upper jar/basin or connected gravity-channel outlet -> optional post-gravity transfer. Shared channel routing discovers an intact 1-8 cell level run from the riser to a lower ground jar or natural basin at pump elevation. Closing any gate breaks that route. The integral pump clutch (initially engaged) can be disengaged by a local idle player on fixed ground, preventing both pre-tick admission and settlement without moving machinery, consuming work or changing condition. Capture idle equipment and supply eligibility before the slow tick; exclude fluid endpoints and channel segments settled by gravity delivery, and energy ports used by mechanical transmission on that tick. Shorter routes precede stable destination identity, with each pump, store and channel segment exclusive for the passive transport phase. Exact-volume transfer up to 10 mL per tick is bounded by source volume, sink headroom, exact temperature mixing, available mechanical charge and output power. The one-voxel lift costs 100000 nJ/uL including losses. Precheck energy, fluid and equipment revision headroom, then settle the finite work reservation, paired fluid update and 1 ppm pump wear together. Stable pump/store identities arbitrate competition. Deliveries into a natural basin replenish its existing surface-water custody and are available to subsequent natural recharge, soil exchange and root-uptake phases. Generic fluid stores do not participate as passive water ports. No persistent pipe contents or pressure state.
embodiment -> authored maintenance, disassembly, dismantling, or salvage -> inventory traces
finite energy store -> reserved/consumed process energy -> modeled work/heat or explicit loss sink
hidden geology -> bounded prospecting observation -> geological knowledge -> mining authorization
structure -> support assignment -> source-separated load -> availability/failure consequence
survival reserves + PlayerWorkState -> timed direct labor -> physical operation consequence
survival + logistics + carried inventory -> atomic ordinary player admission
```

When multiple straight shaft runs compete for a roller or an endpoint store, the tick planner
compares feasible whole-energy deliveries before reserving shared capacity. Ranked candidates
incrementally join physical conflict components. Components with at most 16 transfers receive
exact maximum-delivery arbitration, breaking ties by lower source draw and stable priority. For
larger groups, feasible accepted work is retained across candidate additions and component merges:
a weaker shaft cannot reduce aggregate delivery merely by changing the conflict graph. Cached
store and roller occupancy admits disjoint new paths without rescanning every old candidate.
Rejected paths may trigger bounded one- and two-incumbent exchanges; newly merged large groups
and the first exact-to-bounded transition also compare an exact 16-candidate baseline, greedy
completion, and bounded weak-connector partitions. These larger searches are approximations, not
unbounded optimal solvers, and adopt only strictly better delivered work or equal work with less
draw. Disjoint runs can use distinct stores at the same endpoint, receipts retain stable
physical-run order, and no roller or store contributes to more than one transfer in a tick.

Slow-tick shaft transmission spends an energy-owner revision only after accounting for future
production and manual-power completion reservations and unavoidable same-tick passive loss.
If no incidental revision remains, the optional shaft transfer waits without moving energy;
scheduled player work continues toward its completion instead of blocking the entire tick.

Actor-local thermal discovery shares `player_thermal_recipes` and `player_thermal_batch_choices` across player clients. Nominal melting and casting topology requires equipment rated to at least the material fusion boundary; actual feed temperature remains an admission constraint. Text-play construction guidance identifies liquid vessels rated for the melting target or explicitly reports the absence of an authored construction route. Output destinations include accessible phase-compatible stationary custody and the pack; open ground precedes other firing destinations for passive ceramic cooling. Each full-stack or equipment-limited choice is separately checked by the canonical thermal start validator, including energy, capacity and access. Admissible choices project the exact validated job's active duration and consumed or released energy traces, without committing the job. The clients retain exact stack projections and revalidate on execution; menu readiness itself does not reserve matter or grant authority. Graphical schedule rows use the same retained-output local job projection as text play.

These are control paths as well as accounting paths. Planning code inspects the canonical projection at
each edge when the owner exposes one and invokes the canonical transition rather than reaching through to a
later owner.
If a legitimate caller lacks the read surface needed to control an edge without reconstructing private domain
meaning, treat that as control-surface debt under [`DIRECTION.md`](DIRECTION.md), not permission for a parallel
rules implementation.

### Cross-owner edge atlas

Use this atlas when a task is about an interaction rather than a local calculation. The named boundary is the
semantic entry point; inspect its implementation and adjacent tests before reading every endpoint owner.

| Edge | Canonical boundary | Authoritative handoff and continuation |
| --- | --- | --- |
| Survival + logistics + carried inventory -> ordinary player | `validate_admit_player` | Admission authorizes survival reserves, player world position, and the physiology-sized inventory-owned carried stockpile against one pre-admission snapshot. Commit prechecks survival, logistics, and inventory revisions before any mutation. Spatial-proxy gameplay fixtures may seed survival without logistics only when they explicitly do not claim ordinary locality. |
| Explicit terrain input -> generated block world | `validate_generate_chunk` -> `ValidatedChunkGeneration::commit` | A seed, representable chunk coordinate, and registered non-air block state deterministically resolve one compact terrain column. Full-cube represented mass is derived from authoritative material density, persisted section summaries are recomputed at trusted load, and whole-world matter accounting includes generated terrain. Validation rejects existing chunks, unknown states, coordinate overflow, and exhausted revision capacity. Commit binds the world revision and refuses replacement. Generated chunks persist as authoritative world truth; no ambient randomness or generic public cell setter is involved. This proves storage/generation, not streaming, habitat-specific rock strata, richer shapes, or placement. |
| Admitted player + new generated neighborhood -> finite wilderness forage | `validate_generate_natural_chunk` / `validate_generate_player_neighborhood` -> `ValidatedNaturalChunkGeneration::commit`; `AdjacentSurfaceResource::visible_in_generated_world` / `available_visible_surface_landmarks` -> local gathering | Initial natural generation and admitted-player 3x3 demand attach perennial berry/nut shrubs, finite fungal mycelia, and one-time tuber understory opportunities to seeded two-by-two-chunk districts; food, loose materials and water sites are planned together without overlap. Suitable chunks add finite weathered stone parcels beneath actual exposed stone faces with a level approach and deterministic deadwood near seeded trees; the original mixed district material selection remains habitat-dependent. Existing generated chunks do not reroll. A shared 64-voxel, smoothly interpolated seeded moisture field with local elevation defines damp groves, mixed woodland and dry scrub; generated tree species, seasonal canopy width, and the physical food material/yield vary coherently with these conditions. `assess_player_habitat` exposes only the admitted player's local generated-land classification, not remote source coordinates. Terrain-only `validate_generate_chunk` remains safe for pristine opening setup. Patch placement requires genuine stone footing, open voxel clearance, valid material and physical site availability; the surface and world plans commit together under the common revision/occupancy guard. Source provenance starts at world tick zero even for late discovery; re-demand does not reroll the crop or bypass finite seasonal recovery. A living admitted player can observe immediate resource identity and position within two voxel steps and distant coarse material/position landmarks within a 12-cell horizontal square and six cells of elevation, through unoccluded, illuminated generated terrain. The distant projection uses indexed live parcels and the same eye-ray authority as distant water. Death removes generated-world visual sightings until real respawn, matching nearby water and scent senses without changing resource custody. Exact mass, food freshness and acquisition remain exact-local via the existing timed surface-gathering owner. These four food types supply regionally distinct, finite nutritional options. The player also observes nearby living trees by species through a bounded, illuminated, unobstructed trunk-face sightline. There is no simulated wildlife, biological reproduction, remote resource map, or renderer. |
| Generated perennial forage + seasonal weather -> conserved new crop | `apply_natural_forage_cycle` -> `SurfaceResourceState::apply_perennial_cycle` -> `calculate_matter_accounting` | Seeded berry/nut shrubs and fungal colonies own edible first fruit and a finite hidden root/mycelium reserve (half the original fruit), both in exact surface matter custody. Sparse berry/nut patches supply 2.8–4.8 kg of damp-grove berries, 0.72–2 kg of dry-scrub nuts, or 2–3.6 kg of mixed-woodland berries / 0.75–1.5 kg of mixed-woodland nuts (upper bounds exclusive). On 200-tick fronts, unpicked fruit at two days of age (48,000 ticks) withers into the root; active gathering postpones it. Late terrain discovery uses the same original crop age rather than restarting that clock. In spring/summer, depleted shrubs require stone footing, open sky, 10-30 C and habitat-specific recovery (damp grove 800, mixed woodland 1,200, dry scrub 2,400 ticks). Regrown fruit uses the same resource identity but a fresh ripening clock. Open sunlight yields up to one-quarter of original fruit mass from the finite reserve; actual mature tree canopy shade lowers the yield and felling restores sunlight. Fungal colonies follow a separate spring/autumn season and 7-26 C temperature window, prefer shade over sun, and may fruit beneath a roof; their stored mycelium has no photosynthetic input. Natural spring water within a 12-voxel horizontal radius and 3 voxels vertically, whether standing or in its finite shallow catchment, increases the baseline fruit yield by up to 25% at full basin capacity. An empty basin leaves the baseline unchanged. A full vessel nearby is not natural soil moisture. Crop ripening transfers existing roots into fruit; every additional mg of moisture-funded fruit withdraws one microliter of actual basin water into temporary root-zone custody. Soil path resistance and root-floor mass constrain regrowth. Trusted load checks seed-derived site/identity/yield, origin, crop age, cumulative harvest, substrate assimilation and exact matter bounds. No seed dispersal, photosynthetic forage growth, true groundwater flow or botanical reproduction. |
| Exposed timber + living mycelium -> conserved organic residue and biomass | `apply_natural_decomposition_cycle` -> `SurfaceResourceState::apply_organic_decay` -> `calculate_matter_accounting` | Monthly soil-connected digestion depletes real natural, felled or dropped pure-wood log, board, chip or scrap mass, and produces up to one-eighth living biomass, capped by the original colony capacity; the remaining mass becomes material-backed humus at the donor site. Full colonies still decay substrate; exhausted colonies cannot revive. Shared soil path resistance, climate, form-specific rates, surface aging and finite source allocation constrain the transfer. Creation and settlement reserve two surface revisions and all output IDs before mutation. The historical ledger verifies source, colony, output and soil connectivity even after later excavation or relocation. Humus is gatherable loose matter; respiration remains unmodeled. |
| Soil-connected humus + living woodland -> mineral-funded biomass | `apply_natural_woodland_nutrient_cycle` -> surface consumption and world growth receipt -> `calculate_matter_accounting` | Mature humus parcels from decay or ordinary drops release an authored one-percent mineral fraction into growing wood; the other 99% becomes distinct mineral-depleted humus. No processed mass can be reused as a fresh nutrient source. Soil path, season, climate, remaining soil and crown clearance constrain a capped monthly bonus; active gathering and chopping remain reserved. Net external assimilation excludes incorporated minerals. Trusted load replays growth and verifies matching substrate loss, residue, historical locations and soil paths. This is a lumped mineral budget, not N/P/K chemistry or a distributed nutrient field. |
| Moisture habitats + generated terrain -> finite springs | `validate_generate_player_neighborhood` -> fluid/logistics/world atomic commit; `available_visible_generated_water` -> `validate_drink` | Each sparse two-by-two-chunk district selects one candidate stone-footed water pocket. Damp groves receive 5-10 liters, mixed woods 1.2-3.2 liters and dry scrub none. Valid stone footing, open headroom, existing trees, structures, occupants, water and concurrently generated forage all gate placement. One expansion reserves all fluid identities, commits water and location ownership together with terrain and forage, and rejects stale world, surface, fluid or logistics plans without partial mutation. An admitted player can detect actual water only within two illuminated, unobstructed generated-world voxels; exact volume and temperature remain local. Drinking transfers finite microliters through the existing survival custody. No revisit refill, precipitation replenishment, groundwater pressure, flow physics, or renderer is implemented. |
| Weather fronts + generated natural springs -> finite basin moisture exchange | `apply_natural_water_cycle` -> `FluidState::apply_spring_soil_exchange` -> world fluid-volume accounting | On each existing 200-slow-tick (12-minute) regional weather-front boundary, only open-sky natural pools at their original generated location can exchange up to 250 mL. Gusting or air at/above 22 C moves visible water into that source's persisted finite shallow catchment. Cool (at/below 18 C), calm fronts move existing catchment water back to the same pool, at most its empty capacity. Neutral fronts, solid roofs, structural mounting, changed locations or a foreign-fluid fill stop exchange. The moisture ledger is a fluid-owner map keyed only by generated pool IDs, including presently dry pools. Drying fronts also percolate up to 62.5 mL of shallow water above a 250 mL film into the second physical soil horizon; returning fronts recharge shallow pores from that finite deeper store at the same bounded rate after surface discharge. Both horizons respect actual remaining pore capacity, including pending cuts. All transfers settle in one fluid revision, retaining exact world fluid and thermal accounting. Trusted load checks pool identity, original generated location, and catchment bounds. No rain mass is minted, no water is restored from player or kobold consumption, and no full precipitation/runoff/groundwater-flow physics or general liquid evaporation is claimed. |
| Seeded local wind + actual wild food -> ambiguous sensory exploration | `assess_player_weather` / `assess_player_forage_scents` -> `AdjacentSurfaceResource::visible_in_generated_world` -> ordinary timed gathering | The player's local wind has an observable cardinal flow direction, with wind-front changes determined solely by seed, region and calendar. An exact surface-position-index preflight skips wind and corridor traversal when no available berry or nut opportunity lies within the maximum eight-step horizontal and two-step vertical envelope; otherwise a bounded search follows at most eight face-connected air cells in already-generated terrain, with source-local calm, breezy and gusting conditions limiting reach to three, six and eight steps; full terrain, trunks, opaque completed construction and unknown chunks cannot be smelled through. Fresh, finite berry and nut opportunities emit coarse sweet/nut cues only when actually reachable by local air and the observer is downwind of the source's own regional front. Near a 128-voxel weather-region boundary, the local search admits the full eight-step corridor so an adjacent source's gust is not missed; elsewhere the shorter local-wind reach bounds the search. Strength reflects air-path distance and remaining source mass. Spoiled, depleted, consumption-temperature-incompatible and composition-contaminated sources do not emit edible forage cues; the survival owner's shared food-eligibility projection also governs actual den feeding. Wind shifts reorient scent without moving matter. The query exposes at most two kind/intensity cues, never hidden source coordinates, IDs, abundance or freshness. Exact location requires short-range sight; gathering still requires source-local physical custody and the original survival/attention costs. A core expedition witness follows a real seeded source's downwind cue, walks three continuous-body legs under actual 20 Hz controls, reveals the source inside visual reach, and completes timed work with exact save/load and matter conservation. Only the initial favorable downwind start is selected by the fixture; it is not yet a self-directed regional expedition in the maintained opening. This sensory clue is not a simulated gas mass, pathfinding instruction, plant ecology, or navigable regional map. |
| Generated sky + calendar + firelight -> visible resource and nocturnal scout foraging | `assess_generated_skylight` / `AdjacentSurfaceResource::visible_in_generated_world`; `KoboldColony::forage_batch_in_world` -> existing conserved return-edge forage | Generated-world open columns receive direct 0..15 skylight (morning 9, afternoon 14, evening 6, night 0) only while every overhead cell is transparent to the world ceiling; full constructed cover and actual tree trunks obstruct it. Nearby deciduous trees attenuate that direct light according to their existing carbon-assimilated wood stage (crown radius 0-3 cells) and season: full shade in summer, half shade in spring/autumn, none from leaves in winter. Roots are queried from the indexed local x/z footprint rather than an unbounded forest scan. Actual felling removes shade while recovering the tree's exact conserved timber, and mature foliage can conceal food at dusk until the light changes or that tree is felled. Ungenerated authored opening space receives no invented skylight. Sky and finite artificial emitter brightness stay distinct: `assess_local_illumination` retains its fire-based scout-deterrence semantics. Local resource sight requires physical sightline plus either direct daylight or a real powered light source; nighttime food remains in custody and is visible again when physically illuminated. Resident slow-tick sightings, witnessed care and cargo, and audible alarm source coordinates resolve daylight against the settling tick before clock advancement, while normal player queries use the current committed tick. At generated-world night, opening scouts can carry twice their regular real forage batch, limited by the same source mass, den capacity, forage cooldown, danger, movement, and conservation rules. Their route and appetite remain actual resident state, and daytime/authored-graph behavior is unchanged. This is direct sky exposure, not bounced light, cloud attenuation, general night-vision, or complete wildlife ecology. |
| Generated world + calendar + local wind -> player thermal survival | `assess_player_weather` / `assess_player_weather_at` -> `ThermalExposure::GeneratedOpen` or `GeneratedOverheadCover` -> slow survival tick | An admitted player standing in generated terrain observes seeded, region-local ambient temperature, wind and day phase. The immutable calendar and persisted terrain seed determine twelve-minute weather-front changes and seasonal temperature; the shared seeded habitat adjusts local temperature by -2°C in damp groves or +2°C in dry scrub, changing actual open-air thermal demand without new weather state, water or matter. Slow survival uses the conditions of its *destination* tick to scale existing authored thermal loss, retaining real fuel-derived campfire warmth and true overhead-cover effects. The energy owner projects heat only from actual pre-tick passive dissipation of located, unobstructed warmth sources: full contribution at the source voxel, half across one shared voxel face, none diagonally or beyond; overlapping contributions are capped at physiology's maximum relevant heat without a second energy withdrawal. This allows standing next to a campfire rather than requiring overlap with its flame. `assess_player_unheated_comfort_runway` uses current weather for both open and covered conditional estimates and exposes `weather_changes_in` as the bound on their assumptions. Ungenerated opening graphs preserve their prior weather-independent thermal contract. This is a bounded environmental exposure model, not precipitation, humidity, atmospheric fluid transport or a rendered weather layer. |
| Persisted player body + generated world -> visible block target | `ViewDirection::new` -> `raycast_player_block` | The adapter supplies only a normalized millionth-unit direction. The world owner derives eye origin from the admitted player's persisted body stance and authored 1.62/1.27 m eye height, traverses generated cells with checked integer DDA up to the authored 4.5 m reach, and returns the first targetable `FullCube` state with canonical entry `CubeFace`. Exact reach boundary contact is admitted; corner/edge ties have deterministic axis precedence. Missing chunks or vertical authority fail closed rather than becoming transparent air. This is actor-safe observation only and does not authorize breaking, placement, or remote state enumeration. |
| Visible block + portable tool + labor -> partial terrain excavation -> carried inventory or local loose surface matter | `validate_start_player_block_excavation` -> control/slow tick | Admission reruns bounded targeting, proves an authored excavation profile, resolves existing mining hardness/throughput/batch/wear physics, requires exact-local unmounted equipment, and persists target state, represented source mass, tool trace, output custody, and schedule in `PlayerWorkState`. When the complete batch fits carried custody, admission reserves inbound mass plus future inventory/lot headroom; otherwise it reserves future surface revision/resource identity and anchors a `Drop` to the admitted player's work voxel. Completion atomically creates the exact fragmented lot or finite surface record, applies full-interval tool wear, and subtracts the same mass from `WorldState`; sparse cell mass keeps the full-cube collision state until represented mass reaches zero, when the cell becomes air. **Removing the final represented mass** refuses to undermine a finished storage enclosure, rooted tree, or embodied grounded structural member directly above the cell. Partial excavation retains the collidable footing; a paper structural plan does not veto earthworks. Structural-footing legality is also rechecked before excavation-start commit, and the player must dismantle dependent construction before removing its foundation. This is a conservative stability gate, not modeled terrain collapse. Fatal interruption before completion releases a carried reservation when one exists, extracts no matter, and charges elapsed tool wear. Trusted load replays target mass, output-route legality, tool occupancy, physics, schedule, route-specific future capacity, and survival budget. Local drop pickup fills current carried capacity and preserves any remainder under the same surface identity. This is a conserved excavation owner path with control-rate progress and persisted selected-tool context; rendered item entities, adapter feedback, and general block placement remain absent. |
| Player body + generated world + carried load -> continuous locomotion | `advance_control_tick_with_input` -> logistics kinematics/body commit -> next slow survival settlement | Logistics owns the persisted fixed-point body and derives voxel locality from it; generated `WorldState` supplies collision authority; survival owns load-sensitive locomotion cost. Each 20 Hz control sample resolves horizontal acceleration/sprint/crouch, vertical jump/gravity/contact, and deterministic world collision before committing one body update. Standing walk, sprint and crouch apply the same ratio of current load to capacity, so crouched hauling cannot bypass encumbrance; sprint/crouch remain distinct authored unloaded stances. Realized locomotion prices total body load, including carried material and portable equipment, and fractional exertion accumulates until the slow survival boundary. Crossing into another voxel additionally fails closed while exclusive player work is active, while moving carried custody would violate a retained production site or pending mining settlement, or while carried equipment is occupied by work. Persisted opening-access edges are not a movement prerequisite. General pathfinding and autonomous haul routing remain absent. |
| Settled generated-world body + explicit local path -> continuous travel projection | `project_player_walk_path` / `project_player_walk_path_for_load` | Logistics accepts only a caller-supplied sequence of horizontal face-adjacent destinations from a living, admitted, standing, grounded, motionless, idle player at a slow boundary. It reuses the same 20 Hz acceleration, swept collision, gravity, braking, and fractional locomotion accumulation as execution: commanded horizontal movement accrues realized-speed exertion, while passive neutral-input braking may move the body without charging active locomotion effort. Every leg must reach and settle in its requested voxel, the complete supplied path must fit before the next slow boundary, and unexpected falls/overshoot or unavailable world truth fail closed. The read-only result also reserves one logistics revision for each projected body-control sample against all already-promised future logistics changes; near-exhausted trusted-load states cannot advertise walks the authoritative owner would reject. The current-load form prices authoritative carried custody; the explicit-load form can price a hypothetical future haul without fabricating inventory, but derives the fixed body capacity from the authoritative admitted player so callers cannot inflate it. Walking speed and exertion remain load-sensitive. Both preserve the player's settled fractional exertion remainders, expose exact control ticks plus the basal-and-locomotion charge that will settle at the next boundary, and mutate nothing. This is read-only costing of an already chosen local path, not route discovery, traversability generation, path ranking, or general pathfinding. |
| Generated-world fall -> landing impact -> survival vitality | `advance_control_tick` body sweep -> `PlayerFallImpactOutcome` / persisted logistics pending loss -> next slow survival tick | Vertical collision derives impact speed from the downward pre-collision velocity. Physiology authors an 8 m/s safe landing threshold and a deterministic linear vitality-loss curve to lethal loss at the 55 m/s terminal fall speed. A landing emits the impact speed/loss immediately, but logistics persists any nonzero loss until the next slow survival boundary so fatality, active-work cancellation, and other death effects remain inside the existing atomic survival/death transaction. Save/load preserves and bounds that normalized pending loss; `advance_tick` cannot skip it. A landing occurring on a slow boundary is therefore settled at the following boundary rather than retroactively mutating the transaction that preceded contact. Ordinary jump landings remain below the safe threshold. This is fall-impact injury only, not armor/protection, fire/suffocation damage, corpse/respawn, or a general damage model. |
| Opaque overhead geometry -> survival thermal exposure | `assess_player_overhead_cover` -> `advance_simulation_tick` -> `decide_survival_tick_with_local_heat` | Logistics requires generated world truth above every body-footprint cell, then scans each footprint column from the body top to the world's sky limit for either an opaque block or an Active structural member intersecting that in-world vertical interval whose cross-section spans that member's full horizontal voxel footprint; Planned framing does not protect the player. Missing world truth fails closed as open exposure. Survival owns the authored consequence: cover reduces per-tick comfort loss, local heat remains a separate additive source, and cover never creates warmth. The lived fresh-world worksite carries its existing field box and fire forward into construction: the player consumes staged logs first, gathers the remaining timber/stone shortfall, earns the adze from the nine board batches justified by the 6.5 kg panel, builds a three-member support chain, and places that roof through ordinary direct control; a continuation from the completed camp state observes the authored 1000 -> 300 ppm/t exposure reduction after finite fire warmth is gone. Its covered hour remains comfortable without refueling, whereas matched unbuilt/no-fuel exposure becomes chilly; one additional real fuel charge in an unroofed camp is warmer in that same hour. This is overhead refuge, not walls, insulation, weather, or enclosure. |
| Local loose surface matter <-> carried inventory | `player_surface_gathering_options` -> `validate_start_player_surface_gathering_option` -> tick; `available_player_world_drops` -> automatic control pickup; `validate_drop_player_material` for direct carried-material release | Surface custody preserves exact material profile, provenance, ambient-equivalent storage age, remaining mass, lifecycle, and position. Local `Opportunity` records and `Drop` records requiring deliberate pickup project into actor-facing gathering options that keep authored method identity private while exposing commodity, remaining opportunity, direct-use batch, maximum batch, exertion, and duration for a chosen amount. Options are surface-revision-bound; start rechecks the selected option before canonical gathering admission proves exact locality, method/commodity compatibility, batch size, carried capacity, lot/revision headroom, and player attention while reserving destination capacity. Slow completion restores the exact parcel into inventory and depletes the source. Ordinary automatically collectible `Drop` records are excluded from the gathering catalog; their exact-local projection supports control-rate transfer of `min(remaining drop mass, current carried available capacity)`, leaving any conserved remainder under the same identity. Direct material drop consumes the selected semantic commodity as exact current lot slices, preserves temperature/composition/particle state/provenance/storage history, and derives a fixed two-second automatic-pickup delay from the committing control sample. Its authorization binds both the combat revision and that exact control tick, so a transfer validated earlier cannot shorten the finite pickup delay. The drop projection distinguishes `automatic_pickup_ready` (delay elapsed, even if the pack is full) from `automatic_pickup_preflight_ready` (the shared physical gate for a living player, an unoccupied striking hand, current pack space, owner revisions, safe hand temperature, gathering claims and elapsed delay). Neither read authorizes inventory lot allocation or wins competition among simultaneous drops; control pickup still owns that decision. Slow stepping remains valid while no local drop can become pickup-eligible before the next simulation boundary; otherwise exact control stepping is required. Natural opportunities never auto-pick; the explicit-method gathering wrapper remains only as a lower-level subsystem boundary. |
| Hidden geology -> acquired knowledge | `validate_start_field_prospecting` -> tick | Player work owns the timed action; completion records bounded actor-safe observations in `GeologicalKnowledgeState`. Hidden deposit identity never enters the observation. |
| Acquired knowledge -> extraction authorization | `resolve_mining_target` | Produces actor-safe `MiningTargetResolution` from legitimate evidence without transferring custody or exposing hidden deposit identity. |
| Geology + equipment + labor -> mining work -> inventory | `validate_start_mining` -> `advance_tick` | Admission binds requested effort, tool, destination, labor, logistics, and output reservation in `MiningJobRecord`. Completion extracts the bound matter and ordinarily settles it directly into the reserved inventory destination; `MiningOutputReceipt` on `TickOutcome::mining_output()` reports the exact contribution plus its merge-aware surviving lot identity. |
| Mining recovery custody -> inventory | crate-owned `advance_tick` settlement retry | If a post-admission physical blocker or same-tick inventory owner prevents landing, extracted matter remains in durable mining-owned awaiting-settlement custody with its reservation and future headroom. Later ticks retry the internal settlement automatically after the blocker clears. Recovery yields for that tick when production, surface gathering, enclosure dismantling, or fatal-work cancellation already owns an inventory mutation, then retries afterward rather than invalidating another owner's revision-bound plan. If the reserved destination is carried custody, player movement waits for that retry so unsettled matter cannot change world locality or enter the moving load after locomotion cost was projected. This boundary is not a second player command. |
| Local ground storage <-> player-carried inventory | `validate_place_player_storage[_at]` / `validate_place_player_storage_from` / `AppState::available_local_ground_stockpiles` -> `project_material_stacks` -> `validate_pickup_stack_from_ground` / `validate_drop_stack_to_ground`; exact-lot variants remain available to lower-level callers | Finished authored storage placement consumes its exact enclosure body from carried or exact-local unmounted custody, derives authored capacity, and applies the storage profile as one player action; direct contextual placement first raycasts a visible block, derives the adjacent face voxel, requires generated air plus no player-body or stationary-object overlap, then enters the crate-owned exact-position storage path. The empty target allocation is an internal transaction rather than a visible placement step. Observation exposes stationary stockpiles only at that voxel and excludes carried custody. Inventory projects revision-bound familiar stacks using the same physical merge compatibility as authoritative lot coalescing, keeping lot membership private while exposing meaningful profile/provenance facts; projected partial-mass requests resolve back to deterministic exact lot slices and reject stale inventory revisions. Logistics proves same-voxel transfer access, then delegates canonical relocation/storage semantics to inventory. When complete player admission exists these direct mutations require a living player and bind the survival revision through commit; controlled logistics-only fixtures retain subsystem-local admission. Carried-load changes take effect immediately in custody; subsequent 20 Hz locomotion samples price the resulting current load instead of relying on a reserved multi-tick movement budget. Coordinate-taking ground allocation and existing stockpile/fluid location are crate-owned world/bootstrap boundaries; maintained external gameplay fixtures can reach them only through pre-admission `gameplay_fixture` adapters. |
| Canonical carried custody -> persisted quick-access context | `validate_set_quick_access_slot` / `validate_select_quick_access_slot`; `PlayerDirectControlInput::{with_quick_access_slot,with_primary,with_secondary,with_drop_active_selection}` composes canonical owner operations | Logistics stores nine `PlayerActiveSelection` bindings and one selected slot. Equipment bindings reference exact carried identities; material bindings reference authored `CommodityKey` rather than `MaterialLotId`, so lot split/merge cannot invalidate intent and temporary depletion may preserve a material binding. Rebinding moves a semantic selection instead of duplicating it, equipment drop clears any bound slot, and trusted load rejects invalid/duplicate bindings. A control sample applies slot switching before primary/use/drop, so ordinary number-key plus action input observes the newly selected context. Selected-material secondary use can also discover a unique authored single-input combustion store to assemble from carried material, or fuel one unique exact-local combustion store whose authored fuel matches the selected commodity; ambiguity rejects instead of choosing a store/definition by ID, while energy/inventory owners still validate exact material, locality, capacity, conservation, and revisions. When a contextual secondary action resolves to slow work off-boundary, logistics also retains exactly one one-shot request until the next slow boundary, reserving its clear revision and snapshotting voxel, active selection, and direction so execution can reject changed context and re-resolve current owner facts. `project_player_inventory` joins hotbar bindings with carrying assessment, carried equipment, familiar stacks and exact-local containers without owning custody. Primary, secondary and drop still delegate to the same excavation, consumption/placement, equipment and material owners. |
| Projected food stack -> timed eating | `project_player_inventory` / `MaterialStackProjection` -> `validate_eat_stack_to_full` -> `validate_eat` | The caller chooses one visible physical/freshness cohort rather than a lot ID. The revision-bound projection resolves only the requested mass into deterministic exact lot selections, then canonical survival validation owns freshness, temperature, intake bounds, attention, schedule, physiology and conservation. A stale projection fails before admission. |
| Carried inventory -> personal manual craft | `player_manual_craft_options` -> `validate_start_player_manual_craft` / `validate_start_player_manual_craft_from_stack` -> `validate_start_manual_craft` | The player-facing catalog derives current batch availability from the admitted player's carried stockpile. Durable homogeneous input uses deterministic owner-private lot selection from recipe + nonzero batch count; age-sensitive/freshness-relevant input instead requires one current `MaterialStackProjection`, whose inventory revision and commodity are rechecked before its private lot slices are consumed. Optional equipment is an exact ID and passes the existing locality/capability/occupancy checks. Outputs route in place to carried custody, with production reservations, player attention, survival budget, schedule, conservation, and stale-state rejection unchanged. |
| Local equipment -> player operation | `AppState::available_local_equipment` -> operation-specific projection/resolver/validator | Observation exposes equipment only at the admitted player's exact voxel, including portable equipment currently in player custody, and does not authorize use. Prospecting composes this into `player_prospecting_options`: required techniques remain visible by accepted authored instrument definition, while currently usable instances are limited to exact-local, idle, unmounted equipment whose condition can survive the full survey. Actor policy may select a local tool or machine from current definition/condition state without retaining a fixture or assembly identity; the owning operation rechecks locality, occupancy, condition, support, and capability at admission. A carried tool occupied by active work is unavailable for another operation, and active slow player work prevents voxel departure. |
| Inventory + providers -> production work | resolver-specific `Resolved*` / `ProcessResolution` -> `validate_start_process*` | Start moves exact input into production work-in-process and binds output reservations, provider occupancy, finite-energy consequences, and site coherence in the durable job. A loose stationary output in a generated column requires fixed collision footing immediately below its exact storage voxel, not merely support somewhere under the player's body; footing reserved for complete removal is unavailable. Admission binds world and structural revisions, and trusted load rechecks retained output footing. An abstract output reservation prevents subsequent terrain generation that would bury or strand it. Unmounting a suspended output destination requires a valid ground fallback; carried custody and explicitly supported destinations retain their own admission rules. Player-authorized loading of a new unattended machine batch requires an idle living actor with no prepared strike, and binds survival, player-work, and combat revisions through commit. Subsequent unattended processing does not occupy player attention; controlled actorless starts remain available through the capability boundary. |
| Initial wilderness input -> opening world custody | `validate_generate_initial_wilderness` | Before admission at tick zero, an explicit seed and spawn voxel deterministically authorize a bounded six-edge opening graph with finite food, material, water opportunities, and one kobold den on a material leaf. Validation requires pristine surface, fluid, logistics, and kobold states; commit prechecks material owners and logistics before applying their changes and the initial patrol. The scout begins at tick 180, moves every five slow ticks along authored physical edges, prefers edible recoverable loot over inert parcels at equal distance, and can divert up to two additional edges for unattended loose caches while preserving its original route. It carries portable parcels whole or splits bulky drops into den-capacity-bounded recoverable portions, forages finite natural sources, retreats from defended terrain, and uses a persisted caution interval. When thirsty, it favors safe, drinkable water on its next main-route patrol cell over an equally distant side excursion; blocked, scalding or unwithdrawable main-route water still permits a real side-route search, and only a reached source can be consumed. Player shoves and carried club/spear strikes provide nonlethal close contact and resident startle/stagger reactions. Player sight of the scout and watchman resolves their actual two-cell-high bodies, so a head visible above low cover remains observable; exact identities of loose cargo at their feet still require a sightline to the ground cell. Den-care eviction and spoiled-food discard likewise reveal displaced parcel identities only when the moved parcel's actual destination is visible, not merely the scout's original den. A cargo parcel released at a visible patrol source remains reportable there even when the scout retreats into an unseen destination, without disclosing the destination or hidden movements. A full two-cell wall conceals the resident without stopping its independently legal patrol. General pursuit/pathfinding, physical wounds, and wider ecology remain absent. |
| Opening water -> player locality -> survival hydration | `available_adjacent_drink_sources` / `available_visible_generated_water` -> `advance_control_tick_with_input` -> `AppState::available_local_fluid_stores` / `available_local_drink_sources` -> `validate_drink*` -> tick | The adjacent opening observation surface is bound to the admitted player's actual voxel and reveals only edge-linked drinkable source identity/fluid/position, not exact volume or temperature. Separately, world-owned generated-water sight uses the same two-step visible, lit, unoccluded neighborhood as generated surface-matter sightings, without requiring a traversal edge or scanning remote fluid custody. A visible water source remains visible even when its temperature is unsuitable for drinking: sight reveals location, not safe consumption. Rock, darkness and distance conceal sources. Both queries are observational, not authorization. Terminal vitality suppresses both water and loose-surface sightings until respawn; controlled logistics-only capability fixtures retain the opening observation contract without a survival actor. Continuous body movement pays canonical load-sensitive locomotion cost while generated terrain/collision controls locality. Exact-local observation then exposes finite contents; drink admission rechecks locality, volume, temperature, serving limits, physiology, attention and reserved survival revision headroom. When empty-hand use can drink or gather at one voxel, the contextual resolver previews each option through its canonical owner's full admission checks without committing or authorizing off-boundary work; impossible water or gathering does not create artificial ambiguity, and the selected action is revalidated at the next slow boundary. Water-only failures retain their specific typed rejection. A generated finite pool proves ordinary opening water access, not general hydrology or remote source discovery. |
| Production work -> inventory / equipment / energy | `advance_tick` completion | Completion routes exact outputs, applies equipment/energy consequences, releases occupancy/reservations, and emits `ProcessCompletion` with inventory landing identities. |
| Fatal survival -> active player work | `advance_tick` fatal-work planning | Work due on the fatal tick completes first. Otherwise each work owner applies its declared suspend/cancel/release semantics, settles physical equipment consequences for elapsed active ticks, and preserves represented custody plus trusted-load validity. A provisionally resumed unfinished manual-production job cannot become unstaffed when the player dies: its persisted suspension changes to player-labor unavailability, retaining the exact WIP and output reservation for canonical resumption after respawn. A manual job due on the fatal tick still completes. |
| Inventory -> equipment embodiment | `validate_assemble_equipment` / `validate_upgrade_equipment` | Exact material traces become equipment embodiment; assembly establishes world custody when logistics exists, while upgrade preserves equipment identity/location and adds the authored trace. The owner boundary remains available to controlled actorless/partial fixtures, but a fully admitted player must be living and the authorization remains bound to that survival revision until commit. |
| Equipment embodiment -> inventory recovery/service | `validate_player_disassemble_equipment` -> `validate_disassemble_equipment`; `player_equipment_maintenance_options` -> `validate_start_player_equipment_maintenance` -> `validate_equipment_maintenance` | Player recovery sends one visible stationary local equipment instance to carried custody while canonical disassembly still decides exact intact-versus-worn recovery, capacity, locality, occupancy, structural consequences, survival, and stale-state legality; worn component-replacement tooling therefore returns its working component as authored scrap rather than pristine stock. The player service catalog exposes idle exact-local worn equipment, authored replacement/spent commodities, required replacement mass, target condition, duration, whether current carried stock can satisfy the canonical resolver, and the complete current admission result. Both the catalog and service start use the same resolver and validator. The equipment upgrade catalog likewise retains material-only readiness for planning and includes the full typed admission result, reusing the selected material rather than resolving it a second time. Starting service uses carried custody for replacement supply and spent-material return while the existing maintenance validator still owns locality, purity, occupancy, survival, exact material exchange, timing, interruption, and condition recovery. Actorless/partial controlled disassembly remains an owner capability boundary. |
| Inventory -> finite energy-store embodiment | energy-store assemble/upgrade/disassemble validators | Exact traces cross between inventory and `EnergyState`; lifecycle operations preserve or retire identity/location according to the validated transition. Controlled actorless/partial lifecycle operations remain valid; once ordinary player admission exists the validators require living survival and bind that revision through commit. Disassembly recovery into carried custody rechecks exact player-local destination access, capacity, and owner revisions; later locomotion prices the changed carried load through the continuous body path. |
| Enclosure matter <-> storage profile | storage-enclosure build/dismantle validators -> tick | Inventory remains matter owner; timed dismantling checkpoints exposure, restores ambient storage, and lands exact enclosure matter in the reserved recovery destination. |
| Inventory/equipment/fluid -> structural load | owner-specific support validators | Endpoint owner retains object custody; `StructureState` owns source-separated load and support consequences after final aggregate-load validation. Controlled support setup remains owner-level before ordinary admission; once a full player exists, direct support changes require living survival and reject stale survival snapshots before mutation. |
| Player physiology + equipment -> stored mechanical work | `validate_start_manual_power` -> tick | Player work owns pending generation; active ticks incur physiology and equipment wear, while completion deposits the exact admitted work in `EnergyState`, releases attention, and emits `ManualPowerOutcome`. |
| Inventory/fluid -> survival consumption | `validate_eat` / `validate_drink` -> tick | Accepted matter/fluid enters pending survival custody; timed installments grant physiological benefit and terminal totals retain represented consumed custody. |
| Authoritative owners -> accounting | matter/energy/fluid accounting functions | Read-only reconciliation derives totals from owners and never authorizes or stores custody. |

Operations that share ownership, custody, and failure semantics reuse the same edge contract.

#### Destination landing identity

Inventory ingress already resolves merge-aware persistent identity. `apply_material_ingress` returns one
surviving `MaterialLotId` per admitted parcel, reusing an existing identity when compatible matter coalesces.
Reserved delayed ingress uses the same rule: `apply_reserved_deposits` returns one inventory-owned receipt per
reserved request, containing one surviving identity per admitted parcel in request order.

Production completion composes those receipts into `ProcessOutputLanding` values keyed by stream/destination;
each `ProcessParcelLanding` pairs the exact `MaterialLotSpec` contribution with the surviving lot identity.
Mining completion likewise returns its exact mined `MaterialLotSpec` plus one merge-aware surviving identity in
`MiningOutputReceipt`. A landing identity may therefore refer to an existing lot when compatible matter
coalesced. Other delayed custody edges needing the same answer propagate this inventory-owned result
rather than infer a new lot from pre/post stockpile contents or mint a coordinator-owned identity.

For multi-stream/multi-parcel production, preserve correspondence between `(job, stream, parcel contribution)`
and the surviving lot identity even when several contributions resolve to one lot. The contribution's mass and
material profile remain those of the authoritative resolved output; the landing identity identifies the durable
inventory record that now contains that contribution.

## Physical quantities

| Type | Unit | Storage |
| --- | --- | --- |
| `Mass` / `AggregateMass` | milligram | `u64` / `u128` |
| `Temperature` | absolute millikelvin | `u32` |
| `Energy` | nanojoule | `u128` |
| `PreciseEnergy` | derived nanojoules + femtojoule remainder | `u128` + normalized `u32` |
| `Pressure` | pascal | `u64` |
| `Area` | square millimeter | `u64` |
| `Length` | micrometer | `u64` |
| `Acceleration` | micrometer/second² | `u64` |
| `Speed` | nanometer/second | `u64` |
| `Force` | millinewton | `u128` |
| `Power` | picowatt | `u128` |
| `Volume` / `AggregateVolume` | microliter | `u64` / `u128` |
| `MassSpecificEnergy` | nanojoule/milligram | `u64` |
| `MassFlow` | milligram/second | `u64` |

Potentially overflowing arithmetic is checked. Conservation-sensitive systems account from authoritative
owners rather than cached totals. Finite energy stores transact authoritative whole-nanojoule `Energy`.
Read-only derived thermal accounting uses `PreciseEnergy` when material composition or fractional-milligram
fluid mass can imply sub-nanojoule energy; narrowing to `Energy` is allowed only when the exact femtojoule
remainder is zero.

## Materials, inventory, and geology

### Materials and lots

Materials and forms are immutable definitions. A runtime commodity exists only for an explicitly authored
`CommodityKey`; independently valid material and form IDs do not imply a valid pair. Forms declare phase,
particle-state policy, cohesion, and whether their physical form is residual; material identities may also be
residual (notably slag). `MaterialRegistry::is_residual_commodity` classifies authored chips, scrap, tailings,
exhausted tailings, and slag without converting them into another custody type. Residue can still be recovered
where a real recipe consumes it. Rigid infrastructure inputs must be consolidated non-particulate solids.
Materials with an authored edible form are excluded from infrastructure embodiment until embodied perishability
is modeled.

`MaterialComposition` is an exact normalized mass-fraction vector. Mixed matter preserves composition rather
than inventing synthetic materials. Particulate state uses validated non-overlapping size classes; thermal state
is phase-aware.

`MaterialLotRecord` owns stored matter: stockpile, commodity/profile, mass, temperature, composition, particle
state, provenance, and storage exposure. Coalescing is allowed only when physically relevant profiles are
compatible. Lot IDs identify persistent distinct lots; merge-aware ingress returns the surviving identity and
allocates a new ID only when a distinct lot persists.

### Inventory

Stockpiles own finite capacity, containment, preservation profile, optional material-backed enclosure,
inbound reservations, and derived indexes. Inventory owns material custody; feature owners authorize movement via
explicit ingress, egress, reform, relocation, or reserved-output operations.

Same-material reform may change form without changing phase and preserves temperature, composition, particle
state, provenance, and storage history. Phase change belongs to thermal processing.

Solid lots of any authored material/form in unsupported, unenclosed stationary stockpiles
at generated positions cool on each 20-slow-tick boundary (72 simulated seconds), excluding
lots newly created on that boundary. The inventory owner subtracts the positive temperature
excess over the greater of generated regional air and the nominal stock temperature (293.15 K),
divided by 30, rounded upward to a millikelvin, without crossing that floor. This bounds the
model to excess-heat removal; nominal-temperature raw stock and ordinary production batches
retain compatible temperature cohorts until two-way environmental exchange and mixing exist. One inventory revision covers the batch, subject to reserved-work revision
headroom. Lot identity, mass, composition, and storage history do not change. Removed thermal
energy leaves explicit accounting as environmental dissipation. This is a one-way lumped sensible-cooling model, not local radiant heat exchange, ambient warming, drying, or passive phase change. Carried, enclosed and supported lots, liquids, gases and loose surface drops do not use this path. Exact-local
cooling estimates reuse the recurrence at constant air temperature and never authorize handling.

Storage exposure is checkpointed when the effective preservation multiplier changes. Equivalent physical
histories remain equivalent across relocation, reform, split/merge, and enclosure changes. Edible-material
history survives non-edible intermediate forms. Freshness projections use the same rational history arithmetic
as authoritative aging and are disposable read-side evidence, not construction/admission authority.
Visible stack projection groups authoritative lots by their complete physical profile and, for any
material with an edible form, equal current-and-future storage-exposure cohorts. The deterministic
index preserves first-lot stack order and exact private lot membership without a linear scan of
candidate stacks per lot; it owns no additional persistent material custody.

For deliberate eating, a visible `MaterialStackProjection::choice()` carries only the
source stockpile, projected index, inventory revision and simulation tick. Inventory
reprojects and rejects stale choices before the canonical eating owner validates
freshness, reserves, attention and matter transfer. This preserves the selected
physical cohort instead of guessing among equal-commodity stacks or retaining
private lot identifiers in input. `SecondaryControlIntent::drink_source` similarly
names one finite fluid store for the existing local drinking validator. Both explicit
choices are transient 20 Hz control intents, not new persistent inventory or fluid state.

Material-backed storage enclosures own exact consolidated assembly traces and an authored storage profile.
Both ordinary player placement and in-place construction select exact hand-safe body cohorts at or below 353,150 mK.
At the player's own voxel, both assembly paths require actual body contact with fixed ground as well as fixed support
beneath the custody site. Merely sharing a supported voxel during a jump is insufficient. Pointed placement instead
proves its distinct target cell and its fixed footing.
An older hot lot cannot block construction when enough newer cool material is present; hot-only stock returns a typed
construction-material cooling rejection without allocating or modifying custody. Construction moves the selected
traces into stockpile embodiment after verifying current contents fit the completed enclosure. Dismantling is timed
player work: the enclosure remains active until completion, then exposure is
checkpointed, ambient storage is restored, and exact enclosure traces land in the reserved recovery destination.
General demolition is a different, absent authority. Liquid-only enclosures are non-preserving and cannot accept solids. The 80 g refractory vessel embodies a cooled 1.6 kg fired ceramic crock body and accepts liquid material up to 1,450 K. Dismantling checks every remaining lot against the dry profile restored at completion, so liquid contents must be removed first; reserved inbound matter blocks dismantling, and new production output cannot target a dismantling enclosure. Exact-local thermal batch routing validates both input and destination access, then uses the canonical thermal resolver and production reservation. Melting cannot route into solid-only carried storage. Casting can draw from the vessel and return cooled solid metal to carried storage. The separate drafted crucible consumes a fired crock body, stone and clay binder, has 20 g throughput capacity per batch and a 1,450 K temperature limit, and draws finite heat from the fueled pit-kiln hearth. Its dedicated heat-transfer capability prevents the ordinary lower-temperature pottery kiln from acting as a metal furnace; pure-metal remelting does not model ore reduction, fuel chemistry, atmospheric oxygen or passive cooling.

The timber drag tray is an ordinary solid-only storage enclosure (4.8 kg boards and 800 g handles, 60 kg contents, no preservation multiplier). A living, settled, empty-handed player may pull it from a cardinally adjacent same-elevation generated cell into their own cell. Both endpoints require clear generated air, fixed footing, no materialized member or resident occupancy; the receiving cell cannot contain other embodied storage, supported stockpiles, equipment, energy or fluid stores. Mounted trays, active production source or output references, reserved inbound capacity, personal work and pending interactions block movement. A pull atomically changes the existing logistics location and its derived index, retaining the inventory record, all lot identities and embodied materials. It charges immediate survival exertion (100 J plus 40 J/kg gross mass, 100 microlitres plus 8 microlitres/kg rounded up), sharing the reserve check that protects already-incurred locomotion costs. It does not move the player or advance the clock; each real approach is ordinary locomotion. The text route composes at most 32 individually prechecked ordinary walks and revalidated pulls, with no rollback of successful prior cells. No new persistent runtime fields. Unmounted trays can be ordinary stationary production containers while stopped; no suspended transport, automatic following, slopes or autonomous transport is implied.

An authored `residual_only` storage enclosure uses the same material-backed stockpile owner and finite inbound
reservations. The clay-lined spoil bay is an ambient dry-storage site with 80 kg capacity, constructed from a
3.2 kg timber bulk-crate body and 4 kg packed-clay lining. Unlike preserving food containers, it admits only
authored residual commodities (including recoverable chips and offcuts). Canonical ingress, relocation, and
production-output reservation reject ordinary products; enclosure construction checks already-owned contents,
and trusted load rechecks retained lots against the immutable enclosure definition. The 300 kg stone-lined ore bin uses the same restriction gate for authored ore, crushed and concentrate forms; it embodies 3.2 kg boards and 6 kg stone. Incompatible current contents, transfers and reserved outputs are rejected, and trusted load rejects incompatible retained lots. Feedstock selection is by physical form, not ore purity or elemental composition; crushed gangue and slag qualify. It has no food preservation bonus or automatic sorting. It is containment, not
deletion, treatment, hydrology, leachate control, or a pollution simulation. Recoverable residues can be moved
back to ordinary storage and fed to existing real recovery processes.
The explicit `SecondaryControlIntent::place_storage(definition, direction)` resolves a pointed,
terrain-supported voxel and then performs the same owner-validated, atomic material-backed
placement as single-body selected-material storage. This is necessary for multi-input structures
such as the spoil bay: selected material alone cannot distinguish several constructions sharing
timber and clay inputs. It requires carried construction stock and produces the existing
`StoragePlaced` or typed placement rejection outcome; no additional material or state is granted.

Supported stockpiles contribute stored matter plus enclosure matter as structural load. Stored-mass and support
consequences commit atomically.

### Logistics

`LogisticsState` owns the player's persisted fixed-point body state, the inventory-owned carried stockpile
identity, stationary stockpile locations, equipment locations, energy-store locations, fluid-store locations,
fractional direct-locomotion exertion awaiting slow survival settlement, at most one off-boundary one-shot
contextual-use request, and a monotonic revision. The body stores
a bottom-center `WorldPoint` in nanometres plus signed horizontal/vertical velocity and standing/crouching stance; existing voxel-locality
rules derive `PlayerLogisticsRecord::position()` from that point rather than persisting a second position.
Logistics does not duplicate lot contents, equipment condition, stored energy/fluid, or capacities.

Built-in physiology authors a 0.6 m body width; 1.8 m standing and 1.5 m crouching heights; 1.3/4.3/5.6 m/s
crouch/walk/unloaded-sprint speeds; 20 m/s^2 horizontal acceleration; 5.0 m/s unloaded and 4.6 m/s fully loaded
jump launch speeds; and a 55 m/s fall-speed cap. Carrying continuously slows both walking and sprinting;
at full capacity the targets are 2.5 m/s walking and approximately 3.26 m/s sprinting. Sprinting
retains a speed-versus-exertion choice without bypassing the carrying penalty.
`advance_control_tick_with_input` consumes normalized fixed-point world-space
intent, moves horizontal velocity toward the stance/load target, applies grounded jump impulses and gravity over
the exact 50 ms interval, and sweeps the active-height body X then Z then vertically against `FullCube` collision.
Grounded acceleration and braking use the weakest fixed surface contacted by the continuous body footprint. Exposed soil in rain uses 80% of the authored horizontal acceleration, downpour 65%; exposed snow uses 55% on any fixed surface. Covered contacts and other footing retain the base limit. The same norm limit applies to turning and stopping; stance/load target speed, air control, jump impulse, crouch edge safety, and collision remain unchanged. Current seed/calendar precipitation and sky obstruction determine the read-only traction assessment; there is no accumulated mud, snow depth, or persistent wet terrain field.
Standing up is refused when the taller envelope collides; crouching refuses a horizontal move that would remove
support under the current foot plane. Missing destination chunk truth and cells outside the supported vertical
world range are hard collision boundaries rather than air. In generated columns, player admission, chunk
generation, and trusted load also reject body envelopes extending beyond that vertical range.
Trusted load bounds persisted velocity, locomotion fractional state, and pending normalized fall injury;
trusted load/chunk generation reject body/terrain overlap, and player admission/chunk-generation tokens bind
the opposite owner revisions so a validate/commit race cannot create an overlap. Downward landings expose the
pre-collision impact speed. Impacts above the authored 8 m/s safe threshold queue deterministic vitality loss,
scaling linearly to lethal loss at the 55 m/s fall-speed cap, and survival settles that persisted loss at the next
slow boundary so existing death cleanup remains atomic. Step-up, broader partial shapes, accumulated surface wetness/snow, protection,
and demand streaming remain absent.

Direct horizontal locomotion reuses the authored load-sensitive effort rather than bypassing survival. Each moved
control step scales that effort by realized speed, so sprinting costs more than walking at the same load, and accumulates exact control-rate fractions in logistics,
and settles the accumulated energy/hydration cost into the existing slow survival tick every 72nd control step.
No second metabolism clock exists. If the same boundary kills the player or claims slow work, the current direct
input is discarded in favor of the neutral body plan so slow-state consequences cannot be followed by a stale
post-transaction movement impulse.

Player-context operations use shared access checks: carried inventory is implicitly local; other targeted
stockpiles/equipment/energy/fluid stores require an explicit location at the player's voxel once player logistics
is initialized. Controlled capability fixtures may remain locationless only when they are not claiming ordinary
player access.

Ground pickup/drop requires player and loose stockpile at the same voxel and delegates exact matter relocation to
inventory. Exact-lot, stack and quick-move ground transfers reject a raised melee weapon before inspecting material
contents, and their commit tokens bind the combat revision so a weapon raised after authorization cannot permit a
stale transfer. The same prepared stance also suspends automatic world-drop pickup until it is released or cancelled.
Carried-load changes are immediate custody changes; continuous locomotion prices the resulting current
load on subsequent 20 Hz control samples rather than reserving a multi-tick movement budget. Equipment and
energy-store disassembly recovery likewise uses current carried capacity and owner revisions. Physical
support mounting, unmounting and equipment relocation preserve existing world positions. They
reject the admitted player's prepared melee stance and bind combat and player-work revisions
across authorization and commit. Unrelated timed work may coexist with support reconfiguration,
subject to each asset's occupancy, projected load, and retained completion obligations. Headless
support/load operations remain available. Assembly establishes player-local world custody for newly created
equipment/energy stores; disassembly removes that custody. Material-backed assembly, upgrade and disassembly
reject a prepared melee stance for an admitted player, and their commit tokens invalidate if combat state changes
after authorization. Dismantling the specifically prepared weapon retains its targeted occupancy rejection.
While preparation is active, the player cannot pick up or drop equipment, or drop carried loose
material; both custody operations bind the combat revision across validation and commit. Quick-slot
selection does not cancel preparation; release still checks carried custody and selection again. Trusted
load requires the prepared weapon to exist at windup, remain carried and unbroken, and have no
other task occupant; the selected slot need not still point to it. Headless material-to-equipment
and material-to-energy execution remains permitted.
Both material-backed storage creation at a chosen voxel and in-place enclosure construction refuse a prepared
melee stance for an admitted player; their authorization tokens bind combat revisions as well as the existing
control-time and custody checks. Headless in-place enclosure construction retains its owner-level capability.
The storage owner uses the generated world's full-cell collision assessment, which includes living tree roots and
trunks even though their generated block state is air; player-facing pointed placement independently checks the
same trees and nearby physical occupants.
The familiar maximum-fit quick-move first checks player authorization and exact-local ground
access, then verifies that its selected stack still belongs to the current inventory revision
before reporting destination capacity or delegating an exact inventory relocation. A stale stack
cannot be interpreted as a current full-container result.

Co-located stationary containers also support direct hand transfer of a selected solid stack.
Both endpoints require exact player locality and the existing hand-work guards; the material
must be hand-safe and the amount cannot exceed the player's current pack mass capacity per move.
This does not require free pack space or create intermediate carried lots. Quick-move limits
the transfer to the lesser of stack mass, destination free capacity and that hand-transfer limit.
Exact relocation preserves material composition, temperature, provenance and storage age, updates
both stockpiles and any support loads atomically, and retains the existing destination footing check.

Pointed storage placement additionally requires a generated empty destination voxel, clearance from the player,
stationary assets, and structural elements, and a `FullCube` terrain block directly beneath the destination.
This contact rule belongs to player interaction, not the general-purpose stockpile custody allocator. It checks
support at placement time only: later terrain removal and general terrain-dependent structural collapse are not
currently modeled.

Player-created loose ground stockpiles, portable-equipment drops, and stationary energy-store assembly in
generated terrain require a grounded body at validation. Their deferred commit tokens bind the world and
structural revisions used to establish that footing, and reject changed ground conditions before allocating
custody or consuming assembly material. Ordinary pickup and world/bootstrap allocation do not claim this
footing dependency. This guards the validation-to-commit interval; it does not simulate gravity or collapse
for stationary assets after successful placement.

Slow `TickSpan` player work may start in generated-world body mode only at an exact control/simulation boundary
while the body is grounded and horizontally stopped. Ordinary player locomotion has no separate slow-work movement
variant: generated-world movement stays on the continuous body authority, while persisted opening-access edges are
used only for bounded local observation and planning.

Prospecting requires the player inside the survey region and any instrument at the player voxel. Mining requires
the player inside the acquired resolved target region plus local tool/output access. Manual power requires local provider
and destination store. Production uses an actor-independent same-site rule: every explicitly located continuing
endpoint in one admitted job must agree on a voxel. Validation tokens bind logistics revision where location can
invalidate admission. Retained jobs with both player-carried custody and a located stationary endpoint anchor
the player to their common voxel, including while suspended. They require fixed footing beneath that exact
site when terrain is generated. The same anchor prevents removal of its floor and generation through its
unmaterialized body footprint until completion or separation of player custody at the supported death-cache site.
Before continuous body motion crosses into another voxel, logistics refuses a move that would split that site. Voxel departure
also waits while completed mining output remains in durable awaiting-settlement custody for the carried stockpile,
and while any carried equipment is occupied by active work. These are custody/site-coherence constraints on the
continuous body path, not a second movement owner.

General pathfinding, automatic proximity search, generic stockpile/energy/fluid transport, arbitrary equipment
teleportation, and mounted-production site/contact geometry are absent. Explicit player carrying still provides
exact-local pickup/drop; the persisted opening-access graph remains a bounded observation/planning surface and is
not an alternate locomotion path.

### Geology and knowledge

`GeologyState` owns hidden finite deposits: spatial bounds, material profile, excavation hardness, provenance,
initial/remaining mass, and lifecycle. Actor-facing code cannot enumerate this owner.

`GeologicalKnowledgeState` owns acquired observations. Observations contain authorized spatial evidence and
bounded abundance plus any method-supported physical metadata; they never expose deposit identity. Assessments
combine only acquired evidence, preserving contradiction and spatial incomparability instead of consulting hidden
truth.

Trusted load validates observations against the authored method and the geological bodies that could have
existed at acquisition time. Abundance and excavation-hardness evidence replay the same canonical quantization
used by live prospecting over those historical bodies. Resource-scale evidence must be present exactly when
the authored method would measure a uniquely localized body with definite material presence. Its band must
be obtainable by canonical quantization of some positive mass between current and initial mass.
Acquisition ticks must be nondecreasing in observation-ID order. For each uniquely localized body,
the measured bands must admit a nonincreasing sequence of positive masses, even when an intervening
measurement has coarser resolution than an earlier one. The loader retains the tightest feasible
upper mass bound per body for this check, not a reconstructed extraction ledger. Later extraction
means exact observation-time remaining mass is not reconstructible.
Evidence cannot gain precision retroactively from later-generated bodies or current state, and resource-scale
evidence remains observation-time evidence rather than a live reserve oracle.

### Prospecting and mining

Opening world generation also places a finite seed-varied wild-nut opportunity at the existing
work junction, without a new route edge. The normal gathering catalog, carried-stack meal
action, and survival nutrition owner handle a mixed fruit/protein ration; this is not farming
or wildlife simulation. An independent clay outcrop beyond the drinkable water voxel adds
a sixth access edge without making empty-hand drinking ambiguous. Finite loose stone and clay
supplies support a fresh-world project that gathers, hand-packs binder, shapes timber boards,
and assembles the clay-faced casting bed through the player equipment catalog. This supplies
casting infrastructure, not a complete powered foundry or general geological generation.
Stone excavated into chips can be recovered through ordinary surface
custody and reknapped through a slower, conserving manual craft into tool-head stock. The
faster intact-lump recipe remains a reason to collect loose rock.

Regional surface geology is an ambient local landscape observation, like habitat, restricted to
living players near the generated stone surface. It reports the current broad geological province,
not any deposit location, reserve, grade, or survey authorization. Commodity handbook and focused
travel guidance rank favorable provinces using the same authored outcrop presence thresholds and
species choices as terrain generation. No world-specific remote search or new deposit is performed.
Deliberate `look minerals [NAME]` scans a bounded 24 m horizontal and 16 m vertical window
of already generated cells through the same lit-face eye-ray rules as the regular 12 m by
6 m mineral sight. The extended scan runs only on explicit observation; walking retains
the existing smaller sight radius. Neither view bypasses occlusion, lighting or excavation reach.

Prospecting is exclusive player work over an authored method and bounded region. Completion may inspect hidden
geology only to produce method-bounded observations; in-progress work persists through `PlayerWorkState`.
One-point hand sampling produces a coarse 5 kg reserve band. A player who already owns a stone
geological hammer can instead commit 60 slow ticks and extra instrument wear to an extended
chip assay with a 1 kg band, before fabricating a mining tool. The copper indexed-channel method
also resolves 1 kg bands across a wider footprint; the expensive core drill still provides the
most precise 0.25 kg band. All of these are catalogued choices with different costs, not
automatic confidence upgrades or extractions. A matched fieldwork witness executes the
extended assay from the same pre-tool decision snapshot and reports its narrower evidence
without claiming the unexecuted subsequent search as a completed outcome.

`resolve_mining_target` turns sufficiently localized, compatible acquired evidence into opaque extraction
authorization without exposing deposit identity. Acquired hardness evidence uses its conservative upper bound for
planning. A localized target without hardness evidence may still be attempted; hidden hardness participates only
in opaque physical admission, never as a read-only planning value.

`resolve_mining_order` is a bounded effort projection over authored method/equipment physics, initial condition,
an acquired hardness bound, requested mass, selected batch mass, and a batch limit. It models sequential wear,
remainder batches, and per-batch tick rounding, but does not promise hidden supply, survival, destination
capacity, or authorization.

Mining start binds target, requested effort, equipment, destination reservation, labor, access, wear/capability,
and relevant owner revisions in `MiningJobRecord`. The durable record preserves the acquired single-voxel locality
and requested constituent, separately from the hidden deposit identity. Trusted loading replays the same target
resolver using observations acquired through admission and bodies extractable at that settled tick, validates the
same conservative hardness policy, and requires a working actor to remain at the acquired voxel. Later surveys
or depletion cannot invalidate an already extracted but unsettled batch. Because deposit temperature is not
acquired target knowledge, admission permits only a destination whose containment accepts every representable
temperature; a finite storage
temperature limit cannot be used as a read-only probe of hidden geology. Geology retains matter custody during
labor. Completion extracts the slice and ordinarily settles it directly into the reserved inventory destination,
returning the exact contribution and merge-aware landing identity through `TickOutcome::mining_output()`. If a
post-admission structural condition or same-tick inventory owner prevents that landing, the slice remains in
mining-owned awaiting-settlement custody with its reservation and future headroom until a later tick can retry the
crate-owned settlement. Retry examines waiting jobs in stable identity order and settles the first physically
eligible output; an unrepaired structural load on one destination does not hold up independent destinations.
Carried destinations cannot move during that interval. The recovery phase is durable for
continuation safety but is not exposed as a separate player action.

## Production and processing

### Production jobs

`ProcessDefinition` owns immutable process identity and generic typed provider requirements. Material eligibility,
recipe/yield, duration, energy, wear, and dynamic batch semantics belong to the execution-family resolver that can
interpret the selected matter; production does not maintain a second recipe.

`ProcessResolution` binds one concrete operation to exact selected inputs, duration, outputs, and finite resource
consequences. Production start transfers selected matter into durable work-in-process, reserves output capacity,
binds provider occupancy and required owner revisions, and records any modeled energy consequences needed for
continuation. Ordinary player-facing production authorization additionally requires a fully admitted living player,
exact-local access to every retained endpoint, and an unchanged survival revision through commit; capability-level
setup remains separate for controlled fixtures.
Storage exposure remains wall-clock based while matter is in process. Manual food preservation
requires fresh input at admission. Trusted load replays that predicate using the oldest selected
input's ambient-equivalent exposure checkpoint at job start and its authored raw-food shelf life.
Crossing that shelf-life threshold during already admitted work does not retroactively invalidate
the job; output exposure still includes all elapsed in-process time.

Completion is revision-bound and moves exact outputs to their reserved destinations, applies resolved wear/energy
effects, releases occupancy/reservations, and emits merge-aware landing receipts. Future revision headroom is
reserved conservatively per durable job for production completion and every cross-owner completion mutation it
will eventually require, rather than relying on current due-tick coalescing. Same-tick completions may still batch
at execution, but suspension can separate schedules, so availability transitions may consume only revision slack
beyond the final-completion obligations retained by jobs that remain. Output support mount/unmount reprojects the
retained structural obligation atomically. Loss of required support/provider availability may suspend a job while
preserving work-in-process, reservations, remaining active duration, and those future completion obligations.
Equipment support mode is fixed at process admission. Suspended support-dependent work may unload and
remount its provider to recover a valid support; freestanding work retains unmounted equipment until
completion, including during suspension. Both admission and retained support-change commits enforce
this occupancy rule, with the same scheduled-or-awaiting-resume release descriptor as other production
occupancy diagnostics. Trusted loads reject a mounted provider belonging to a freestanding job.
Manual production releases player attention while suspended and must reacquire labor/survival budget before
resumption.

**Physical process residue:** Form and material definitions classify chips, offcuts/scrap, ore tailings and slag
without deleting their mass or suppressing recovery recipes. Manual shaping and powered crafting retain their
existing one-destination behavior by default: both useful output and residual lots occupy that destination's
finite capacity. Their opt-in residue-destination admission (`ManualCraftStartRequest::with_residue_destination`,
`validate_start_player_manual_craft_with_residue_destination`, and
`validate_start_powered_craft_with_residue_destination`) partitions the exact resolved lot specs into stable
`PRIMARY` and `RESIDUE` process streams. The production owner checks local access, independent capacity,
support and future reservations for **both** destinations before consuming inputs/energy. A full waste stockpile
rejects another segregated job; the player can use a different local stockpile, move the physical waste using
existing inventory/ground transfer or drop paths, or reclaim it through an authored process. Jobs persist both
routes and exact output profiles, and trusted load validates the split against current material definitions.
Ore constituent separation already resolves two independent target/residue streams with tailings containing the
remaining physical constituents; segregation does not grant an extra separation process. Liberated
cassiterite (SnO2) can be gravity-concentrated with a mechanical separator; liberated
magnetite (Fe3O4) instead requires a copper-wound magnetic separator and finite electrical
energy. Both accept grade-bearing particulate input, use distinct authored target/gangue
recovery fractions, and preserve exact mineral constituent totals in concentrate and residue.
An early cassiterite path hand-breaks coarse ore, then hand-picks visually sortable
2–10 mm SnO2 grains with 55% mineral recovery, while retaining the remaining
SnO2 plus stone as finite coarse tailings. Hand work is timed, costs the player's
metabolic energy and hydration, and can use the existing dressing-bench
capability to improve work rate without increasing yield. The stone rotary quern
can regrind those tailings to 0.5–2 mm; a second mechanical gravity pass
recovers 70% of the remaining SnO2 and 10% of remaining gangue into a
concentrate while retaining the rest as exhausted tailings. None of these
paths imply tin oxide has been reduced to tin metal, and each physical step
uses the same canonical production and exact constituent-accounting contracts.
The galena (PbS) route uses hand sorting to obtain furnace-ready crushed sulfide,
but leaves recoverable coarse tailings. An assembled stone rotary quern can regrind
2–10 mm galena-picking tailings to 0.5–2 mm; a mechanical separator then gravity
scavenges 80% of their remaining PbS and 10% of remaining stone into a **mixed**
galena concentrate. That material cannot bypass furnace purity constraints:
a further mechanical cleanup pass recovers 90% of concentrate PbS into pure
crushed galena and returns entrained gangue and sulfide losses as exhausted
tailings. In one 100 g, 80%-PbS feed example, primitive picking recovers 52 g
pure PbS, regrind/scavenging yield 24.4 g mixed concentrate, and cleanup
recovers another 20.16 g pure PbS; the other 27.84 g remain in finite residue
custody. The 72.16 g combined pure sulfide may feed only the separately modeled
PbS + Fe furnace; no Pb metal is generated by gravity or cleanup. Each
mechanical batch consumes energy and equipment condition, uses revision-bound
local stockpile routes when player-authorized, and persists exact split-lot
composition through save/load continuation.
Hematite (Fe2O3) adds a separate dry iron-oxide path. Seeded four-metre lenses
contain either pure hematite or a physically mass-weighted 65% Fe2O3 / 35%
stone grade; their 550 MPa hardness requires more than a primitive 500 MPa
stone pick. A normal copper-reinforced-pick upgrade preserves embodied matter
and permits timed excavation of the graded variant. Hand-picking 2–10 mm
fragments recovers 60% of the oxide; quern regrinding of retained tailings to
0.5–2 mm, a powered mechanical density pass recovering 80% oxide and 12%
stone, and a 92%-oxide mechanical concentrate cleanup all retain separately
routed exhaust. For 100 g of 65%-grade ore: 39 g pure Fe2O3 from hand picking,
25 g mixed scavenger concentrate, then 19.136 g further pure Fe2O3; the
remaining 41.864 g are solids in exhausted tailings. Production consumes
finite energy and equipment condition, and persisted in-flight cleanup
continues deterministically. Unlike magnetite's magnetic concentration, this
is dry physical gravity/density dressing and never forms elemental iron,
offgas, wastewater or smelting slag.
One continuous world-backed execution proves those transitions together:
ordinary graded-block excavation follows an actual copper-pick upgrade,
coarse breaking/picking yields finite local residues, and locally assembled
quern, rocking separator, hand crank and stone flywheel run the downstream
jobs. Timed manual work charges the flywheel before mechanical processing;
neither machines nor work energy are preinstalled or injected. The same
world-origin mineral lots are routed through cleanup and save/load replay.
The electromagnetic separator is assembled from cast iron, formed copper winding and timber,
and wears its replaceable conductor component. Its separate capability requirements prevent
a mechanically powered rock separator from executing magnetic recovery. Neither process
creates elemental tin/iron or smelting slag. Slag identity is
defined, but chemical ore reduction and the generation of new smelting slag are not implemented. Environmental
dispersion, soil/water contamination, spoil heaps, and bulk waste conveyance are not yet simulated.

**Residue as useful fuel:** Campfire combustion supports explicit alternative solid fuel charges,
not an implicit material substitution. Alongside its original 1 kg log charge (12 MJ usable
heat), the stone-ring campfire takes 500 g of wood-processing chips for 5 MJ or 500 g of
timber boards for 6 MJ usable heat.
`validate_combust_selected_fuel` binds that commodity at admission; selected-material direct use
chooses the matching charge, while `validate_combust_fuel` retains the log default. Selected
boards prioritize a pointed structural cover target, then pointed storage placement. When neither
target exists, the local combustion owner handles the selected fuel before reporting a placement miss.
Both paths share finite heat capacity, locality, occupancy, revision checks, structural loads,
inventory egress and the existing terminal combusted-mass account. A short alternative fuel supply
rejects without consuming logs, and log charges can still be added afterward.
Exact-stack mass selection permits fractional charges up to the authored limit.
`validate_combust_stack_fuel_fitting` selects the greatest whole-milligram charge within
that stack, limit and remaining capacity using the same rounded-down energy conversion as
explicit combustion, then passes it through the same admission and commit path. If no
positive heat fits, capacity rejection remains unchanged. The ordinary default charge does
not silently shrink to fit. This is
wood-waste heat recovery, not complete combustion chemistry, air emissions, or modeled ash.
The fueled pit-kiln hearth contributes the same local warmth from its passive 3 kW loss while charged, without a second energy withdrawal or a change to its bounded process output. The warmth-only campfire and kiln retain separate control catalogs. The stationary overnight hearth consumes 8 kg stone for a 96 MJ fuel-energy budget and a 4 kg maximum timber charge at the same 12 MJ/kg conversion and 3 kW passive loss as the ring. An additive upgrade of an empty campfire consumes 7 kg additional stone, retaining the store ID and material traces. It changes neither light nor warmth output, and is not a thermal-mass or combustion-airflow model.

**Exposed residue footprint:** Player-created loose solid residue drops retain their exact
voxel, mass and authored host-material density. Their combined solid-equivalent volume on the
one-square-metre voxel footprint yields a conservative local layer depth (including across
distinct material lots); at 25 mm or more, rigid player-placed ground storage refuses the
unstable footing with its position and estimated depth. Natural gathering opportunities,
non-residual drops and matter held inside any stockpile do not count as exposed spoil. The
same canonical storage-placement validator checks this for both local and pointed placement;
its commit token binds the surface revision, preventing a late spill from validating against
an obsolete clear site. Real material pickup can restore firm footing without erasing mass,
and the ordinary interaction reports rejection without consuming construction matter. This
is one static footprint/contact rule, not simulated particulate scattering, changing terrain,
generic structural foundations, or soil/water contamination.

Manual shaping conserves material identity/mass and cannot change phase. Pure durable input lots may span exact
temperatures: form-only shaping retains every selected thermal cohort and apportions each authored output across
the remaining cohort distribution at whole-milligram precision, so crafting neither averages heat nor performs
free temperature separation. Manual work admits only input cohorts within the unprotected hand-handling temperature
limit; its recipe catalog and automatic batch planner exclude hotter stock, and exact selections are rechecked at
canonical resolution. Powered crafting delegates the material/yield transform without this hand-work gate.
Optional equipment may
reduce attention through canonical condition-adjusted throughput; required equipment rejects the equipment-free
route. Equipment changes throughput/wear, not recipe yield. Scrap/chip outputs remain represented matter until an
explicit authored recovery process consumes them. Cast copper ingots also feed three direct
manual-work routes: a 60 g ingot becomes a 54 g saw blade or electrical winding plus 6 g scrap,
and a 20 g ingot becomes an 18 g pierced sizing plate plus 2 g scrap. They retain the existing
component forms, equipment requirements, and embodied downstream consumers instead of a
parallel foundry-only parts vocabulary; the original native/reinforcement routes remain available.
Settlement helve hammers can delegate the same cast-ingot-to-blade and cast-ingot-to-winding
transforms with finite mechanical energy; the powered spindle drill similarly delegates cast
screen-plate piercing. Each consumes the exact manual input and produces identical products and
recoverable offcuts. Powered work requires an assembled, accessible machine, charged energy
store, and consumes mechanical energy and equipment condition; no additional casting route or
free processing bypass exists. Player-facing powered-work discovery now groups local machine
variants under each known manual transform: `player_powered_craft_options` combines the exact-local
owned machinery, compatible finite energy stores, material batch availability, required work, and
condition-adjusted processing time. It distinguishes missing stock and missing charge, but a
selected option is not authority: `validate_start_player_powered_craft_option` reselects exact
physical lots and validates current access, energy, wear, reservations and output custody.
The first-foundry continuation also permits reinvesting one 80 g cast into the inherited treadle
hammer: an observed finite 2 kg fallen-timber source is gathered through player-owned surface
work and sawn into 1.8 kg boards. Cutting 500 g of those boards yields 400 g handles and 100 g
chips. After the 800 g helve frame investment, 500 g boards remain. The fabricated parts and
20 g of cast-stock copper reinforcement add the helve upgrade, saving 1 kg of fallen timber
compared with individually turning two whole logs into handles. Both the hand-crafting owner
and the existing powered-lathe family can cut these same board handles, with identical 400 g
handle and 100 g chip yields; the latter consumes finite mechanical work and machine condition.
The upgraded, identical helve equipment can then form a 54 g winding from the remaining 60 g ingot charge using the inherited hand-cranked
flywheel. That actual winding is then installed to expand the existing electrical buffer from
15 kJ to 30 kJ. This is a matched alternate use of the same cast, not extra copper or an
unearned machine awarded by the fixture.

### Physical resolvers

Powered ore definitions share one profile for throughput capability, batch limit, carrier, mass-specific work,
and active-tick wear. Runtime resolvers bind current provider/energy state and exact selected matter.

`assess_powered_ore_mass_envelope` exposes current monotonic scale bounds shared by powered comminution,
screening, and separation. It combines condition-adjusted equipment capacity, finite stored work, transfer power,
and remaining condition life. Replenishment views remain capped by the same store's authored capacity and do not
imply an external unlimited source. These envelopes are disposable planning evidence; exact resolver/validator
semantics remain authoritative.

`player_local_powered_ore_options` uses those envelopes for exact-local comminution, constituent-separation and screening
choices, keeping each visible physical feed cohort and destination distinct. Each candidate resolves its actual
inputs and validates all output streams together against the chosen combined destination. Choices between slow
boundaries are explicitly deferred and execution revalidates the selected cohort and canonical start. The text
adapter exposes these through `crush`, `separate` and `screen`. The screening owner projects the largest exact
partition at or below the candidate mass; explicit requests still require exact representability. A selected combined route can redirect the secondary stream through canonical routed admission, retaining the
combined-route maximum as a conservative cap rather than projecting a new split-route maximum.

The production owner retains up to eight station orders each for reaction, powered ore, powered fabrication and authored thermal, each with exact remaining feed, fixed route and batch size, bounded count, completed receipt count, and optional admitted job ID. Future batches reserve nothing. Completion of the referenced job triggers a fresh canonical admission. An explicitly opted-in waiting local order also retries at most once per settled tick when completed manual generation, a mechanical/electrical transmission receipt, carrier conversion receipt or ambient wind capture receipt delivers positive energy into its original supply store, or when actual passive heat dissipation frees capacity in its original receiving thermal store. Multiple deliveries into that store do not multiply admission attempts. Physical losses, reservations, topology and exact cohort reobservation still apply; direct fuel charges do not trigger this policy. For opted-in orders and explicitly assigned handoffs, the scheduler can mint a private unattended admission permit from the original process, stationary source and destinations, machine and energy-store IDs, all at one clear fixed site. This authorizes the same physical resolver and canonical nonmanual start without player attention or presence, for a completion-triggered successor or matching actual energy change; no new feed, repair or manual labor is supplied. Displaced or carried machines do not qualify; the legacy local admission remains available. A living admitted player is required; direct starts, manual resumes, handoff assignment and setting changes remain player-local. All matching production receipts advance their respective orders before successor attempts, ordered by completed job ID or the waiting order ID for energy-triggered retries. Each attempt sees actual reservations from earlier admissions. Each order's stable ID is its first admitted job ID. At most one record per station per family is retained; reassignment replaces only a completed record at that station. A blocked successor awaits explicit resume or another matching energy change if opted in; the default is off, and the persisted setting clears on completion. Clearing one order never clears another. Without an explicit ID a family command requires exactly one record. Loaded collections reject duplicate identities or stations, invalid historical IDs, unordered records, and excess entries. The powered ore order reuses exact-stack physical resolution and all actual routed output checks, without recomputing a combined-menu ceiling for later split batches. Ore, fabrication and thermal orders share single-feed retention and active-job association checks. Powered fabrication orders retain whole recipe batches and exact combined or segregated local output routes; the same power and recipe resolver validates each successor. Authored thermal orders use the canonical thermal batch validator on each admission, including either consumed energy or released heat to the selected sink. The original cohort must still match its retained profile; ambient changes are not silently authorized. A blocked powered ore order may subdivide its unstarted batches into equal whole-milligram parcels within the 32-batch limit, preserving completed work, remaining feed and route; a recurring handoff must first be cleared. Generic sensible heating remains individually targeted. Loaded orders validate progress, historical IDs, feed profile and mass bounds, and association with active job resources and routes. Cancellation clears intent, never admitted custody. Both clients expose assignment, progress, blockers and recovery. Up to sixteen retained production handoffs bind an admitted parent job, one single-parcel output stream, and a fixed authored thermal or powered ore route. Comminution, separation and screening reuse the exact ore admission path; separation residue and screen oversize may target an independent local stockpile. Nominal route discovery checks authored form, particle and target eligibility and rejects parcels larger than the station's pristine batch capacity, not future readiness. An admitted child may itself be selected as the parent of a new handoff, preserving explicit receipt identity across a longer chain. The landing receipt must identify the entire exact projected cohort (same lot, profile and mass); merged or changed landings cannot admit follow-up work. Handoff assignment authorizes unattended admission on the actual landing and retry on positive ingress to its original supply store or actual passive dissipation from its original heat sink, with the original fully stationary route on fixed ground. Handoffs observe all matching landings first, combine newly landed and matching-energy-change waiting entries without duplication, and attempt admission in ascending parent-job order before repeating-order successors. Only actual admission reserves resources; blocked attempts retain exact feed for explicit local resume or matching energy-change retry. Unrelated completions and unrelated energy changes do not retry them. Cancellation leaves admitted jobs intact. One handoff per parent. A serial recurring handoff binds one active multi-batch powered ore, authored thermal, or reaction order to the exact original output stream and a compatible downstream station, enabling upstream charge resume. A station may alternate roles when the downstream recipe is compatible; no two jobs occupy it simultaneously. Recurring reaction residue cooling can empty a sealed exhaust receiver between charges. While the current handoff is armed, blocked, or running, all upstream admissions (including explicit resume) are gated; only its child completion permits another batch. Child settlement triggers a fresh upstream attempt, deduplicated against charge receipts. Before committing the next upstream job, its proposed output spec and destination must match the retained link; the committed job re-arms that one slot with the new parent ID. The final upstream receipt preserves the recurring association through final downstream delivery, including blocked landings and save/reload. The final child receipt detaches recurrence; cancellation of the upstream order detaches immediately, retaining the current one-shot follow-up. Text order watches follow the active upstream or assigned downstream job and stop only after the final downstream receipt, a time limit, an independent interruption, or a detected downstream capacity or exact-feed blocker. Canceling the handoff removes the gate and future intent, not admitted work. Trusted load checks unique upstream association, order progress, stream custody, exact reaction output specification and the current parent/child identities. The additive nonrecursive recurring phase tag leaves existing one-shot saves readable without migration. No general recurring stage graph or remote transfers.

An explicit text `wait personal` watches a scheduled personal task for at most one hour.
Unattended receipts whose output lands entirely in stationary storage at the player's exact site
remain reported, but do not alone interrupt this watch. Carried or mixed custody receipts,
direct actions, survival changes, fire loss, local threats and personal task termination retain
ordinary work-wait attention semantics. Ordinary waits and bounded batch repetition are unchanged.

An explicit local `wait order` may align to the next work boundary within its existing time budget
and attempt one canonical ready resume of the selected idle order or its pending serial successor.
This covers direct fuel charges and newly available destination space without adding periodic automatic
retry authority. Disabled, displaced, interrupted or unready routes retain the ordinary admission rules.

`project_powered_ore_order` projects bounded multi-batch work over immutable definitions, sequential wear,
whole-tick timing, finite per-batch energy, and an optional declared maintenance policy. It does not claim future
feed, replacement material, stored energy, labor/survival, support, output capacity, or authorization.

`project_manual_ore_duration` is the equipment-free direct-labor counterpart. Optional tool/workstation support
uses the normal equipment boundary and changes attention/wear only; transformation/recovery physics remain with
the manual ore definition. Manual comminution and sorting, including tool-assisted work, reject exact selected
input cohorts above the shared hand-safe temperature limit. Admission and trusted-load replay use the same
inventory trace predicate as manual crafting; powered ore processing retains its separate machine-owned physics.

Implemented transformation families:

- **Comminution:** validates feed/particle state, batch/throughput, finite work, duration, and wear.
- **Dry screening:** partitions fully resolved particle classes around an authored aperture; no-op passes are
  rejected.
- **Constituent separation:** applies authored target/non-target recovery to liberated particulate feed while
  preserving unrecovered residue and exact composition.
- **Thermal:** sensible heating, pure-material melting, and casting use exact selected matter, finite energy,
  equipment limits, phase boundaries, and latent heat. Exact trace energies are accumulated before narrowing to
  the whole-nanojoule transaction boundary. Phase-change definitions bind explicit material/form identities and
  persisted jobs replay the admitted physical resolution.

## Equipment, labor, survival, energy, and fluids

### Equipment and maintenance

Capabilities use typed values plus explicit `AtLeast`/`AtMost` requirements. Provider capability is evaluated
through current condition; failed equipment supplies no productive capability.

Equipment owns identity, condition, embodied traces, occupancy, world location through logistics, and optional
structural support. Fixed machinery requires valid support for new work and contributes its own structural-load
channel.

Assembly consumes exact traces. Player assembly, additive equipment upgrades, and equipment maintenance select
physically hand-safe material cohorts in stable inventory order, retrying without unsafe hot cohorts if an earlier
lot is too hot. Assembly discovery reports the actual cooling blocker; upgrade and maintenance discovery mark
hot-only material unready, and their executors report typed cooling rejections. All three operations revalidate
the same selection and safety limit. Additive upgrades preserve identity, condition, prior embodiment, location,
and maintenance semantics while adding authored matter; inherited capabilities may not regress at the preserved
condition. Disassembly and worn recovery follow authored material routes.

Maintenance is physical. Admission commits the exact replacement/component exchange and represented spent matter,
then player work owns the service interval; condition recovery occurs only at completion. Component replacement
affects only the authored working component and preserves unrelated embodiment/upgrades.

### Player work and survival

`PlayerWorkState` permits at most one attention-owning operation across manual production, prospecting, mining,
manual power, eating, and drinking. Admission binds the exact metabolic/hydration budget required by that work.
Suspended operations that release attention must reacquire it and revalidate remaining survival budget before
continuing.

Manual power binds one portable provider and compatible finite energy destination. Runtime duration/work is limited
by provider capability, destination input power, physiology, store capacity, and condition; generated work stays in
player-work custody until completion, then moves into `EnergyState` with wear and physiological expenditure.
`project_manual_power` compares authored future configurations without authorizing ownership/current charge.
Current-state manual-power assessments reuse canonical provider/store physics and remain disposable until fresh
validation.

`SurvivalState` owns metabolic energy, hydration, vitality, nutrition, exact pending direct-consumption custody,
and terminal consumed matter/fluid totals. Eating/drinking move accepted quantities into pending survival custody
at admission and distribute earned benefit across their timed attention interval using cumulative exact integer
allocation. Basal/exertion expenditure happens before same-tick intake capacity is applied; intake may first cover
that tick's deficit and only residual benefit refills reserve. If work is interrupted by terminal survival state,
unearned pending benefit is not released.

Selected-stack and selected-vessel reserve-target planning prices already-incurred locomotion as a
one-time cost alongside basal consumption during intake. When movement costs exceed the current
reserve, the remaining cost is included in the required food or water offer rather than lost at
the zero-reserve boundary. These plans do not guarantee survival through unrelated harm.

Dietary contribution is independent of metabolic calories: each food category gains reserve
from its consumed mass relative to an authored full-reserve serving (500 g in built-in content).
Thus 150 g of berries restores the same fraction of fruit nutrition as 150 g of grain restores
of grain nutrition, while energy and hydration still depend on the actual food. Unreplenished
dietary reserves lose 600,000 ppm per authored day in built-in physiology.
Ordinary selected-food use requests the larger of the meal required for full metabolic reserve
and the serving needed to refill the selected dietary category, bounded by the legal serving and
current physical stock. The dietary portion replaces decay during the meal and targets the highest
post-tick reserve (full minus one tick of decay), so repeating use immediately after a successful
refill does not consume an unnecessary serving. An explicitly requested metabolic target remains
strictly energy-oriented.
Meals composed from visible stack portions coalesce repeated physical lot slices before exact eating
admission, so repeated selections
consume their combined mass or reject overdraw without losing custody.

Diet quality combines the average reserve of three broad food groups with the weakest reserve,
weighted equally. Missing one category slows natural vitality recovery instead of preventing it;
balanced intake retains the highest benefit. Fractional vitality-recovery carry persists so
continuation does not depend on tick partitioning.

Wake debt is persisted in the player survival record, measured in slow ticks and bounded to 48 hours. Each awake or non-restorative sleep tick adds one; restorative sleep removes two on bare ground, three with a slatted timber platform, or four with a chip-bedded platform, saturating at zero. The 6.8 kg slatted platform is assembled from 4.8 kg boards and 2 kg logs; adding a consolidated 2 kg chip-filled bedding tray makes an 8.8 kg bedded platform. The tray is shaped from 2 kg logs in one timed material transform, cutting the retaining boards and shaving the contained fill. Recovery returns the tray intact; a separate timed salvage yields 0.8 kg boards and 1.2 kg loose chips. Loose chips cannot satisfy the equipment assembly or upgrade. Both use existing equipment material custody, placement, pickup and disassembly; the additive upgrade retains equipment identity and condition. The benefit is evaluated from the best available nonfailed, unmounted platform at the player's exact stationary equipment location each tick; no carried or mounted platform grants it. Equal recovery rates use stable equipment identity. During active sleep, the slatted and chip-bedded platforms reduce the dampness-adjusted generated-air cooling multiplier by up to 10% and 25% respectively. The reduction scales linearly with the player's dry fraction (one minus normalized body dampness); saturated body dampness eliminates it. This is a bounded contact-insulation abstraction, not a material moisture store, source of heat, change to precipitation exposure or change to basal costs. Ungenerated exposure stays conservative. The unheated runway uses the same arithmetic for the remaining scheduled sleep ticks and then reverts to awake exposure; early waking or moving invalidates the conditional estimate. There is no new collision shape or lying body stance. Sleep is a scheduled exclusive attention hold of at most eight hours, admitted at the same settled boundary with the ordinary resting resource budget and fixed-floor constraint. Every elapsed tick pays unchanged basal costs and resolves normal temperature, nutrition and world effects. A sleep tick is restorative only if the actor has no resource/thermal deficit or falling injury and remains above the ordinary hunger, thirst and warmth thresholds after settlement. At 16 hours of debt, diet-supported vitality recovery is suppressed while awake or poorly resting; restorative sleep permits the ordinary recovery rate. Waking releases the hold without refund or extra recovery. Respawn resets debt. Trusted loading validates debt against its cap and elapsed world time, and validates sleep schedule, resource commitments and exclusive attention. Wake debt is a required field of the current save schema. There is no sleep-specific body geometry, bedding moisture model or time teleport.

### Energy and fluids

Energy stores own carrier, capacity, directional power limits, stored energy, revision, optional embodied traces,
and optional passive dissipation; logistics owns their world location. Consumers/producers use validated owner
operations. Passive dissipation is an environmental sink and applies from the pre-tick store snapshot after
same-tick ingress. A definition may also mark nonempty finite storage as a renderer-neutral local light source. `project_local_light_sources` exposes stable active emitters and `assess_local_illumination` derives deterministic face-connected falloff through non-opaque generated world cells, without persisted light state. Missing chunks and opaque blocks obstruct propagation, including at the emitter source cell; a charged light store embedded in later generated solid terrain stays conserved but ceases to emit until that cell is opened. Graph-only worlds retain their pre-generation light semantics. Combustion-source brightness decreases with remaining finite heat relative to its primary authored fuel charge; shorter alternative fuel charges begin dimmer and refueling can restore brightness. Logistics maintains a nonpersisted voxel-to-store location index, reconstructed from authoritative placed store IDs on trusted load and checked for consistency. Local illumination queries bound indexed candidates to 14 voxels along each axis (the maximum emission level is 15), retain store-ID order for equal-brightness ties, and skip sources whose optimistic Manhattan falloff cannot exceed the current best. Thus scouts and other nearby sensors need not inspect every remote energy store or flood distant obstacles. Full emitter presentation enumerates all active, physically unobstructed source stores. This covers local emitted light only, not skylight, general visibility, or meshing. Generic store-to-store transfer/carrier conversion is absent.

Material-backed energy-store upgrades are additive: registry validation requires carrier compatibility, non-
regressing capacity/transfer semantics, non-increasing passive loss, and exact base-plus-additions embodiment.
Energy-store body assembly and additive upgrades use inventory's hand-safe cohort selection at or below
353,150 mK, as equipment and storage construction do. Hot-only construction stock yields typed rejection
without mutation; when older hot and newer cool lots coexist, the same deterministic filtered selection
consumes only eligible cool matter and preserves the exact material thermal energy in the destination body.
Runtime upgrade requires an unoccupied store and preserves store identity/location/creation history.
Mechanical and thermal upgrades and the plate-to-wound electrical conversion require empty storage.
Authored modular electrical rack additions may retain exactly the old charge: their capacities strictly
increase, the carrier is unchanged, and added material contributes no energy. The abstract bank model
does not model electrical contact transients; expansion adds an uncharged module to an idle bank.
`player_energy_store_upgrade_options` enumerates eligible exact-local stores, reports
material-ready/unready candidate additions including the hand-safe temperature gate, names and directional
transfer limits, and never
reserves material. Selecting a row revalidates through `validate_upgrade_energy_store`; moving,
charging or consuming inputs between observation and action cannot bypass ownership.
The foundry's 15 kJ copper-plate buffer accepts one 54 g winding to become a 30 kJ wound
buffer with greater transfer limits; the subsequent 60 kJ copper rack adds 240 g
reinforcement and 3.2 kg of boards while retaining that winding. The intermediate buffer can
hold two small melts' electrical demand at once. Its rack expansion retains existing charge when idle,
and increased capacity neither creates free power nor distributes it remotely.
Disassembly is the inverse custody route for empty idle stores.

Fluid stores own identity, exact volume, temperature, capacity, revision, optional structural support, and
homogeneous fluid identity; logistics owns their world location or portable jar custody. A water jar owns exactly 1.6 kg of original cool pure fired ceramic traces and up to 1 L of water. The body contributes to infrastructure matter and thermal accounting; the contents remain in the existing fluid ledger. Creation consumes pack or exact-local unmounted stockpile material, pickup reserves the full 2.6 kg carrying allowance, and actual load uses body plus current water mass. Drop restores the reservation; empty-jar recovery restores the original traces to the pack or exact-local unmounted stockpile, respecting destination storage constraints. All four actions revalidate owner revisions, actor attention and grounded locality. Trusted save schema 140 requires explicit body and carried-jar fields and rejects inconsistent jar capacity, contents, material traces, or duplicated/missing custody. Respawn relocates the carried jar with its contents to the death cache. The bounded placed-asset sight projection includes stationary ceramic jars irrespective of fill state; it exposes only position and vessel type, never remote contents or custody. Carried jars are absent from the stationary index. The jar has no structural mounting, spill, freeze, or fluid-network behavior. Runtime supports exact withdrawal, support
changes, player-authorized same-voxel decant and manual gravity feed from the
player's exact source voxel into one explicitly located vessel immediately below in
the same vertical column. A carried jar may also pour into a vessel one cardinal
neighbor away and exactly one voxel lower, with fixed player footing and clear,
generated terrain along the reach and receiving cells. Neither route permits upward
transfer, arbitrary distant vessels, or a fluid network.
The crate-owned bootstrap location binder excludes either cell of a living tree trunk even
when its generated terrain state is air. Its authorization binds the world revision, so
generation or felling before commit requires a fresh placement decision. Chunk generation
rejects a prospective standing trunk intersecting an existing located vessel.
Bootstrap binding still does not imply ordinary terrain support or player-authorized transport.
In a generated block world, a downhill target also requires explicitly generated,
non-full-cube terrain at the receiving vessel. A solid block or missing chunk
blocks the pour, and the transfer proof binds the world revision so intervening
terrain generation/excavation cannot admit a stale route. Terrain-free test worlds
retain the existing controlled-setup transfer semantics.
It models a short downhill pour, not a pump, persistent pipe, simulated
free-surface flow, fluid pressure, or automated throughput. All three modes share a two-endpoint, single-revision operation that moves explicit volume without creating fluid, admits an empty destination or a
matching homogeneous fluid at a different temperature if its final equilibrated temperature
is representable exactly in millikelvin. Identical fluids use a volume-weighted temperature
under the authored constant density/specific-heat model; any fractional millikelvin
would round off explicit sensible heat and is rejected without mutation. Different fluid
identities remain incompatible; this is not compositional alloying or fluid contamination.
Overfill and inaccessible or remote locations are also rejected. The transfer projects both supported loads together so
same-support redistribution cannot artificially change structural weight. Validation binds
fluid, logistics, living-player survival, player-work and combat revisions; commit rechecks those owners before
any structural or fluid mutation. Water and molten-copper fixtures check exact
volume and precise sensible/latent thermal-energy accounting, structural support, and
deterministic continuation through save/load. A raised melee weapon blocks both
direct pouring and downhill feeding, and invalidates already authorized pours;
canceling that stance requires a fresh catalog observation. Downhill delivery between two
separately supported neighboring vessels projects the reduced upper and increased
lower fluid weight in one atomic structural transaction; stale player, logistics and
fluid revisions fail without movement. Generic remote transport, pumping, chemical mixing, and pressure networks
remain absent. Shared owner projections convert
represented volume/density into exact mass for structural load and thermal accounting. Fluid sensible/latent
energy remains a read-only diagnostic projection; local and downhill transfer
conserve the same thermal quantities at their destination. Passive heat transport is absent.

`player_fluid_transfer_options` projects both exact-local and one-voxel-downhill
source/destination pairs for one caller-chosen positive volume. It enumerates only
filled vessels at the player's current voxel and potential receiving vessels
there or directly below, never remote contents. Every row uses the canonical
validator to expose either the exact remaining source contents and equilibrium
destination contents or a typed blocker (heat divisibility, capacity, terrain,
support, fluid incompatibility). The player-facing selected-option boundary
reruns the canonical route-specific transfer validation. A blocked observation
is ineligible for execution even if the current state would allow the transfer;
changes to predicted source/destination quantities or temperatures likewise
require the caller to refresh the observation. The resulting revision-bound
token commits through the same atomic transfer path. Observations are
read-only assessments, not reservations.
Logistics derives a nonpersisted voxel-to-fluid-store index from authoritative
store locations on every placement, generated opening, and trusted load.
Both exact-player-local fluid observation and transfer-candidate lookup use
that index, avoiding a scan of remote vessels. Trusted validation verifies
index parity with stored locations; no new save format is required.

## Structures

Structural members own geometry, topology, embodied material, self-weight, external source-separated
loads, lifecycle, and damage. Analysis models axial tension/compression and deterministic
stable/strained/cracked/failed transitions with support-loss cascades. Support edges require positive-area
voxel contact: overlapping bounds qualify, as do face-abutting bounds with positive overlap on the other two
axes. Edge-only and corner-only touches do not carry support; sub-voxel joint geometry is outside the model.

An inert plan may overlap existing surface custody. A full-footprint member cannot materialize
inside an available loose parcel or natural opportunity, while slender supports may share the
voxel. Construction validation checks full-cell vacancy alongside solid terrain and creatures,
and its revision-bound commit rejects intervening surface changes before removing exact
inventory material.
Conversely, surface creation and trusted-load promotion reject loose matter inside an embodied
full-cell structural member, while narrow supports can share surface custody. Surface-creation tokens
bind the structural revision, and physical scavenging cannot move parcels through a built full-cell
obstruction.
Materialization and trusted-load promotion also reject two embodied full-footprint members
claiming the same voxel. Distinct inert plans and slender structural framing retain their
separate permitted overlap rules. Construction vacancy queries use the surface position index,
not a scan of remote and depleted resources.
In generated terrain, full-footprint materialization and authored stone columns and timber posts
verify that the continuous player body does not intersect the proposed collision prism. Uprights
occupy centered squares of 3000 mm² (stone) or 5000 mm² (timber) and one metre in height, with
nanometre-rounded horizontal faces shared by sweeps, clearance, landing, construction and save
admission. The eye ray intersects the same upright prism, with exact entered-face and reach
tests; built uprights block rays through their material but not through the surrounding air.
Inert plans and other slender profiles retain their cell-scale selection convention.
The player can pass beside an upright or land on its top; this narrow footprint does not authorize
cell-wide stationary custody. Floor-indexed fast-forward retains the gravity sample when
dismantling removes the player's support. The renderer uses the same prism dimensions. Authored vertical timber wall sections occupy a 1 m by 1 m by 10 mm rectangular prism and cost 6500 g of boards. The two orientation profiles share collision, ray, load and salvage authority; a wall excludes other embodied members in its cell. Ordinary placement accepts fixed ground or a matching active section immediately below. Wind shelter tests perpendicular embodied walls in the adjacent upwind cell at each body sample; parallel walls and inert plans do not shelter. Opening residents use cell-center passage and cannot enter embodied wall cells. Walls are not full-cell floors or overhead cover.
Construction tokens for colliding members bind logistics revision when generated terrain
is authoritative. Incoming chunks check existing member collision before activating continuous
motion. Pre-generation authored traversal graphs retain their existing collision semantics.
Other narrow structural profiles retain their prior coarse interaction bounds.
If a player in a pre-generation graph attempts to drop material inside embodied full-cell
obstruction, the surface owner reports a typed placement rejection without spending inventory.

The gameplay-audit fixture may materialize a planned member from exact conserved inventory traces after
validating geometry-derived mass, consolidated form, composition, unprotected handling temperature,
source capacity, and self-weight. The fixture is setup infrastructure, not a player construction
action. Both atomic player-planned and existing-blueprint hand construction use the same material
validator, rejecting dangerously hot selected stock before inventory egress.
Embodied matter has no generic deletion path; any
demolition/recovery operation must explicitly model authorization, labor/tools/time, and conserved salvage.

Stockpile, equipment, and fluid owners each maintain their own structural load channel. Multi-owner load
changes are planned against final aggregate load so results do not depend on mutation order.

Structural geometry has nonpersisted voxel, horizontal-column, and profile indexes for block-scale members,
including inert plans. The column projection is keyed by X and then Z, so both bounds of a local rectangle
seek directly instead of walking every distant Z entry that shares an X coordinate. The profile index groups
members by authored `StructuralProfileId`, so a narrow consumer that cares about one kind of member — such as
the line-shaft planner selecting timber drive couplings — never walks an entire settlement's posts and panels
on every powered tick. Control-rate body collision,
direct target selection, and small resident-footprint checks inspect
only local members rather than the complete settlement; overhead-cover assessment inspects members projected
onto the player's local sky-exposure columns without rescanning every settlement structure on each survival
tick. New terrain chunk admission and trusted-load terrain-intersection checks also query only member bounds
crossing the generated chunk's finite horizontal columns, preserving lowest-element-ID conflict precedence.
Both indexes are maintained on element insertion and removal and rebuilt from persisted element geometry
on trusted load; embodiment and activation change the same indexed member without introducing another owner.
Unusually large valid bounds use exact geometric fallbacks rather than allocating unbounded per-voxel or
per-column entries; the profile index includes broad members directly, so a profile consumer needs no
bounds fallback of its own. The index does not change collision rules:
only embodied members with a complete horizontal footprint block the player's body, whereas any embodied
member can obstruct a heavy resident. Natural springs retain their basin cell even after drainage:
natural generation, full-cell structural materialization, and trusted-load validation exclude a
solid member occupying that cell. Narrow framing may share the basin cell without owning its water.
Player-directed placement and opening-resident admission use canonical local-occupancy predicates; structural dismantling uses the existing reverse support index at
admission and completion rather than scanning the entire topology. A timed dismantling start
reserves capacity for exact recovered matter in the player's pack or selected co-located unmounted
stockpile and excludes its target from new supported blueprints until the work completes or is
interrupted. The destination must have compatible storage, sufficient free capacity, and fixed
footing independent of the target being removed. Its inbound reservation prevents relocation,
and mounting is blocked until recovery releases the reservation. Fatal interruption releases
the reservation without removing the member. Trusted load validates the destination and its
reserved mass. Supported placement forecasts share that admission
rule. Structural planning commits bind the player-work revision so a retained plan cannot add a dependent
after a dismantling reservation begins. Terrain excavation, full-cell member recovery, tree felling
and sapling transplantation share the
local fixed-footing assessment: stationary material-backed custody, inbound stockpile promises,
live natural surface opportunities or loose drops, rooted biomass, and opening residents cannot lose
their floor through these operations. Direct and neighborhood terrain generation reject live surface
matter without fixed footing in the prospective chunk, including surviving roots. Both stored matter
and inbound reservations in a loose stationary stockpile require fixed footing during terrain admission,
trusted loading, and ordinary material landing. Empty unenclosed markers do not claim footing.
Generated sites must lie within the supported vertical world range. The prospective assessment includes
seeded trunks and existing full-cell members; a floor reserved for removal is not valid support.
Surface creation, scavenger relocation,
portion settlement and trusted load share that same committed-world footing contract and reject
unsupported live matter. Validated surface creation binds the player-work revision as well as terrain
and structural revisions, so a floor-removal reservation cannot invalidate a retained creation token.
Material-built stationary energy stores, unmounted material-built equipment, and unmounted
completed storage enclosures require the same fixed footing during terrain admission and trusted
loading as during ordinary assembly and terrain removal. An enclosure claims support even when
its contents are empty. Mounted equipment and enclosures route their weight through explicit
member support; unmounting physical custody requires a valid ground floor. The player support catalog exposes co-located stationary equipment and stockpiles, active members covering their voxel, and existing attachments including failed supports. Both clients preview the same owner-validated damage events, revalidate current custody and the damage prediction before committing, and reject stale choices and choices whose observed assessment is blocked. Attachment does not relocate custody or duplicate material. A grounded structural
member terminates its load path in solid terrain, not a living trunk or another member. Its
embodied base requires an unreserved terrain foundation in every generated column of its
footprint, including during materialization, prospective terrain admission, and trusted loading.
The authored one-cell timber span profiles instead require two opposing generated natural terrain faces, selected by profile orientation. Both anchor cells claim footing until the embodied member is recovered, and complete excavation of either is prohibited. Their 6500 g board geometry retains panel collision semantics; the structural capacity calculation caps pristine strength at 1500 N rather than inferring a bending model from axial compression.
Grounded timber gate profiles require a 990 mm by 1 m by 10 mm board leaf (6435 g). They reuse the persisted member-control bit for two exact 90-degree end positions at the north-west cell corner. The open leaf remains embodied: collision, targeting, rendering and local airflow use its current orientation. Local control requires clear swept-cell custody, no supported player, no dependent member or external load, and a sound active member. Empty unenclosed ground markers do not occupy physical space; stored or reserved inbound matter and enclosure bodies do. Inventory and other owner revisions bind the clearance proof. Small opening residents may occupy the clear cell center. Their foot/head traversal edges, local center-sampled sight and the finite light/sound propagation graph check the actual leaf at its north or west boundary. The opened leaf still blocks its own edge; an unobstructed detour can transmit light/sound. Gate swings and construction continue to require the complete cell free of residents. The load ceiling is an authored 1500 N, not hinge stress or animated rigid-body dynamics.
An inert blueprint does not claim a foundation; construction authorization binds the player-work
revision so a pending floor-removal reservation cannot invalidate it. Member-supported structures
use their explicit load paths. Unembodied capability fixtures do not claim physical footing.
The upper trunk is the relevant external
footing for a standing tree. Scheduled removal rechecks the claim at
start commit and during trusted-load admission; opening patrol movement rejects
entry onto a floor reserved for removal, including when hauling a loose parcel. Depleted non-perennial surface parcels
and empty unenclosed stockpile markers do not reserve footing. A player body may still fall when its
otherwise unclaimed floor is dismantled. The dismantling start commit rejects subsequent inventory-revision
changes with a typed stale-authorization error before any internal reservation assertions or owner mutation;
a fresh admission can safely use the new custody state.

## Spatial and presentation boundaries

Persistent spatial references use checked 64-bit voxel coordinates and half-open bounds. `WorldState` partitions
generated terrain into 16x16 chunk columns and sorted 16-cubed sections for compact storage, while other domain
records remain addressed by world coordinates rather than renderer/ECS identities. Chunk residency, streaming,
scene graphs, renderer objects, and frame scheduling remain adapter/orchestration concerns rather than simulation
authority.

Texture and shader definitions are immutable registry content. Texture baking is deterministic and
renderer-neutral. Indexed patterns share baked layers only when their alpha modes match;
cutouts additionally bind their resolved, used-texel opacity masks to layer identity.
Opaque mip reduction selects the nearest represented shade so an unused transparent
palette entry cannot turn an opaque texture into a distant hole. Blended mips retain
intermediate-shade interpolation to preserve authored translucent coverage. Each cutout
mip preserves the nearest representable overall opaque-pixel coverage from the original
tile, with deterministic spatial ties and a shade selected from source samples of the same
opacity. Sparse meshes therefore keep their openings rather than turning into solid distant
surfaces. WGSL libraries/programs have typed identities, deterministic assembly, validated
dependencies, explicit entry points/pipeline requirements, and bounded work. Graphics-resource creation
and frame scheduling belong to adapters. [`assets/shaders/README.md`](assets/shaders/README.md) owns the
concrete shader binding contract.

The renderer-neutral mesher derives indexed opaque and cutout terrain geometry
from generated sections. It culls occluded faces, merges uniformly shaded
coplanar rectangles, and samples bounded presentation-only skylight and corner
occlusion. Its gathered section neighbourhood resolves one canonical chunk
section slot per contiguous vertical run sharing that section, rather than one
binary search per voxel; the per-cell content decision is unchanged. Sky
propagation seeds itself from the cells the gather already recorded as fully
sky-lit instead of rescanning every padded cell to rediscover that front.
Integer
render origins keep local geometry precise without changing
world coordinates; unavailable margin columns at the representable world edge
are treated as ungenerated air. Tree meshes derive seasonal crowns and visual
boles from living tree records, omitting cells intersecting opaque terrain.
These meshes never become physical collision or persisted light authority.
The optional `hearth-view` adapter draws generated or validated saved worlds with baked
shaders and textures, shadows, energy-backed point lights, combustion particles, bloom,
and offscreen PNG capture. Free-camera movement and its display clock do not advance
authoritative gameplay. Opt-in live play instead admits a player, steps the canonical
20 Hz controls, expands the owner's generated neighborhood, and follows the exact
body eye position. Disposable meshes, lights and menus are refreshed from owner state;
no rendering state enters persistence or collision. Menus start owner-validated work
and equipment assembly. The power menu uses the common charge-target planner for full-charge actions; the powered ore menu uses the owner's exact local route catalog and starts the admitted maximum batch into the selected combined destination. Both show local finite stores and scheduled work without remote observations. The adapter shares the text client's no-replacement save
publication. See `assets/shaders/README.md` for controls and adapter limitations.

## Trusted load

The JSON adapters first decode `SaveVersionHeader` and check the save and registry versions against the current registries, so an unsupported schema is identified before an obsolete payload encounters current field definitions. The version-only projection does not admit state; the same bytes must still pass strict `LoadedSaveEnvelope` decoding and full promotion.

`LoadedSaveEnvelope::into_state(registries)` is the public decoded-save promotion boundary and
`validate_loaded_state(registries, state)` is its exhaustive graph validator. Raw `AppState` does not
implement public deserialization, so adapters cannot bypass schema/reconstruction checks by decoding the
runtime root directly. Validation recomputes rather than trusting cached claims. Generic graph validation may
also audit explicitly controlled in-memory spatial proxies, but save promotion additionally requires player
admission to be either wholly absent or complete across survival and logistics. A survival-only or
logistics-only actor cannot become trusted runtime continuation through persistence. Admission:

1. validates save and registry versions;
2. rebuilds derived indexes;
3. validates each local owner and all authored/runtime references;
4. validates cross-owner occupancy, reservations, support, provenance, and ownership, including operation-specific physical replay where persisted work depends on it;
5. rejects incomplete persisted player admission before runtime use;
6. returns `AppState` only after both the generic graph and save-specific promotion contract are valid.

Terminal combustion and direct intake ledgers are checked against conservative historical
admission bounds. Every combusted material must be supported by an authored fuel profile;
its recorded mass requires at least enough energy-owner revisions for maximum-sized charges.
Food and drink totals share the survival-owner revision budget using their respective authored
maximum portions. Interrupted intake retains its entire debited quantity; historical combustion
need not reference a store that still exists. These are necessary reachability bounds, not a
reconstruction of a complete operation history.

Persisted equipment, energy stores, storage enclosures, and structural members retain the
temperature of their original assembly material traces. Trusted loading rejects traces above
the same hand-contact temperature limit used by live assembly, upgrades, and maintenance;
the exact limit is admissible. This check does not alter the save shape or cool existing matter.

Cross-owner validation covers, as applicable:

- authored/runtime references and monotonic identity cursors;
- forward/reverse indexes and derived caches;
- material profile, provenance, containment, and reservations;
- production, mining, and player-work lifecycle/occupancy;
- exact represented matter, fluid, and modeled-energy ownership;
- structural topology, embodiment, damage, and source-owned load channels;
- support assignments and independently recomputed loads;
- persisted schedules and operation-specific physical replay.
