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

## Scope and limits

Reviewed the structural index shape, its three query methods plus profile grouping, insertion/removal
pruning, every structural caller listed above, and the line-shaft planner. No persistence,
serialization, tick ordering, accounting, or player-visible rule changed, so no continuation or
gameplay lane was needed beyond the caller evidence above. This is not a whole-world, every-seed,
graphical, or release-throughput claim. It removes two measured linear paths — remote-row walk in the
horizontal query and settlement-wide walk in shaft discovery — and stays silent about phases that were
not measured under load.
