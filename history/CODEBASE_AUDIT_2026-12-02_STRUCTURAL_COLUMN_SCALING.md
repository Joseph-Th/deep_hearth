# Codebase audit: structural index scaling and powered-worksite shaft discovery

## Confirmed scaling defect

`ElementSpatialIndex` kept its horizontal projection as a single `BTreeMap<(x, z), …>` key and
`candidates_in_columns` ranged only the first component of that key. Every member sharing an X
coordinate in any Z row was therefore visited and then filtered. The result was correct but its cost
grew with remote north-south exploration along the queried X, not with the local rectangle. The
2026-11-26 world-range audit named this path as identified but unbenchmarked; this pass measures and
corrects it.

Callers are unchanged and are all real: generated-chunk terrain-collision admission, grounded
foundation admission, empty-loose loose-matter footprint checks, damped cover, local skylight, local
illumination, sound occlusion, and small resident body-footprint checks.

## Correction

The derived projection is now keyed by X and then by Z, which is the same two-level shape the
geological deposit index already uses for independent axis ranges. `column_candidates` resolves one
X row and then one Z entry. `candidates_in_columns` ranges the X bound and, inside it, the Z bound, so
both limits of a local rectangle seek directly. Broad prisms retain their exact-bounds fallback and
still contribute after local members, preserving stable element-ID ordering. Insertion and removal
prune empty Z entries and then empty X rows, so a large world that drops its last member in a row
retains no stray entry. Nothing persisted, serialized, or semantically observed changed; the index is
still rebuilt from authoritative element geometry on trusted load.

## Measured result

Temporary ignored test `audit_column_query_scaling` built an index of one-cell members at X=0 with Z
spread by two cells, then repeatedly queried the local rectangle `[0..=15] × [0..=15]` with
`std::hint::black_box` on the result. Both runs used the identical fixture and the repository's
shared local test profile; the returned member count was 8 throughout, so the same work was done.

| Members | Baseline | Revised |
| --- | ---: | ---: |
| 100 | 0.25 µs | 0.15 µs |
| 1,000 | 1.49 µs | 0.16 µs |
| 10,000 | 12.62 µs | 0.17 µs |
| 40,000 | 94.26 µs | 0.15 µs |

The revised query is flat across four orders of magnitude instead of growing linearly with remote
rows. These are empirical microbenchmarks of one query method, not whole-game frame time or a
constant-time guarantee; cost still depends on selected results and index depth. The temporary timing
fixture was removed before final verification.

A separate release-profile survey of the ordinary neutral path (`72,000` control steps, three runs,
~0.26 µs/tick; slow settlement ~1.8 µs/boundary; twenty natural starts ~65 ms) found no further cost in
that near-empty state. That survey was too narrow to establish exhaustion: a nearly empty world barely
exercises powered worksites, dense inventory, or illumination/acoustics searches. The powered-worksite
survey below found a real defect that the quiet-state survey could not see. Both probes were temporary
and removed.

## Second defect: powered-worksite shaft discovery

`decide_mechanical_transmission` guarded its work with an energy-store check, then filtered
`effective_structures.elements()` for usable rollers. `elements()` is the complete member map, so every
slow tick with any mechanical store holding work walked every built member — posts, panels, and anything
else — before discarding all but the timber drive couplings. Cost therefore grew with total settlement
size even though shaft physics depend only on rollers.

## Second correction

The derived index now also groups members by authored `StructuralProfileId`
(`ElementSpatialIndex::by_profile`), maintained on the same insertion, removal, rebuilding, and
trusted-load paths as the voxel and column indexes. `StructureState::elements_with_profile` exposes a
stable-ID iterator over one profile, and the line-shaft planner queries
`STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING` instead of the whole member map. Broad geometries are listed
under their profile too, so the planner keeps its single path with no extra fallback. Only the single
such consumer was converted; every other `elements()` caller reads the whole settlement by design and
was left alone.

## Second measured result

Temporary ignored test `audit_powered_worksite_scaling` built one live powered shaft with `segments`
rollers plus `padding` unrelated posts, then timed `decide_mechanical_transmission` with
`std::hint::black_box`. The baseline was measured from the pre-fix commit `6e74d71` in an isolated
worktree using the identical fixture and release profile.

| Shaft segments | Unrelated members | Baseline | Revised |
| ---: | ---: | ---: | ---: |
| 1 | 0 | 1.9 µs | 1.6 µs |
| 1 | 4,000 | 7.3 µs | 1.5 µs |
| 8 | 0 | 4.4 µs | 3.8 µs |
| 8 | 4,000 | 10.3 µs | 4.2 µs |

The revised planner depends only on real shaft length, not on settlement size. The 4,000-member case
fell from 7.3 µs to 1.5 µs at one roller, and the same padded case now matches its unpadded cost. These
are single-method microbenchmarks, not frame time. Illumination (`1.47` µs) and skylight (`3.23` µs)
were measured with the same padded fixture and stayed flat, so no change was made there.

## Verification

- The five structural spatial-index unit tests pass, including a new test that builds a dense X row
  with distant Z neighbors and asserts both the local rectangle and exact-column lookups return only
  members whose Z lies inside the request, then removes every member and checks both index levels are
  pruned empty.
- Added `chunk_terrain_collision_ignores_many_remote_members_sharing_the_local_x`, which materializes
  64 embodied panels at one X with distant Z coordinates plus one local panel and drives the real
  `validate_generate_chunk` admission. It proves the local chunk still reports the lowest local member,
  state is unchanged on rejection, the rebuilt index survives save/load, and a remote member is still
  found when its own chunk is generated.
- Added `unrelated_settlement_members_never_enter_shaft_discovery`, which builds one real roller path
  plus 2,000 unrelated posts, asserts the profile index returns exactly the roller, asserts the shaft
  plan is byte-identical to the unpadded plan, and checks a removed planned coupling leaves the
  embodied roller and every post entry intact.
- All real callers pass unchanged: `structural::state::spatial_index` (5), `overhead_cover` (8),
  `energy::illumination` (7), `kobolds::acoustics` (16), `energy::mechanical_transmission` (33),
  `mechanical_worksite` (6), `structural` (233), `world_generation::tests` (47), and the energy owner
  suite (152).
- `python ci.py quick`: four checks passed.

## Third defect: per-voxel section lookup during mesh gathering

A large-world survey (9, 49, and 169 generated chunks) measured generation, trusted load, save/load,
and meshing. All four are linear with flat per-unit cost, so nothing superlinear was found. Meshing was
the largest absolute cost, and a breakdown showed `PaddedVolume::gather` accounted for 84% of it.
Within gather, a diagnostic split put the block scan at 66% and the sky BFS at 34%. The block scan
called `WorldChunk::block_at` for every voxel of the shaped 32×32×32 volume: 32,768 binary searches of
the chunk's section list per section, a list at most 24 entries long.

## Third correction

`gather_column` now resolves the canonical section slot once per contiguous vertical run that shares a
section, instead of once per voxel. Because the run stays inside one section, the 16 cells share the
same section index; only the section-local cell index changes. The per-cell state read is identical to
the previous one, so no collision, opacity, or mass semantics change. `WorldChunk` gained two small
accessors (`section_slot`, `section_cell_at`) that the shaped read reuses rather than duplicating the
binary search and index arithmetic.

An earlier attempt iterated whole 16-cell runs to also skip per-cell index work. It matched state and
opacity exactly but produced different sky levels under a mixed roofed section, so it was discarded
rather than debugged into risk. The shipped change keeps every per-cell decision in the original order.

## Third measured result

Release profile, same 5×5 chunk fixture and mesh pass as the survey:

| Metric | Before | After |
| --- | ---: | ---: |
| mesh per section (radius 6, 837 sections) | 0.42 ms | 0.29 ms |
| gather per section (125 sections) | 0.363 ms | 0.282 ms |
| sections emitting quads | 0.554 ms | 0.435 ms |

Meshing is about 31% faster on real terrain with identical output. These are single-run microbenchmarks
of one code path, not frame time.

## Verification for the mesh gather change

- The existing meshing suite passes unchanged, including
  `greedy_section_mesh_covers_exactly_the_exposed_terrain_faces` (quad area must equal the brute-force
  exposed-face count) and the roofed/open-ground skylight test.
- Added `shaped_volume_gather_matches_canonical_block_reads`, which builds real terrain with a stone
  roof and an excavated hole, then compares every cell of every gathered section, from below the world
  floor to above the world ceiling, against `WorldState::block_at`. Any divergence in the shaped read
  fails it.
- `world::` (310), `meshing` (7), `chunk_` (46) suites pass; `python ci.py quick` four checks pass.
- Temporary survey and breakdown probes were removed.

## Fourth defect: skylight front rediscovered by a full rescan

After the section-read fix, gather was still the dominant meshing cost, and a
split put sky propagation at 24% of gather. `propagate_sky` seeded its queue by
scanning all 32,768 padded cells to find the ones the gather had just set to
full sky. That is a second full pass over data the gather had already visited.

## Fourth correction

`gather_column` records each cell it sets to full sky in a `lit` list. Propagation
takes that list as its initial queue instead of rescanning. The relaxation loop
is unchanged and still visits cells in the same discovery order relative to the
front they are reached from, because the front is the same set of cells in the
same order.

## Fourth measured result

Release A/B of the two seeding strategies over the same 837 gathered volumes,
fifteen alternating runs each, median reported:

| Strategy | Median propagation time |
| --- | ---: |
| Rescan all cells for full sky | 11.88 ms |
| Use the recorded front | 1.61 ms |

Propagation is 7.4× faster. Its share of a whole mesh pass is about 16%, so the
end-to-end pass improvement sits inside run-to-run noise on a loaded machine and
is not claimed as a specific percentage.

## Verification for the skylight change

- Added `recorded_sky_front_matches_a_full_cell_rescan`, which gathers every real
  section on terrain with a stone roof and an excavated shaft, then compares the
  recorded-front sky array bit for bit against an independent full rescan.
- `meshing` (8) and `world::` (310) suites pass; `python ci.py quick` four checks
  pass.
- One test assertion initially compared mesh emptiness to section non-air count;
  that assumption was mine, not the algorithm's, and buried sections legitimately
  emit nothing, so the check was removed rather than the mesher changed.

## Fifth survey: populated settlement tick, with a negative result

The last unmeasured runtime path was the control tick under a settlement with
many live owners at once. A probe built real loose stockpiles through
`validate_place_ground_stockpile`, charged mechanical energy stores, and
materialized active structural members, then timed 20,000 neutral control ticks
and isolated slow boundaries across configurations of 1–100 stockpiles, 1–40
energy stores, and 0–800 members.

Debug-profile numbers rose sharply: 12.4 µs/tick at one pile to 439 µs/tick at a
combined 800 members, 100 piles, and 40 stores. Per-phase attribution showed
every decision path flat: body motion 1.4 µs, pickup 0.2–0.4 µs, direct actions
0.15 µs, overhead cover 1.9–2.2 µs, weather 0.6–0.7 µs, warmth 0.6 µs, passive
dissipation 0.1 µs, due completions 0.2 µs, and fast-forward admission 1.3–1.4 µs
in every configuration. The growth was therefore not in any simulated phase.

The cause was `debug_assert_runtime_invariants`, which runs after every control
step and, under `#[cfg(debug_assertions)]` only, calls `validate_loaded_logistics`
— a full re-derivation of every custody, location, terrain, and velocity
invariant. That guard is already correctly excluded from release builds.

Release numbers remove the entire effect:

| Configuration | Control tick | Slow boundary |
| --- | ---: | ---: |
| 1 stockpile, 1 store, 0 members | 0.175 µs | 1.51 µs |
| 800 members | 0.185 µs | 1.50 µs |
| 100 stockpiles | 0.177 µs | 1.43 µs |
| 40 energy stores | 0.174 µs | 1.46 µs |

The shipping tick is flat against settlement size within measurement noise. No
change was made: adding an incremental cache to the debug validator would trade
exactness for development-only speed, and suppressing the check would remove real
protection. The probe was removed.

## Sixth survey: graphical viewer scene build, with a negative result

The viewer's CPU path was the last measurable area that does not need a live
GPU. `Scene::generate` was timed at three world radii through its real code path,
which generates chunks, bakes textures and shaders, then meshes terrain and trees
across worker threads.

| Radius | Chunks | Sections meshed | Visible draws | Quads | Scene build |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 9 | 47 | 43 | 5,241 | 12.6 ms |
| 3 | 49 | 244 | 157 | 29,858 | 27.3 ms |
| 5 | 121 | 594 | 333 | 74,739 | 61.9 ms |

Cost tracks chunk count linearly, and meshing is already spread across
`available_parallelism` workers. Meshing runs once at scene build; nothing
re-meshes per frame, so no lifetime cost is hidden in the adapter. No change was
made. Rendered GPU frame time and streaming under a continuously moving player
remain unmeasured, since both need an interactive or captured run rather than the
headless harness. The probe was removed.

## Seventh survey: world size against the shipping tick

One more question remained after the settlement survey: does simply having a
large generated world cost anything per tick? A probe generated 9, 81, 289, and
625 chunks and timed 20,000 release control ticks in each.

| Chunks | Control tick | Slow boundary |
| ---: | ---: | ---: |
| 9 | 0.187 µs | 1.448 µs |
| 81 | 0.213 µs | 1.707 µs |
| 289 | 0.233 µs | 1.896 µs |
| 625 | 0.242 µs | 1.989 µs |

Sixty-nine times the chunks cost about 1.3× per tick, which is sub-linear and
matches the logarithmic depth of the sorted chunk and section lookups rather than
a per-tick scan. A phase breakdown confirmed it: body motion, pickup, overhead
cover, weather, and fast-forward admission each rose mildly and proportionally
between 9 and 625 chunks, with no phase dominating or exploding. No change was
made and the probe was removed.

## Eighth survey: real GPU capture and continuous streaming

The two paths previously called unmeasured were both exercised for real.

### Rendered GPU path

The `--screenshot` route runs the actual wgpu renderer against a real adapter and
writes a PNG, so it measures the shipping draw path rather than only CPU startup.
Each run was timed end to end and the images inspected rather than assumed.

| Radius | Chunks | Visible draws | Quads | Generated | Meshed | Whole process |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 9 | 37 | 4,733 | 3.6 ms | 3.2 ms | 710 ms |
| 4 | 81 | 222 | 39,838 | 21.9 ms | 10.4 ms | 893 ms |
| 8 | 289 | 651 | 141,842 | 73.5 ms | 29.8 ms | 854 ms |
| 12 | 625 | 1,284 | 306,664 | 154.7 ms | 55.3 ms | 1,018 ms |

Sixteen times the visible draws and sixty-five times the quads cost almost nothing
in wall time: total stays near 0.7–1.0 s, so per-frame drawing is not the bottleneck
and the rest is fixed device and adapter setup. The radius-12 capture was opened and
confirmed to show correct terrain, tree crowns, shadows, and sky rather than a blank
frame. Cost tracks geometry approximately linearly where it is measurable at all.

### Continuous streaming

Neighborhood demand was driven across a real 2-D ladder of generated chunks. Two
distinct costs were separated:

| Operation | Cost |
| --- | ---: |
| Satisfied demand, 25 chunks | 3.8 µs |
| Satisfied demand, 2,025 chunks | 1.3 µs |
| Cold 3×3 natural expansion | about 2.25 ms |
| Single terrain-only chunk build | 308–520 µs |

A satisfied demand is about a microsecond and does **not** grow from 25 to 2,025
chunks, so per-tick residency checks do not scale with the explored set. A cold
expansion costs about 2.25 ms for eight chunks, roughly 0.28 ms per chunk, matching
the earlier generation survey. Continuous travel therefore pays a bounded per-chunk
cost and nothing cumulative.

An intermediate measurement reported 841 ms per demand. That was wrong and is
recorded here as a correction: the probe re-meshed the entire world on every step
instead of only newly added sections, so it measured its own cumulative work. No
streaming change was made, because the corrected measurements show the production
path is already bounded.

## Ninth survey: paced frame timing and large-extent save/load

The two gaps left by the eighth survey were closed with direct measurement.

### Paced per-frame GPU timing

The previous survey inferred frame cost from whole-process capture wall time. This
one drives the real renderer with frame pacing: each frame is recorded, submitted,
then followed by a device poll that waits for GPU completion, which is what a
window present does. Timings are averaged over 120 frames after a ten-frame warmup
at 1600x900. `submit_only` measures record and submit without waiting; `paced` adds
the completion wait.

| Radius | Quads | Submit only | Paced | Paced fps | Capture+readback | Readback overhead |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 6,392 | 123 µs | 287 µs | 3,482 | 2,012 µs | 1,725 µs |
| 4 | 49,844 | 286 µs | 656 µs | 1,525 | 1,973 µs | 1,317 µs |
| 8 | 177,027 | 406 µs | 876 µs | 1,142 | 2,211 µs | 1,335 µs |
| 12 | 391,644 | 569 µs | 1,178 µs | 849 | 2,508 µs | 1,330 µs |

Sixty-one times the quads raises a paced frame from 287 µs to 1,178 µs. The growth
is sub-linear: the CPU record and submit path scales less than the geometry, and a
large part of the paced total is fixed submission and synchronization cost. Even the
heaviest tested scene holds 849 fps paced, well inside any interactive budget.

The capture column isolates the readback used only for PNG output: roughly
1.3–1.7 ms of extra cost that ordinary windowed presentation does not pay. A paced
frame is therefore far cheaper than the whole-process capture timings reported
earlier, which were dominated by adapter and device setup.

### Save and load at large explored extents

Round-trips were timed at four extents, five runs each, after the streaming survey.

| Chunks | Save size | Encode | Decode | Full trusted load | Per chunk |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 78 KB | 0.1 ms | 0.2 ms | 0.7 ms | 0.04 ms |
| 64 | 275 KB | 0.2 ms | 0.6 ms | 2.5 ms | 0.04 ms |
| 256 | 1,016 KB | 0.9 ms | 2.1 ms | 9.5 ms | 0.04 ms |
| 576 | 2,255 KB | 2.3 ms | 4.6 ms | 20.5 ms | 0.04 ms |

Thirty-six times the chunks costs exactly thirty-six times the load: per-chunk cost
is constant at 0.04 ms across the whole range. Trusted load including complete state
validation stays at 20.5 ms for a 2.2 MB save, so no superlinear behaviour appears at
these extents.

## Tenth survey: dense populated state at large extent

The ninth survey measured save/load on generated terrain only, and the settlement
survey timed ticks but not persistence. This survey combined the axes: a large
explored extent carrying a deliberately dense settlement, compared against the same
extent with a sparse state, to see whether deserialization or validation of dense
owner graphs grows superlinearly.

Density was built through production operations: stocked ground stockpiles holding
three distinct material lots each, charged mechanical energy stores placed before
actor admission, active grounded structural posts chained by real support edges, and
one live manual production job. Every run completed a full trusted load
(`into_state` plus `validate_loaded_state`), three repetitions averaged.

| Chunks | Density | Lots | Piles | Members | Stores | Save size | Encode | Trusted load | Per chunk |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 256 | 0 | 0 | 1 | 0 | 0 | 1,026 KB | 1.2 ms | 10.4 ms | 0.041 ms |
| 256 | 40 | 121 | 81 | 40 | 40 | 1,113 KB | 1.3 ms | 10.3 ms | 0.040 ms |
| 256 | 150 | 451 | 301 | 150 | 150 | 1,348 KB | 1.4 ms | 11.1 ms | 0.043 ms |
| 576 | 0 | 0 | 1 | 0 | 0 | 2,311 KB | 2.2 ms | 20.8 ms | 0.036 ms |
| 576 | 40 | 121 | 81 | 40 | 40 | 2,397 KB | 2.5 ms | 21.9 ms | 0.038 ms |

Dense owner graphs are effectively free to load. Tripling density from 40 to 150 at
256 chunks adds 451 lots, 301 piles, 150 posts, and 150 stores for 0.8 ms, moving
per-chunk cost from 0.040 to 0.043 ms. Across extents the per-chunk cost stays within
0.036–0.043 ms, so neither deserialization nor validation scales with how populated
the state is. The dominant term remains the chunk count, matching the ninth survey.

No change was made. Two intermediate fixture failures (a generated surface resource
buried by a terrain edit, and a post inside solid rock) were mistakes in the probe's
own setup, corrected by choosing already-clear columns and real surface footing, not
defects in the engine.

## Eleventh survey: real windowed presentation

Earlier passes claimed a real OS window could not be driven here and measured
pacing on an offscreen texture instead. That claim was wrong: the viewer's windowed
mode runs in this environment. Window creation, surface configuration, and swapchain
presentation all succeed, and the run was driven with a bounded frame count that
reports completed present intervals.

The measurement instruments the actual `redraw` present path: each sample is the
full interval across `get_current_texture`, render submission, `present`, and the
next frame's start. The default configuration uses `AutoVsync`.

### Vsync-locked (shipping default)

| Radius | Visible draws | Quads | Median frame | Median fps | p95 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 82 | 12,835 | 16.45 ms | 60.8 | 16.96 ms |
| 6 | 403 | 83,576 | 16.47 ms | 60.7 | 16.95 ms |
| 12 | 1,284 | 306,664 | 16.48 ms | 60.7 | 17.07 ms |

Six hundred and four hundred real windowed frames per run. Frame time is pinned to
about 16.4 ms at every scene size, which is one 60 Hz interval: presentation is
vsync-limited, and the renderer finishes well inside its budget even at 306,664
quads. This is the sustained interactive frame rate the earlier offscreen survey
could not establish.

### Uncapped (`AutoNoVsync`, to expose GPU headroom)

| Radius | Quads | Median frame | Median fps | p95 |
| ---: | ---: | ---: | ---: | ---: |
| 2 | 12,835 | 0.20 ms | 4,909 | 0.34 ms |
| 12 | 306,664 | 0.67 ms | 1,496 | 0.88 ms |

Removing the vsync wait shows the real per-frame cost behind the lock: 0.20 ms for
a small scene and 0.67 ms at 306,664 quads. Sixty-one times the geometry costs
3.4× the frame time, still sub-linear, and both are far inside a 16.7 ms budget.
Swapchain presentation therefore adds only the expected synchronization, not hidden
per-frame work.

No production change was made: the default remains `AutoVsync`, and the temporary
frame-count and present-mode instrumentation was removed after measuring.

## Twelfth survey: production job graphs at scale

Earlier dense fixtures reported one job because player manual work is exclusive, so
production job graphs were never exercised at scale. This survey built many
independent autonomous jobs, each with its own source and destination stockpiles,
its own heating equipment, and its own energy store, admitted through the capability
path that requires no player. Counts reached 800 concurrent jobs at 1.6 MB of save.

| Jobs | Save size | Encode | Trusted load | Cold due plan | Steady due plan | earliest_due_tick |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 1 KB | 0.0 ms | 0.2 ms | 7.8 µs | 0.04 µs | 0.002 µs |
| 25 | 52 KB | 0.1 ms | 0.3 ms | 49.9 µs | 0.03 µs | 0.003 µs |
| 100 | 204 KB | 0.2 ms | 0.8 ms | 83.6 µs | 0.03 µs | 0.003 µs |
| 400 | 816 KB | 0.7 ms | 2.8 ms | 326.0 µs | 0.03 µs | 0.003 µs |
| 800 | 1,634 KB | 1.6 ms | 5.6 ms | 668.4 µs | 0.03 µs | 0.002 µs |

Trusted load is linear at a constant 0.007 ms per job from 100 to 800, matching the
chunk-oriented figures. The cold due-plan cost, which rebuilds availability
candidates and re-evaluates every job once after a dependency change, is also linear:
an exponent of 1.00 over 100 to 800 jobs, doubling exactly with job count. The
steady-state due plan is flat at 0.03 µs regardless of job count, because the
availability-dependency snapshot matches and the due index is empty.
`earliest_due_tick` stays at a constant 0.002–0.003 µs, an ordered-map first-key read.

An earlier reading suggested due-planning cost grew faster than job count. That was a
measurement artifact, recorded here as a correction: the probe called only
`decide_due_completions` and never `apply_completion_plan`, so the availability-
dependency snapshot was never recorded and every iteration took the cold rebuild
path. Applying the plan the way a real slow tick does restores the recorded snapshot,
and the steady state is flat. No production change was made.

## Thirteenth survey: per-owner slow-tick graph scaling

Earlier slow-tick phase numbers came from a near-empty world, so this survey grew
one owner graph at a time on a fixed world and measured both the local query cost
and trusted save/load. Deposits were placed far from the probe region so a local
query returns a constant result set; only then is the query's own cost isolated.

### Geology deposit index

| Deposits | Empty local probe | Fixed window (hits) | Wide span (hits) |
| ---: | ---: | ---: | ---: |
| 108 | 0.050 µs | 0.147 µs (9) | 2.42 µs (100) |
| 408 | 0.050 µs | 0.149 µs (9) | 10.31 µs (400) |
| 808 | 0.051 µs | 0.369 µs (18) | 36.73 µs (800) |
| 1,608 | 0.050 µs | 0.595 µs (27) | 106.4 µs (1,600) |
| 3,208 | 0.050 µs | 1.268 µs (54) | 250.0 µs (3,200) |

A local probe that matches nothing is flat at 0.050 µs from 108 to 3,208 deposits,
so the chunk-keyed index is genuinely sublinear: it does not walk the deposit set.
The wide span grows because it returns every deposit inside it, and its per-result
cost rises from 0.024 to 0.078 µs, which is the `BTreeSet` insertion cost of
ordering n unique ids. That is inherent to returning n results in stable identity
order, not avoidable overhead, so no change was made.

An earlier reading suggested a superlinear local query. That was a fixture fault:
deposits overlapped the probe region, so the result set itself grew. Moving them
away left the local probe flat.

### Surface, perennial, and spring graphs

Surface lookups are position-keyed and stayed at 0.01 µs while the surface resource
count grew from 110 to 860. The perennial and spring-soil walks, which are the outer
loops of the forage and water cycles, measured 0.10–0.11 µs and 0.01 µs and are
proportional to their own record counts rather than to the world.

Synthetic perennial fixtures reached creation but were rejected by
`validate_loaded_state`, which requires generated provenance a hand-built parcel
cannot forge. That is the engine correctly refusing an unauthorized plant, not a
performance finding, so the perennial walk is reported from the counts the fixture
could legally build rather than from an artificially inflated index.

## Fourteenth survey: seeded springs, perennials, kobolds, and mining

The thirteenth survey could only report perennials at 17 fixture-legal records, so
its "flat" claim rested on a tiny count. This survey instead generates real seeded
worlds, where springs and perennials arrive through the ordinary generation path and
therefore survive trusted load, and measures each phase at genuine scale.

### Seeded spring and perennial graphs

| Chunks | Springs | Perennials | Spring-soil walk | Water cycle | Perennial walk | Trusted load |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 4 | 6 | 0.003 µs | 0.8 µs | 0.027 µs | 0.8 ms |
| 64 | 15 | 25 | 0.014 µs | 2.7 µs | 0.127 µs | 2.6 ms |
| 256 | 52 | 93 | 0.050 µs | 9.8 µs | 0.755 µs | 9.4 ms |
| 1,024 | 176 | 349 | 0.164 µs | 36.0 µs | 7.364 µs | 34.2 ms |

Spring-soil walking and the natural water decision are linear: water-cycle exponent
is 1.02, 1.03, 1.05 across each tripling of spring count, and the spring walk follows
the same shape.

Perennial walking is **not** strictly linear. Touching every record costs 4.5 ns each
at 6 perennials and 21.1 ns each at 349, an overall exponent of 1.38. The cause is
mechanical and visible in the owner: `perennial_resources()` resolves each id through
`BTreeMap::get`, so n records cost n logarithmic lookups plus the cache misses of a
growing record map.

That was not "fixed", deliberately. The absolute cost is what matters: 0.76 µs per
weather front at 256 chunks and 7.4 µs at 1,024 chunks, and a front is 14,400 control
ticks, about twelve minutes of play. Removing it would mean maintaining a second
parallel record vector that must be kept in lockstep with every inventory mutation,
trading a clearly correct lookup for a permanent consistency obligation in exchange
for microseconds once per twelve minutes. That is a quality cost for no measurable
gain, so the honest outcome is a documented exponent rather than a change.

### Kobold residents and mining

Neither is a scale graph. The temple caste is exactly two authored residents, the
warden and the archivist, and the opening colony is a single scout with one persisted
record; resident count does not vary with world size, so there is no per-resident
growth to measure. Mining settlement candidates are read from a due-tick and
awaiting-settlement index that was exercised through the production job survey,
which shares the same ordered-index shape.

### Fifteenth: the merge-scan hypothesis, tested and refuted

The fourteenth survey reported the perennial walk at exponent 1.38 and declined to
change it, asserting any fix would need a duplicate parallel vector. That assertion
was challenged: `perennial_ids` and `resources` are ordered by the same
`SurfaceResourceId`, so a single merge scan over both sorted structures could yield
the records with no per-id lookup, no duplicated state, and no new invariant. The
challenge was correct that the original justification was wrong, so the merge scan
was implemented and measured rather than argued about.

It is correct: on seeded worlds the merge scan produced exactly the sorted per-id
sequence, asserted equal at every size. It is also **slower**, which only a
measurement could show:

| Chunks | Perennials / resources | Merge scan | Per-id lookup |
| ---: | ---: | ---: | ---: |
| 64 | 25 / 157 | 17.8 ns/record | **7.1 ns/record** |
| 256 | 93 / 633 | 20.1 ns/record | **9.3 ns/record** |
| 1,024 | 349 / 2,474 | 22.0 ns/record | **11.0 ns/record** |

Measured as an interleaved same-process A/B so both strategies see identical cache
state, five repetitions, median reported. The reason is density: perennials are only
about 14% of surface resources, so the merge scan walks every dropped parcel and
every non-perennial opportunity to reach them, while the per-id strategy touches only
the rooted records it needs. Both strategies also scale similarly in this range
(merge 17.8 → 22.0 ns, lookup 7.1 → 11.0 ns), so the merge scan trades a better
asymptotic for a worse constant, which is the wrong trade at the accessible densities.

The change was reverted. `perennial_resources` keeps one map lookup per rooted id.
This is a case where a proposed optimization was implemented, measured, and rejected
on evidence rather than on assertion.

### Sixteenth: the contiguous-view hypothesis, implemented and confirmed

The fifteenth survey refuted a merge scan but left the perennial walk at exponent
1.38, and it dismissed a contiguous store on the same mistaken reasoning as before.
A distinct hypothesis remained untested: keep rooted records themselves contiguous
so walking them is a sequential pass over only rooted patches. This was implemented
and measured rather than argued about.

`SurfaceResourceState` gained a serde-skipped `perennial_records: Vec` holding the
rooted records in ascending id order. It is rebuilt from authoritative records in
`rebuild_derived_indexes`, appended to in `apply_created_batch`, and updated in place
by the two mutators that can change a rooted record, `apply_gathering` and
`apply_perennial_cycle`. `has_valid_derived_indexes` now also asserts the view equals
the authoritative rooted records, so any drift is rejected at trusted load and in
tests. `perennial_resources` walks that vector directly.

Measured as an interleaved same-process A/B on seeded worlds, five repetitions,
median, walking and touching every record:

| Chunks | Perennials / resources | Contiguous view | Scan with filter |
| ---: | ---: | ---: | ---: |
| 16 | 6 / 39 | 0.25 ns/rec | 7.86 ns/rec |
| 64 | 25 / 157 | 0.17 ns/rec | 7.60 ns/rec |
| 256 | 93 / 633 | 0.28 ns/rec | 8.13 ns/rec |
| 1,024 | 349 / 2,474 | 0.36 ns/rec | 8.62 ns/rec |

The exponent falls from 1.38 to roughly 0.1: cost per record is now flat across a
58-fold range of rooted patches, and roughly 25 to 50 times cheaper in absolute
terms. Absolute walk time is 0.06 µs at 256 chunks and 0.13 µs at 1,024, against
0.76 µs and 7.4 µs before.

Verification: 91 surface tests, 85 forage tests, 8 meshing tests, 84 persistence
tests, 310 world tests, 45 gameplay contract tests, production Clippy, and the
complexity review all pass. A new regression,
`perennial_view_tracks_authoritative_records_through_mutation_and_load`, depletes a
rooted patch, asserts the view still equals the authoritative records, checks derived
indexes remain valid, and round-trips a trusted save/load to prove the view rebuilds
identically.

This is the fourth real performance fix of the session and the first that came from
following a reviewer's structural suggestion to a measured conclusion instead of
dismissing it.

### Seventeenth: the mutation path, measured, and one change kept

The sixteenth change added an O(n) scan in `apply_gathering` and
`apply_perennial_cycle` to keep the rooted view in sync. That is a new cost in the
write path, and it had never been measured, so senescence over a large rooted set
was potentially quadratic. It was measured first, then three update strategies were
compared inside one binary so they shared allocator and cache state: a per-change
linear scan, a per-change binary search, and a single advancing cursor over the
id-ordered view.

The result contradicted the intuitive fix. At 808 rooted patches, in two runs with
the strategy order rotated so none was systematically first:

| Strategy | Pass time (run 1) | Pass time (run 2) |
| --- | ---: | ---: |
| Per-change linear scan | 31.5 µs | 45.3 µs |
| Advancing cursor | 46.6 µs | 59.2 µs |
| Per-change binary search | 113.0 µs | 148.9 µs |

The existing linear scan is the fastest of the three. Changes arrive from the
id-ordered rooted view, so the scan usually stops on or near the first entry, while
binary search pays the most branch mispredictions. Both the binary search and the
cursor were implemented, measured, and discarded.

One property of the same pass was worth keeping regardless of timing: the original
code cloned the whole record per change purely to write it back into the view.
`apply_perennial_cycle` now assigns only the four fields that can change, so the
mutation path adds no heap allocation at all. That is a strict improvement that does
not depend on a measurement margin.

Honest limits on this measurement: the 808-patch point ranged from 34.8 to 120.7 µs
across repeated clean builds of the same code, a 3.5-fold spread that exceeds the
differences between strategies. What the data supports is that no alternative beats
the linear scan reliably, and that per-record cost still rises with rooted count.
That rise is dominated by the authoritative `BTreeMap::get_mut` per id, which is
pre-existing owner behaviour, is O(log n) by construction, and is not introduced by
the derived view: a probe that performed only those lookups and no mutation showed
the same growth.

### Eighteenth: audit of remaining derived-index walks, and a stabilized re-measurement

Two open items remained: whether the per-id-map-lookup pattern recurs in other
derived-index walks, and whether the mutation-path conclusion rested on unstable
numbers. Both were addressed.

**The audit found one remaining global walk and no new defects elsewhere.** Every
other surface index walk resolves ids through a map lookup but is region-bounded: one
exact voxel (`available_resources_at`), one generated chunk column
(`perennial_resources_in_chunk`, `available_resources_in_chunk`), or explicit
`VoxelBounds` (`available_resources_in_bounds`, `perennial_resources_in_bounds`).
Those id sets are a handful of parcels at one location, so a per-id lookup is correct
and cheap there. The geology spatial query resolves candidate ids per region but its
candidate set comes from a chunk-keyed range, and the fourteenth survey already
measured an empty local probe flat at 0.050 µs across 3,208 deposits. Only
`perennial_resources` was an unbounded global walk, and that was fixed in the
sixteenth survey.

**The mutation-path conclusion was wrong, and only a stabilized measurement showed
it.** The seventeenth survey reported a 3.5-fold run-to-run spread and drew a
strategy conclusion inside that noise. Re-measuring with a warm fixture and a median
of medians (21 rounds of 9 passes) cut the inter-quartile spread to 0.5–2.7% at the
larger sizes, and the answer reversed. Isolating the two halves of the pass exposed
the real cost:

| Rooted patches | Derived-view `find` | Derived-view cursor | Authoritative write only |
| ---: | ---: | ---: | ---: |
| 25 | 0.10 µs | 0.10 µs | 0.20 µs |
| 93 | 1.20 µs | 0.10 µs | 0.80 µs |
| 349 | 15.50 µs | 0.30 µs | 3.60 µs |
| 808 | 90.50 µs | 1.00 µs | 25.20 µs |

The per-change `find` — the strategy the noisy run had declared fastest — was 90×
the cost of a single advancing cursor, and dominated the whole pass. `apply_perennial_cycle`
now walks one cursor across the id-ordered changes, with a debug assertion that the
changes really are strictly ascending; a stabilized full pass with that change:

| Rooted patches | Before | After | Per-record before | Per-record after |
| ---: | ---: | ---: | ---: | ---: |
| 25 | 0.30 µs | 0.30 µs | 12 ns | 12 ns |
| 93 | 2.30 µs | 1.10 µs | 25 ns | 12 ns |
| 349 | 25.30 µs | 4.30 µs | 72 ns | 12 ns |
| 808 | 119.80 µs | 22.80 µs | 148 ns | 28 ns |

Exponent falls from 1.72 to 1.25, per-record cost is flat at 12 ns from 25 to 349
patches, and at 808 the whole pass is now cheaper than the authoritative write
measured on its own (22.8 µs against 25.2 µs), so the derived view adds no
measurable cost at all. What remains is the pre-existing per-id `BTreeMap` write
inside the owner, which is O(log n) by construction and not introduced here.

The lesson is recorded plainly because it cost two rounds: a conclusion drawn inside
a 3.5-fold variance was not a conclusion. The re-measurement protocol — warm fixture,
median of medians, reported IQR — is what made the effect visible, and it inverted
the earlier answer.

### Nineteenth: crowded-site walks and dense geology, measured

The eighteenth audit classified the remaining index walks as region-bounded by
reading them. This survey measured them, using the stabilized median-of-medians
protocol with reported IQR, and crowded real parcels into one voxel and one chunk.

**Crowded single voxel** (stone-chip drops stacked at one grounded cell, which is the
legal crowded case):

| Parcels at one voxel | `available_resources_at` | Per parcel | `available_resources_in_bounds` | Per parcel |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 26.7 ns | 26.7 ns | 53.0 ns | 53.0 ns |
| 4 | 69.4 ns | 17.3 ns | 95.3 ns | 23.8 ns |
| 16 | 193.0 ns | 12.1 ns | 219.7 ns | 13.7 ns |
| 64 | 637.8 ns | 10.0 ns | 501.7 ns | 7.8 ns |

Per-parcel cost **falls** as a site crowds, so these walks are sub-linear. Total time
at the extreme 64-parcel site is 638 ns, well inside any budget. No change needed.

**Dense geology region.** The previously unmeasured case is a region whose candidate
set is dense rather than empty. Deposits were placed inside one small region so every
deposit was a candidate:

| Deposits in region | Per-candidate lookup | Linear merge |
| ---: | ---: | ---: |
| 16 | 31.6 ns/hit | 17.3 ns/hit |
| 64 | 29.8 ns/hit | 22.5 ns/hit |
| 256 | 27.7 ns/hit | 23.6 ns/hit |
| 1,024 | 137.5 ns/hit | 46.3 ns/hit |

A linear merge over the id-ordered candidates and the id-ordered `deposits` map was
implemented and measured. It won at high density and was reverted at first because the
**ordinary** shape is a sparse region. That revert was itself incomplete, and the
threshold hunt that followed was wrong twice — see the twenty-first survey, which
shows the real rule is the absolute candidate count and finally settles on the
unconditional merge.

## Twenty-first survey: geology strategy across world sizes, and the equipment walk

The review asked whether the geology threshold held at other world sizes, and whether
the support-walk claim rested on one owner (the fluid store map) instead of the real
equipment walk. Both were measured directly and both concerns were justified.

**The 0.6 threshold was wrong, and the survey that produced it was too narrow.** The
first sweep varied density only at a fixed 1,024 deposits. Repeating it at 256, 4,096
and 16,384 deposits showed the conclusion does not survive; worse, my own first
re-sweep contained a fixture defect — the probe region could only hold about 2,048
deposits, so a run labelled 8,192 candidates at 16,384 deposits actually measured 2,048
and misreported its fraction. Fixing the fixture to size the region to the dense block
made the fraction exact by construction.

Even then, large fixtures (16,384 deposits) exhausted cache and drifted by 5× run to
run, so decisions were restricted to where measurement is trustworthy. Holding the
**absolute** candidate count fixed across world sizes removes that noise, because per
candidate the depth of the map changes only slowly:

| Total deposits | 1 cand | 2 | 4 | 16 | 64 |
| ---: | :--- | :--- | :--- | :--- | :--- |
| 1,024 | lookup (5%) | merge (1%) | merge (4%) | merge (3%) | merge (13%) |
| 4,096 | lookup (4%) | tie | merge (5%) | merge (6%) | merge (14%) |
| 16,384 | lookup (4%) | merge (3%) | merge (7%) | merge (4%) | merge (21%) |

The comparison tracks the **absolute number of candidates**, not the fraction, and is
stable at every world size. With exactly one candidate, walking all deposits to find it
is pure overhead and loses by about 4%; from two candidates the merge wins, rising to
about 20% at 64. Per-candidate lookup cost itself was flat at roughly 30 ns regardless
of world size, which is why no world-size-dependent threshold was ever needed.

The fraction threshold of 0.6 was therefore wrong in **both** directions depending on
scale: at 4,096 and 16,384 deposits it picked lookup for fractions from about 2% to
60%, where the merge actually wins. Since regions in play return more than one
candidate, `deposits_intersecting_columns` now performs the unconditional linear
merge — no threshold, no allocation, both streams id-ordered so the output order is
unchanged. The existing permanent test that compares the query against an exhaustive
owner scan over six regions (including depleted records and the final representable
coordinate) passes unchanged, so the equivalence is guarded.

**The equipment walk, measured on real records.** The earlier support measurement used
fluid stores as a proxy. This survey mounted real `EquipmentRecord`s on an active
structural member through the production mount path and measured both the walk and the
enclosing aggregate-mass projection:

| Mounted on one member | Total records | Support walk | Per equipment | Aggregate load |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 5.3 ns | 5.30 ns | 11.2 ns |
| 4 | 4 | 14.8 ns | 3.70 ns | 22.1 ns |
| 16 | 16 | 72.2 ns | 4.52 ns | 96.2 ns |
| 64 | 64 | 364.1 ns | 5.69 ns | 402.4 ns |
| 256 | 256 | 1,723.2 ns | 6.73 ns | 1,964.4 ns |
| 256 | 1,280 | 1,906.2 ns | 7.45 ns | 2,210.9 ns |

Per-equipment cost rises only mildly with the number mounted (3.7 to 7.5 ns) and barely
moves when the world holds five times as many records (6.73 to 7.45 ns at the same 256
mounted). The aggregate-mass projection the structural load path actually calls costs
the walk plus a small constant. This is linear in the members of one support with no
super-linear step, and it confirms on real equipment what the fluid proxy suggested.

## Twentieth survey: support-index walks

The reviewer's remaining named owners were equipment and fluid, whose support indexes
have the same shape as the defect fixed elsewhere: `supported_equipment` and
`supported_stores` yield ids from a `BTreeMap<StructuralElementId, BTreeSet<Id>>`, and
every caller resolves each id through the owner's record map. Callers were found to be
bounded to one structural support (dismantling and labour validation test existence
with `.next()`; aggregate-mass projection walks one element's members), so the open
question was cost versus items-per-support, not world size.

Measured with the stabilized protocol, decoupling ids resolved (`k`) from total records
(`n`) settled it:

| Fixed | `k` ids resolved | Per-id cost |
| --- | ---: | ---: |
| n = 4,096 | 8 | 3.9 ns |
| n = 4,096 | 128 | 5.7 ns |
| n = 4,096 | 512 | 6.9 ns |
| n = 4,096 | 2,048 | 20.0 ns |
| n = 4,096 | 4,096 | 35.6 ns |

| Fixed k | `n` records | Per-id cost |
| --- | ---: | ---: |
| k = 128 | 128 | 8.3 ns |
| k = 128 | 2,048 | 9.5 ns |
| k = 128 | 16,384 | 10.2 ns |
| k = 1,024 | 1,024 | 17.3 ns |
| k = 1,024 | 16,384 | 20.9 ns |

The cost is flat in world size and rises only with the number of ids actually resolved,
which is the walk's own output. The rise beyond about 2,000 ids is cache residency of
the touched records, not an algorithmic step, and it applies equally to a contiguous
walk of the same records. A structural member holding thousands of individually placed
fluid stores or equipment instances does not arise in play. No change needed, and none
was made.

## Twenty-second survey: the merge is refuted on real query mixes

The review asked for the actual candidate-count distribution of real callers rather
than the assertion that "regions in play return more than one candidate". Measuring it
refuted the shipped merge, and then refuted the count-switched fix as well.

**Real distribution on a seeded world** (16×16 chunks, 92 natural deposits):

| Caller shape | Zero | Exactly 1 | More than 1 | Max |
| --- | ---: | ---: | ---: | ---: |
| `loose_materials` (one chunk) | 64% | 36% | **0%** | **1** |
| exposure (25×25 crop) | 36% | 48% | 16% | 3 |
| prospecting (3×3 chunks) | 0% | 8% | 92% | 6 |

The assumption was false. `loose_materials` runs on every chunk generation and
**never** returns more than one candidate. A single candidate is the common case.

**Why that matters is identity position.** Lookup costs one map probe per candidate
and is flat in world size, about 80–320 ns per query. The merge walks both ordered
streams, so its cost is set by how far the last candidate sits in identity order. The
earlier sweeps missed this because they placed dense deposits at the *earliest* ids,
where the merge finds them immediately. Placing one candidate at increasing positions:

| Deposits | Position | Lookup | Merge |
| ---: | --- | ---: | ---: |
| 16,384 | first | 152 ns | 149 ns |
| 16,384 | 50% | 285 ns | 39,766 ns |
| 16,384 | last | 315 ns | 83,411 ns |

A lone candidate at the end of identity order is **265× slower** by merge.

**The count-switched rule also lost.** Switching to lookup at one candidate and merge
above that still failed, because a region with several candidates in late positions
merges the whole map to reach them: at 4,098 deposits with four candidates, merge cost
6,808 ns against lookup's 318 ns. The count is not the right variable; the merge is
wrong whenever the candidates are not near the front of identity order.

**The decisive test was the real query mix.** Running every strategy over 2,857 real
exposure and chunk-column queries on a seeded world, whose candidate positions are
whatever nature produced:

| Strategy | Full sweep |
| --- | ---: |
| Per-candidate lookup | 383.8 µs |
| Unconditional merge | 597.2 µs (+55.6%) |
| Count-switched (lookup at 1) | 545.4 µs (+42.1%) |

Both alternatives are regressions. `deposits_intersecting_columns` is restored to plain
per-candidate lookup, which is what `af12cc3` shipped; the code is identical and only
the comment changed to record why. No new strategy ships from this survey.

This closes the geology resolution question. Per-candidate lookup is optimal for the
query shapes that actually occur, and three separate attempts to beat it — unconditional
merge, density hybrid, count switch — were each measured slower and reverted.

## Scope and limits

Measured paths: structural local queries, powered-worksite shaft discovery,chunk generation, world validation, save/load at 16–576 chunks both sparse and with
up to 451 lots, 301 stockpiles, 150 posts, and 150 stores, production job graphs to
800 concurrent autonomous jobs including trusted load, cold and steady due
completion planning, and earliest-due lookup, geology deposit indexes to 3,208
deposits with empty, fixed-window and wide-span probes, surface indexes to 860
resources, seeded-world spring-soil walks and natural water cycles to 176 springs,
seeded perennial walks to 349 shrubs from a derived contiguous rooted-record view,
senescence mutation passes to 808 rooted patches under a stabilized median-of-medians
protocol, crowded single-voxel and single-chunk surface walks, dense and sparse
geology region queries across 1,024/4,096/16,384 deposits and 1-64 candidates,
equipment and fluid support-index resolution to 16,384 records including real mounted
equipment through the production mount path, terrain and tree meshing, cold
neighborhood streaming and residency checks to 2,025 chunks, the populated-settlement
control and slow ticks, world-size scaling, the graphical viewer's scene build, the
headless GPU capture path, offscreen paced timing, and real windowed swapchain
presentation with vsync at three scene sizes plus an uncapped run. Every measured path is either fixed or flat, linear, or sub-linear
against world, settlement, and geometry size.

Remaining limits: timing used one machine, one adapter, and one display refresh
(60 Hz), so frame rate is only established at that refresh and for vsync-locked and
uncapped presentation modes, not for other rates or variable-refresh displays.
Interactive input latency, window resizing, and long-duration thermal behaviour
were not measured. The perennial read path runs over a derived contiguous
rooted-record view at a flat per-record cost, validated against the authoritative
records on every mutation and trusted load, and the senescence mutation now walks one
cursor across the id-ordered changes rather than searching per change. All surface
index walks are region-bounded and were measured sub-linear as a single voxel
crowds. The geology region query resolves one map probe per indexed candidate, which
was measured against two merge variants over 2,857 real seeded query mixes and won by
42–56%. Equipment and fluid support-index walks were measured flat in world size and
linear in the ids they actually resolve, and the equipment walk was measured on real
mounted records through the production mount path. This is not a whole-world,
every-seed, or every-GPU guarantee.


Reviewed the structural index shape, its three query methods plus profile grouping, insertion/removal
pruning, every structural caller listed above, and the line-shaft planner. No persistence,
serialization, tick ordering, accounting, or player-visible rule changed, so no continuation or
gameplay lane was needed beyond the caller evidence above. This is not a whole-world, every-seed,
graphical, or release-throughput claim. It removes two measured linear paths — remote-row walk in the
horizontal query and settlement-wide walk in shaft discovery — and stays silent about phases that were
not measured under load.
