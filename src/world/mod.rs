//! Persistent block-world definitions, compact chunk storage, generation, and trusted-load validation.

mod backfill;
mod campfire_sight;
mod decomposition;
mod definitions;
mod excavation;
mod felling;
mod footing;
mod forage_cycle;
mod forage_scent;
mod generation;
mod local_visibility;
mod placed_sight;
mod sky;
mod spring_identity;
mod spring_sight;
mod state;
mod targeting;
mod transplant;
mod trees;
mod validation;
mod weather;
mod woodland_drought;
mod woodland_light;
mod woodland_nutrients;
mod woodland_population;
mod woodland_water;

pub(crate) use sky::{MAX_CANOPY_RADIUS, living_canopy_shade_at};

pub use backfill::{
    TerrainBackfillError, TerrainBackfillOutcome, aim_at_backfill_target,
    available_player_backfill_targets, backfill_terrain_from_stack,
    project_pointed_terrain_backfill, project_terrain_backfill_from_stack,
};
pub(crate) use backfill::{backfill_selected_terrain, is_backfill_material};

pub use campfire_sight::{VisibleCampfire, available_visible_campfires};
pub(crate) use decomposition::{
    DECOMPOSITION_HUMUS, DECOMPOSITION_TICKS, OrganicDecayReceipt,
    apply_natural_decomposition_cycle, is_decay_commodity, is_decay_substrate,
    validate_decay_path_history,
};
pub(crate) use definitions::mixed_full_cube_mass;
pub use definitions::{
    BlockCollisionShape, BlockDefinition, BlockDefinitionId, BlockExcavationDefinition,
    BlockPhysicalDefinition, BlockStateDefinition, BlockStateId, WorldRegistry,
};
pub(crate) use excavation::{
    BlockExcavationCancellationPlan, BlockExcavationTickError, apply_block_excavation_cancellation,
    apply_block_excavation_tick, decide_block_excavation_cancellation,
    decide_block_excavation_completion, decide_block_excavation_tick,
    full_block_excavation_reserved_at, validate_start_player_block_excavation_active,
    validate_start_player_block_excavation_routed,
};
pub use excavation::{
    BlockExcavationCommitError, BlockExcavationError, BlockExcavationOutcome,
    BlockExcavationOutputReceipt, BlockExcavationRequest, BlockExcavationStartOutcome,
    ValidatedPlayerBlockExcavationStart, validate_start_player_block_excavation,
};
pub(crate) use felling::{
    TREE_FELLING_OUTPUT, apply_tree_felling_wear, decide_tree_felling_wear,
    tree_felling_condition_after, tree_felling_duration, tree_felling_exertion,
    tree_felling_position_in_reach, validate_due_player_tree_felling,
};
pub use felling::{
    TreeFellingCommitError, TreeFellingError, TreeFellingOutcome, TreeFellingStartError,
    ValidatedTreeFellingStart, validate_start_player_tree_felling,
};
pub(crate) use footing::{
    FixedFootingOwner, StockpileLandingGuard, enclosure_requires_fixed_footing,
    energy_store_requires_fixed_footing, equipment_requires_fixed_footing,
    first_missing_span_anchor, first_missing_terrain_foundation,
    first_missing_terrain_foundation_in_chunk, fixed_floor_reserved_for_removal,
    generated_position_lacks_fixed_footing, grounded_member_claims_foundation,
    loose_stockpile_position, solid_stockpile_position, tree_felling_floor_reserved_at,
    tree_has_fixed_footing_claim, unsupported_loose_stockpile_position, validate_stockpile_landing,
};
pub use footing::{StockpileLandingConflict, StockpileLandingError};
pub use forage_cycle::{ForageCropForecast, ForageGrowthBlocker, ForageSiteConditions};
pub(crate) use forage_cycle::{
    NaturalForageCycleError, apply_natural_forage_cycle, assess_forage_growth, assess_forage_sites,
    assess_recovering_forage_yield, forage_cycle_deferred_for_surface_reservation,
    rooted_crop_recovery_at,
};
pub use forage_scent::{
    ForageScent, ForageScentIntensity, ForageScentKind, assess_player_forage_scents,
};
pub(crate) use generation::first_buried_stationary_enclosure_in_world;
pub(crate) use generation::first_embodied_structure_collision_in_world;
pub(crate) use generation::first_solid_block_in_structural_bounds;
pub(crate) use generation::nearby_temple_residents;
pub(crate) use generation::seeded_perennial_matches;
pub(crate) use generation::temple_residents_at;
pub(crate) use generation::temple_warden_route_at;
pub use generation::{
    ChunkGenerationCommitError, ChunkGenerationError, GeologicalProvince, HabitatKind,
    NaturalWorldStartError, ValidatedChunkGeneration, ValidatedNaturalChunkGeneration,
    WorldGenerationSeed, assess_player_geological_context, assess_player_habitat,
    generate_natural_world_start, loose_material_habitat_preferences, mineral_outcrop_preferences,
    validate_generate_chunk, validate_generate_natural_chunk,
    validate_generate_player_neighborhood,
};
pub(crate) use generation::{RootingSoil, WorldGenerationProfile, terrain_moisture};
pub(crate) use local_visibility::{
    has_clear_two_step_sightline, nearby_two_step_cells, player_can_see_from_eye,
    player_can_see_from_eye_at, within_manhattan_reach,
};
pub use placed_sight::{PlacedAsset, PlacedAssetKind, available_placed_assets};
pub(crate) use sky::is_generated_night;
pub use sky::{assess_generated_skylight, has_open_sky};
pub(crate) use spring_identity::seeded_spring_matches;
pub use spring_sight::{
    VisibleWaterSource, assess_player_local_natural_spring, assess_player_local_snowpack,
    available_visible_dry_spring_basins, available_visible_generated_water,
    available_visible_water_landmarks, player_panel_would_cover_spring,
};
pub(crate) use state::reseat_temple_drive_scrap;
#[cfg(test)]
pub(crate) use state::set_generated_block_for_test;
pub use state::{
    CHUNK_SIDE, ChunkCoord, SECTION_CELL_COUNT, SECTION_SIDE, TempleDriveService,
    WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldChunk, WorldSection, WorldState,
};
pub use targeting::LANDMARK_SIGHT_HORIZONTAL_RADIUS;
pub(crate) use targeting::player_sees_temple_service_face;
pub use targeting::{
    PlayerBlockTarget, PlayerBlockTargetError, aim_player_at_voxel, aim_player_at_voxel_end,
    available_visible_mineral_faces, nearest_visible_quarry_face, player_eye_position,
    raycast_player_block, scan_visible_mineral_faces,
};
pub(crate) use targeting::{player_can_see_distant_cell, player_eye_voxel};
pub(crate) use targeting::{
    player_upright_ray, raycast_player_air_voxel, raycast_player_air_voxel_with_reach,
};
pub(crate) use transplant::destination_clear as rooted_transplant_destination_clear;
pub use transplant::{
    PlayerSaplingTransplantOption, SaplingTransplantCommitError, SaplingTransplantError,
    SaplingTransplantOutcome, ValidatedSaplingTransplant, player_sapling_transplant_options,
    validate_transplant_juvenile,
};
pub(crate) use trees::generated_tree;
pub use trees::{
    BIOLOGICAL_YEAR_TICKS, TreeRecord, TreeSpecies, VisibleTree, available_visible_generated_trees,
};
pub(crate) use trees::{FelledTreeRecord, TransplantedTreeRecord};
pub use validation::{WorldValidationError, validate_loaded_world};
pub(crate) use weather::assess_player_weather_at;
pub(crate) use weather::wind_at_generated_position;
pub use weather::{
    PlayerWeather, Precipitation, WindCondition, WindDirection, assess_player_weather,
};
pub(crate) use weather::{SpringMoistureFlux, WEATHER_FRONT_TICKS, spring_moisture_flux};
pub(crate) use weather::{generated_air_at, local_airflow_at, weather_at};
pub(crate) use woodland_drought::{
    apply_natural_woodland_hydric_cycle, validate_woodland_hydric_observations,
};
pub(crate) use woodland_light::{
    apply_natural_woodland_light_cycle, validate_woodland_light_observations,
};
pub(crate) use woodland_nutrients::{
    WoodlandNutrientReceipt, apply_natural_woodland_nutrient_cycle, is_nutrient_substrate,
    validate_woodland_nutrient_custody,
};
pub(crate) use woodland_population::{
    apply_natural_woodland_population_cycle, validate_woodland_population_custody,
};
pub(crate) use woodland_water::{
    apply_natural_woodland_water_cycle, validate_woodland_water_custody,
};

#[cfg(test)]
#[path = "world_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "trees_tests.rs"]
mod trees_tests;

#[cfg(test)]
#[path = "transplant_tests.rs"]
mod transplant_tests;

#[cfg(test)]
#[path = "tree_chopping_tests.rs"]
mod tree_chopping_tests;

#[cfg(test)]
#[path = "tree_occupancy_tests.rs"]
mod tree_occupancy_tests;

#[cfg(test)]
#[path = "chunk_query_tests.rs"]
mod chunk_query_tests;

#[cfg(test)]
#[path = "temple_tests.rs"]
mod temple_tests;

#[cfg(test)]
#[path = "mineral_tests.rs"]
mod mineral_tests;

#[cfg(test)]
#[path = "mineral_grade_tests.rs"]
mod mineral_grade_tests;
