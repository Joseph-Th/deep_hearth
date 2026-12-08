# Content inspiration and connected gaps

**Role:** Research and prioritization note for playable content. The companion
[GregTech progression comparison](GREGTECH_PROGRESSION_REVIEW.md) inventories tier-by-tier
material gaps. STATUS.md remains the authority for implemented reachability, GAME_DESIGN.md
for intent, and GAMEPLAY_EVALUATION.md for the automated-player evidence boundary.

## What the references actually contribute

The [TerraFirmaCraft field guide's opening](https://terrafirmacraft.github.io/Field-Guide/en_us/getting_started/introduction.html)
starts with loose rocks and sticks, knaps distinct heads, then assembles hand tools
whose verbs differ. [Its pottery guide](https://terrafirmacraft.github.io/Field-Guide/en_us/getting_started/pottery.html)
connects clay vessels, molds, firing and later metal tools. The central lesson is
that an early material discovery should enable a useful *different action*, not
merely add a crafting recipe.

The [GregTech Modern steam-machinery guide](https://gregtechceu.github.io/GregTech-Modern/1.21/Gameplay/Steam/Steam-Usage/)
distinguishes machines by operation: maceration, compression, hammering, alloy
smelting and mining have different inputs and infrastructure constraints.
Mechanization saves tools and repetitive attention, then trades that advantage
for energy, site conditions, material throughput and equipment obligations.

These references inform Deep Hearth's own physical progression; their recipe
counts and names are not targets. Deep Hearth should favor concrete differences
in work, yield, access, preservation, risk and delegation over cosmetically
different tool tiers.

## Content integration map

| Player problem | Existing capability | Added connected opportunity | Still missing |
| --- | --- | --- | --- |
| The early survivor wants a portable cutting edge | Generic stone knapping, handles and adze shaping | Finite flint nodules; timed flint-head knapping produces conserved flakes; the assembled flint knife speeds hand hewing, wears and can be serviced | Vegetation/animal cutting verbs, grass/fiber ecology and alternate stone lithologies |
| The player wants efficient boards without a permanent saw bench | Hand shaping and an installed copper saw bench with higher-yield ripping | A portable copper-frame saw consumes the same cold-worked saw blade as the bench. It yields 90% boards against hand shaping's 80%, at lower throughput than the bench | Tree cutting, wood grain/species differences and worksite power distribution |
| Copper recovered from a surveyed and hand-dressed ore deposit should enable other engineering work | Cold-worked reinforcement, stone crock and copper upgrade routes | A small assembled copper chisel spends existing reinforcement and reduces the 3 kg stone-crock shaping job from 180 to 110 base ticks; its working edge needs physical service | Targeted block chiseling, detail geometry and reusable stone component families |
| Raw clay should become durable vessels and molds | Unfired clay binder and a clay-faced casting station | Separate greenware crock and ingot mold, conserved trimmings, fueled kiln firing, finite-sink or exposed ground cooldown, sealed provisions crock, portable 1 L water jar with actual carried mass, reusable ceramic casting equipment, and recovery/repair | Water-bound drying/shrinkage, firing soak and atmosphere, cracked rejects, ambient warming and heat exchange beyond open-ground solid stock, carried-item heat injury, fuel exhaust |
| Copper should lead to more than one metal technology | Native copper, graded ore, selective sulfide processing, iron salvage and copper casting | Hand-saw/chisel investment competes for the same mined and manually recovered native copper as reinforcement and storage; fired ceramics unlock fuel-fired native-copper remelting and casting without electricity | Bronze alloy composition, charcoal smelting, blooms/slag, forging and heat treatment |
| Industrial machines should free up a field engineer | Finite-power crushing, sorting, saws, lathes, foundry and maintenance | The new hand and portable specialist operations sharpen the meaningful pre-mechanized comparison | Steam generation/pressure, power-routing networks, industrial acquisition, autonomous logistics |
| A survivor needs food closer to camp | Finite rooted berries/nuts, seasonal recovery and food preservation | Harvest and relocate living shrubs through adjacent soil, inspect recovery blockers, harvest conserved regrowth and sort nuts for winter; both clients list and consume exact local stored food, with dietary reserves and freshness visible; sparse dry grain and legume patches supply two finite staple foods without hydration | Renewable crop biomass, sowable seeds, field preparation, irrigation and nutrient management |
| Exploration should expose scarce alternatives | Bounded generated opening, copper/ore clues, survey evidence | The clay/flint outcrop points toward a weathered copper deposit that requires stone-tool surveying and extraction rather than a ready metal pickup. Both clients offer validated local mining batches; desktop play now connects visible clues, surveys, extraction, hand crushing and sorting to the native-copper inventory | Regional rock strata, more-than-opening discovery and unseeded source selection |

## Executed player evidence

The wilderness gameplay harness walks one generated opening from spawn to the
outcrop and back, collects finite flint and copper, carries stone and timber
to the junction, knaps a blade, forms the copper saw blade and chisel edge,
and assembles the three handheld tools through the ordinary player catalog.
It executes the flint knife against bare hewing, copper saw against hand
shaping, and copper chisel against unassisted crock carving from matched
post-assembly states. Each branch checks whole-world matter conservation and
strict loaded-state integrity. This is one **separate** generated-world experiment,
not a continuation of the earlier maintained wilderness/fire episode and not
evidence of a firing kiln, arbitrary regional terrain access or machine networks.

A subsequent **independent** generated-world episode returns to the clay outcrop,
hauls finite timber and stone, shapes a greenware crock and clay kiln lining,
builds the kiln and its fuel hearth from actual inventory, burns a one-kilogram
timber charge, and fires a ceramic body through the regular player-authorized
thermal job. The test rejects 900 K firing, accepts 1,100 K, checks in-flight
trusted-state validity, observes the conserved 1.6 kg fired body, and checks
the whole world's matter ledger and final load integrity. A complementary
owner test takes the body through real sensible cooling, then
storage-enclosure construction, checking the higher preservation multiplier,
the exact heat released to a finite stone bed and lossless transfer of the
vessel's mass into the enclosure. Firing heat is reserved from the hearth's
finite stored energy; its passive dissipation cannot be spent on a job.
The independent generated-world episode now also gathers the extra stone,
assembles the cooling bed, cools the 1,100 K ware to 293.15 K through a
separate player-authorized job, and verifies both live load-state integrity
and final conservation. The owner proof includes save/load replay mid-cooling,
and rejects a second cooling attempt once the ware is already at the target.
The fired 6 kg provisions crock needs only a 1.6 kg body and preserves
at 3.5x baseline shelf life; the carved-stone crock needs a 2.4 kg body
and preserves at 2.5x. This gives repeated kiln use an actual engineering
payoff rather than just a different-looking container at nearly the same
performance. The first kiln still demands more stone, timber and effort
than hand-carving, so it pays off as reusable local infrastructure.
The continued generated-world episode shapes an 800 g greenware ingot
mold, fires and cools it through the same kiln infrastructure, and
assembles reusable ceramic casting equipment. It installs the cooled
provisions crock at the worksite, physically revisits the forage patch,
and deposits 500 g of fresh berries in the sealed stockpile. Equipment
and enclosure construction now reject selected kiln-hot materials
without mutation. An independent owner test casts a real 20 g molten
copper batch using the ceramic mold: it runs faster than carved stone,
retains generated heat in a finite sink, and conserves copper mass.
Molten copper is supplied by a controlled fixture for this comparison,
so the episode does not prove ordinary electrical-furnace acquisition.
A separate end-to-end maintained-seed text-play regression now gathers clay, stone and timber, fires and cools two crock bodies and a mold, assembles the drafted copper crucible and refractory vessel, mines 400 g of weathered ore and hand-dresses 26 g native copper. Wood chips fuel the hearth. It melts 20 g into the vessel and casts a cooled ingot, leaving 6 g native copper, without electricity. It verifies exact custody, mass conservation, rejection of wrong gear and oversized batches, molten-pack rejection, and deterministic save/load during both jobs. The vessel cannot be dismantled while molten contents or inbound reservations remain. This proves the maintained opening route, not arbitrary natural-world reachability. Passive excess-heat cooling applies to all exposed open-ground solid stock down to the greater of local air and 20 C; carried-hot-item injury, kiln chemistry and regional clay acquisition remain unsupported. A graphical menu regression also walks the maintained opening, gathers stone/timber/clay, builds and fuels the kiln, fires into ground custody, actively cools into the pack, creates a water jar and fills it at a spring. Both clients enumerate the same validated thermal routes; open ground is preferred for firing.

## Highest-value remaining content slices

Complete greenware moisture and drying, firing soak and atmosphere,
heat exchange beyond exposed solid stock, hot-item injury and readable cracked rejects.
Build on the completed primitive pure-copper casting route with charcoal, alloys and heat treatment under full chemical/thermal custody. Drafted crucible heat transfer is an authored abstraction, not an atmosphere, reduction or combustion-chemistry model. Add powered machines only
where their manual counterparts and energy/logistics costs make
delegation worth the investment.
