# Status

**Role:** Runtime scope. Fixtures do not prove reachability.
See [`README.md`](README.md) for routing.

## Ordinary play

Progression:

`local clues -> prospecting -> mining -> native-copper dressing -> primitive mechanization -> copper upgrades -> settlement mechanization -> electric foundry -> settlement batch foundry -> cast parts -> powered helve`

Early alternative: `pottery -> fuel-fired crucible/vessel -> native copper -> cast parts`.

Natural proof: clay, 240 kJ buffer, 223.380 g cast iron, three concurrent orders, ore and casting handoffs, 168.060 g cooled exhaust; switched 15 kJ receiver. Not sustained throughput.

| Area | Reachable capability |
| --- | --- |
| Survival and labor | 360-day year, spring start; metabolism, hydration, diet, spoilage, exact intake, timed labor/rest, daylight watches, beds (3x/4x recovery), fatigue, dampness, cover, rain/snow; 96 MJ hearth (8h sleep proven), fire tending. |
| Materials and inventory | Conserved lots, reservations, preservation, quarry sorting; cache (75 kg, 4x), rack (150 kg), bay (250 kg), ore bin (300 kg), vessels (80/320 g), jars (0.5/1 L), 4 L rain basin, stone banks (2–10 L; 2 L proven), shuttles, 60 kg drag trays, rain/snow, terrace transfers, channels, lifts, irrigation/watches. |
| Prospecting and mining | 1–4-cell-wide surveys, local mining/dressing of weathered copper (10%), local storage. Visible faces; private reserves. Text field journal (`knowledge sites`, `knowledge at X Y Z [width]`) reads acquired historical evidence only; bounded mass-targeted dressing (`dress ... total GRAMS`). |
| Crafting and equipment | Winter staples: nuts/grain 90%, legumes 85% (180 days), tubers 80% (90 days); sorted berries 90% (6 days), fungi 85% (3 days); 100/500 g batches, organic waste, flint/copper tools, kiln, molds, saw/drill/lathe service tools. |
| Power | Crank, treadle, 8/24 W wind, flywheels, 960 kJ buffers, switched 50 W shafts/600 W copper, clutched converters/lifts, charge watches. |
| Processing | Ore dressing, chip recycling, powered fabrication/crushing, fuel-fired copper melts (20/80 g), electric melts/casts, sensible heating, PbS+Fe, sealed tin/hematite reduction, graphite casts (80/320 g), kiln firing, campfire cooking, cooling. Bulk cooling bank (20 MJ, 100 kW), heat-store upgrades, bounded local fuel filling (`feed-heat STORE STACK fill`). |
| Wilderness acquisition | Forage, theft, raid escorts, alarms, armed patrols, food-backed truces, paid hauling/foraging and renewable provision agreements; light/boxes deter theft. |
| Natural starts | Seeded terrain, ores, 24–36 kg clay banks, trees, six wild foods; annual planting, fallow fertility, crop regrowth/transplants, forecast/watch, wood decay. No supplies. Survival/iron proof. |
| Structures | Timber posts/roofs/walls/spans/gates, 7.95 kg columns, 195 g rollers, 1.95 kg gears, 53.76 g conductors, 448 g channels; pack or local unmounted supplies. |

## Current integration frontier

Missing ordinary edges:

| Implemented side | Missing ordinary edge |
| --- | --- |
| Settlement batch foundry | Sustained throughput and scaled power. |
| First-person play + local menus | Industrial controls, residency, remote discovery. |
| Structural physics | Broader panels/joints, falling debris, support physics. |
| Player equipment service/recovery | Broader service-tool coverage and remote service transport. |
| Finite energy stores | Variable ratios and advanced electrical controls. |
| Finite fluid stores | Pipes, chemical mixing and pressure networks. |
| Industrial workshop/ore/foundry execution | Raw acquisition, parts, remote/multi-process automation. |
| Checked coordinates + compact chunks + geology | Regional geology-to-terrain and broader clue discovery. |

[`DIRECTION.md`](DIRECTION.md) owns priorities.

## Implemented infrastructure

Owners may lack acquisition.

| Area | Implemented capability |
| --- | --- |
| Core | Persisted 20 Hz `ControlTick` + exact 72:1 `SimulationTick`; slow-step only when no control-rate consequence can occur. |
| Persistence | Trusted load rebuilds derived indexes, validates state; adapters own byte storage. |
| Production | Timed conserved production; local crushing/separation/screening, remelt/cast, iron upkeep. PbS+Fe -> lead/FeS matte; SnO2/Fe2O3 -> tin/iron bloom + CO. Eight station orders per family; ore/thermal handoffs; finite 240 g exhaust bank. |
| Crafting | Exact-lot crafting, assembly, service and upgrades from pack or local storage; iron head finishing. |
| Logistics | 20 Hz collision, weather traction, load exertion, fall injury, inventory/hotbar, gear pickup/place, buffered input, guided treks. |
| Loose surface matter | Finite gathering/drops; emergency fresh forage can spend vitality. Pickup respects capacity, heat, delay and work; timber loads deliberately. Deep residue obstructs storage footing. |
| Energy and fluids | Finite energy/losses, shafts, conductors, fire, drinking; exact local/downhill pouring rejects touched fluid >353.15 K. |
| Storage | In-place enclosure and timed dismantling; equipment and empty energy-store recovery into local custody. |
| Structures | Load/failure, framing/roofs/walls/rollers/conductors, mounting, safe links, resume/salvage in both clients. |
| Block world | Excavation, partial backfill, upright/wall collision, ores, trees, forage, springs, ruins. |
| Spatial and presentation | Checked coordinates, bounded meshes, baked assets, lights/smoke, PNG capture, first-person controls, survival/production menus, exact transfers, JSON/gzip saves. |

## Capability-only evaluation

Controlled setup, not ordinary acquisition.

| Surface | Evaluated capability |
| --- | --- |
| Workshop | Industrial machinery under finite stored work, survival pressure, wear, maintenance, support, suspension, and recovery. |
| Ore preparation | Finite crushing, grinding, concentration and cassiterite/galena tailings scavenging; magnetite needs electric separation. |
| Foundry | Copper heating, melting, casting, remelting, finite energy and heat recovery. |
| Temple | Warden patrol and conserved copper housing patches. |

## Absent scope

| Area | Boundary |
| --- | --- |
| Wilderness opening | Full open-ended journey, terrain snow, pathfinding, flowing water, propagated lighting, enclosures, and sustained all-need survival across habitats. |
| Engine/platform | Complete graphical action coverage, audio, networking, ECS and general engine shell. |
| World representation | Residency, general placement, broader partial shapes, regional geology/biomes and discovery beyond local clues. |
| Logistics | Remote acquisition, autonomous haulage, general fluid transport, mounted-production geometry. |
| Advanced geology/mining | Mixed-grade world ore, regional topology, laboratory surveys, mechanized mining, drainage, ground control and tailings transport. |
| Thermal/chemical industry | Environmental heat, vaporization, general combustion/emissions, gas pressure networks/venting, alloy phases, other reduction/smelting, alloying, forging, machining and recycling. Campfire is not an atmospheric model. |
| Maintenance/structures | Broader maintenance-tool coverage, broader panels/shapes, cascade salvage, bending/shear/torsion/buckling, and terrain support. |
| Power networks | Belts, variable gear ratios, voltage/protection, steam, vertical lines. |
| Hydrology | General fluid networks, flowing surface/ground water, pressure pumps, irrigation, wastewater, sanitation, chemical blending/contamination. |
| Ecology and society | Dynamic soil nutrients and moisture, tree reproduction, broader agriculture, lethal combat, mobile armed pursuit, temple physiology, functional relics, surface-to-temple messengers, recruitment, settlements, trade, migration, breached enclosures and extended raids. |
| Industrial acquisition | Scaling beyond ordinary copper-to-iron acquisition. |
| General save storage adapters | Crash durability and cloud storage. |

Implemented: owner, canonical path, persistence, invariants, executable proof.
Ordinary reachability also requires normal acquisition.
