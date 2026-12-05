//! Owns the persistent root runtime state and deterministic subsystem state graph.

use std::fmt::{Debug, Formatter};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::combat::CombatState;
use crate::energy::{EnergyState, EnergyStoreRecord};
use crate::equipment::{EquipmentRecord, EquipmentState};
use crate::fluid::{FluidState, FluidStoreRecord};
use crate::geology::{GeologicalKnowledgeState, GeologyState};
use crate::inventory::{InventoryState, StockpileRecord};
use crate::kobolds::KoboldState;
use crate::labor::PlayerWorkState;
use crate::logistics::LogisticsState;
use crate::mining::MiningState;
use crate::production::ProductionState;
use crate::spatial::VoxelCoord;
use crate::structural::StructureState;
use crate::surface::{SurfaceResourceRecord, SurfaceResourceState};
use crate::survival::{SurvivalState, Vitality};
use crate::world::WorldState;

use super::time::{ControlTick, SimulationTick};

/// Mutable runtime state that must survive execution and restart boundaries.
#[cfg_attr(any(test, feature = "test-gameplay"), derive(Clone, PartialEq, Eq))]
pub struct AppState {
    clock: ClockState,
    systems: SystemState,
}

/// Serializes the complete trusted runtime root only through the persistence envelope.
///
/// `AppState` intentionally does not implement `Serialize`: public read access must not become an
/// alternate route to hidden geological truth. Persistence is the sole owner of that complete
/// representation.
pub(crate) fn serialize_app_state<S>(state: &&AppState, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    #[derive(Serialize)]
    struct PersistentAppState<'state> {
        clock: &'state ClockState,
        systems: &'state SystemState,
    }

    PersistentAppState {
        clock: &state.clock,
        systems: &state.systems,
    }
    .serialize(serializer)
}

/// Actor-safe diagnostics for the runtime root.
///
/// Persistence deliberately owns hidden geological truth, which is not part of the public read
/// surface. A derived `Debug` implementation would bypass that boundary and turn ordinary
/// diagnostics into an oracle for deposit truth.
impl Debug for AppState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AppState")
            .field("simulation_tick", &self.clock.simulation_tick)
            .field("control_tick", &self.clock.control_tick)
            .field("energy", &self.systems.energy)
            .field("fluid", &self.systems.fluid)
            .field("equipment", &self.systems.equipment)
            .field("structures", &self.systems.structures)
            .field("world", &self.systems.world)
            .field("surface", &self.systems.surface)
            .field("kobolds", &"hidden local-only creature state")
            .field("geological_knowledge", &self.systems.geological_knowledge)
            .field("inventory", &self.systems.inventory)
            .field("logistics", &self.systems.logistics)
            .field("production", &self.systems.production)
            .field("mining", &self.systems.mining)
            .field("player_work", &self.systems.player_work)
            .field("survival", &self.systems.survival)
            .finish_non_exhaustive()
    }
}

/// Raw current-schema state representation used only inside the trusted persistence envelope.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppStateRepresentation {
    clock: ClockState,
    systems: SystemState,
}

/// Decodes untrusted current-schema state for `LoadedSaveEnvelope`; callers must still promote it
/// through the persistence validator before runtime use.
pub(crate) fn deserialize_unvalidated_app_state<'de, D>(
    deserializer: D,
) -> Result<AppState, D::Error>
where
    D: Deserializer<'de>,
{
    let representation = AppStateRepresentation::deserialize(deserializer)?;
    Ok(AppState {
        clock: representation.clock,
        systems: representation.systems,
    })
}

// Keep the private owner bundle on the same cloning boundary as `AppState`; otherwise internal
// production code could bypass the root-level whole-world clone restriction through `systems`.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-gameplay"), derive(Clone, PartialEq, Eq))]
#[serde(deny_unknown_fields)]
struct SystemState {
    energy: EnergyState,
    fluid: FluidState,
    equipment: EquipmentState,
    structures: StructureState,
    world: WorldState,
    #[serde(serialize_with = "crate::surface::serialize_surface_resource_state")]
    surface: SurfaceResourceState,
    kobolds: KoboldState,
    combat: CombatState,
    geology: GeologyState,
    geological_knowledge: GeologicalKnowledgeState,
    inventory: InventoryState,
    logistics: LogisticsState,
    production: ProductionState,
    #[serde(serialize_with = "crate::mining::serialize_mining_state")]
    mining: MiningState,
    player_work: PlayerWorkState,
    survival: SurvivalState,
}

// Clock cloning/equality is likewise only needed by test snapshots of the complete runtime root.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-gameplay"), derive(Clone, PartialEq, Eq))]
#[serde(deny_unknown_fields)]
struct ClockState {
    simulation_tick: SimulationTick,
    control_tick: ControlTick,
}

impl AppState {
    /// Internal, complete snapshot for an exceptional slow/control boundary
    /// which may reject after otherwise committed work. Keep it narrower than
    /// exposing `Clone` on the public root, which would leak hidden world truth.
    pub(crate) fn snapshot_for_control_transaction(&self) -> Self {
        Self {
            clock: ClockState {
                simulation_tick: self.clock.simulation_tick,
                control_tick: self.clock.control_tick,
            },
            systems: SystemState {
                energy: self.systems.energy.clone(),
                fluid: self.systems.fluid.clone(),
                equipment: self.systems.equipment.clone(),
                structures: self.systems.structures.clone(),
                world: self.systems.world.clone(),
                surface: self.systems.surface.snapshot_for_control_transaction(),
                kobolds: self.systems.kobolds.clone(),
                combat: self.systems.combat.clone(),
                geology: self.systems.geology.clone(),
                geological_knowledge: self.systems.geological_knowledge.clone(),
                inventory: self.systems.inventory.clone(),
                logistics: self.systems.logistics.clone(),
                production: self.systems.production.clone(),
                mining: self.systems.mining.clone(),
                player_work: self.systems.player_work.clone(),
                survival: self.systems.survival.clone(),
            },
        }
    }

    /// Builds a fresh deterministic runtime state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            clock: ClockState {
                simulation_tick: SimulationTick::ZERO,
                control_tick: ControlTick::ZERO,
            },
            systems: SystemState {
                energy: EnergyState::new(),
                fluid: FluidState::new(),
                equipment: EquipmentState::new(),
                structures: StructureState::new(),
                world: WorldState::new(),
                surface: SurfaceResourceState::new(),
                kobolds: KoboldState::new(),
                combat: CombatState::new(),
                geology: GeologyState::new(),
                geological_knowledge: GeologicalKnowledgeState::new(),
                inventory: InventoryState::new(),
                logistics: LogisticsState::new(),
                production: ProductionState::new(),
                mining: MiningState::new(),
                player_work: PlayerWorkState::new(),
                survival: SurvivalState::new(),
            },
        }
    }

    /// Returns the current authoritative simulation tick.
    #[must_use]
    pub const fn tick(&self) -> SimulationTick {
        self.clock.simulation_tick
    }

    /// Returns the current high-frequency authoritative control/kinematic tick.
    #[must_use]
    pub const fn control_tick(&self) -> ControlTick {
        self.clock.control_tick
    }

    /// One living actor's current observation point, or a logistics-only
    /// capability fixture that has not initialized survival. A dead player
    /// retains physical custody and collision, not live environmental sight.
    /// World owners still use their authoritative, unfiltered locations.
    pub(crate) fn player_observation_position(&self) -> Option<VoxelCoord> {
        if self
            .systems
            .survival
            .player()
            .is_some_and(|player| player.vitality() == Vitality::ZERO)
        {
            return None;
        }
        self.systems
            .logistics
            .player()
            .map(|player| player.position())
    }

    /// Returns read-only authoritative finite-energy state.
    #[must_use]
    pub const fn energy(&self) -> &EnergyState {
        &self.systems.energy
    }

    /// Iterates finite energy stores explicitly located at the admitted player's exact voxel.
    ///
    /// No stores are observable before logistics admission. Callers cannot supply an arbitrary
    /// voxel, so ordinary actor policy can rediscover local batteries, flywheels, and thermal
    /// stores without enumerating remote energy custody or retaining fixture identities.
    pub fn available_local_energy_stores(&self) -> impl Iterator<Item = &EnergyStoreRecord> {
        let player_position = self.player_observation_position();
        player_position
            .into_iter()
            .flat_map(move |position| self.systems.logistics.energy_stores_at(position))
            .map(|store| {
                self.systems.energy.get_store(store).unwrap_or_else(|| {
                    panic!(
                        "runtime invariant broken: logistics references missing energy store {}",
                        store.value()
                    )
                })
            })
    }

    pub(crate) fn energy_state_mut(&mut self) -> &mut EnergyState {
        &mut self.systems.energy
    }

    /// Returns read-only authoritative finite fluid state.
    #[must_use]
    pub const fn fluid(&self) -> &FluidState {
        &self.systems.fluid
    }

    /// Iterates finite fluid stores explicitly located at the admitted player's exact voxel.
    ///
    /// No stores are observable before logistics admission. Callers cannot supply an arbitrary
    /// voxel, so ordinary player policy can discover a nearby vessel without enumerating remote
    /// fluid custody or already knowing a store identity.
    pub fn available_local_fluid_stores(&self) -> impl Iterator<Item = &FluidStoreRecord> {
        let player_position = self.player_observation_position();
        player_position
            .into_iter()
            .flat_map(move |position| {
                self.systems
                    .logistics
                    .fluid_stores_at(position)
                    .chain(self.systems.logistics.carried_water_jar())
            })
            .map(|store| {
                self.systems.fluid.get_store(store).unwrap_or_else(|| {
                    panic!(
                        "runtime invariant broken: logistics references missing fluid store {}",
                        store.value()
                    )
                })
            })
    }

    pub(crate) fn fluid_state_mut(&mut self) -> &mut FluidState {
        &mut self.systems.fluid
    }

    /// Returns read-only authoritative equipment state.
    #[must_use]
    pub const fn equipment(&self) -> &EquipmentState {
        &self.systems.equipment
    }

    /// Iterates stationary or player-carried equipment at the admitted player's exact voxel.
    ///
    /// No equipment is observable before logistics admission. Callers cannot supply an arbitrary
    /// voxel, so ordinary actor policy can rediscover local tools and machines without enumerating
    /// remote equipment custody or retaining setup identities.
    pub fn available_local_equipment(&self) -> impl Iterator<Item = &EquipmentRecord> {
        let live_observer = self.player_observation_position().is_some();
        self.systems
            .logistics
            .player_local_equipment()
            .filter(move |_| live_observer)
            .map(|equipment| {
                self.systems
                    .equipment
                    .get_equipment(equipment)
                    .unwrap_or_else(|| {
                        panic!(
                            "runtime invariant broken: local logistics references missing equipment {}",
                            equipment.value()
                        )
                    })
            })
    }

    pub(crate) fn equipment_state_mut(&mut self) -> &mut EquipmentState {
        &mut self.systems.equipment
    }

    /// Returns read-only authoritative structural state.
    #[must_use]
    pub const fn structures(&self) -> &StructureState {
        &self.systems.structures
    }

    pub(crate) fn structure_state_mut(&mut self) -> &mut StructureState {
        &mut self.systems.structures
    }

    /// Materialized framing in the player's immediate 3 x 3 horizontal neighborhood.
    ///
    /// Queries only the structure owner's indexed cells, including the occupied standing
    /// level and two cells overhead. No remote plans, geometry or settlement topology is
    /// returned, and dead players lose this observer capability.
    pub fn available_nearby_structural_members(
        &self,
    ) -> Vec<&crate::structural::StructuralElementRecord> {
        let Some(here) = self.player_observation_position() else {
            return Vec::new();
        };
        let mut visible = std::collections::BTreeSet::new();
        for x_offset in -1..=1 {
            let Some(x) = here.x().checked_add(x_offset) else {
                continue;
            };
            for z_offset in -1..=1 {
                let Some(z) = here.z().checked_add(z_offset) else {
                    continue;
                };
                for y_offset in 0..=2 {
                    let Some(y) = here.y().checked_add(y_offset) else {
                        continue;
                    };
                    for member in self
                        .systems
                        .structures
                        .elements_covering(VoxelCoord::new(x, y, z))
                    {
                        if !member.embodied_material().is_empty() {
                            visible.insert(member.id());
                        }
                    }
                }
            }
        }
        visible
            .into_iter()
            .map(|id| {
                self.systems.structures.get_element(id).unwrap_or_else(|| {
                    unreachable!("local structural index references existing member")
                })
            })
            .collect()
    }

    /// Returns read-only authoritative generated block-world state.
    #[must_use]
    pub const fn world(&self) -> &WorldState {
        &self.systems.world
    }

    /// Only trunks physically adjoining the admitted player's voxel are observable.
    /// World-wide forest records remain under the world owner.
    pub fn available_adjacent_trees(&self) -> impl Iterator<Item = &crate::world::TreeRecord> {
        let here = self.player_observation_position();
        here.into_iter()
            .flat_map(move |here| {
                [
                    here.x()
                        .checked_add(1)
                        .map(|x| crate::spatial::VoxelCoord::new(x, here.y(), here.z())),
                    here.x()
                        .checked_sub(1)
                        .map(|x| crate::spatial::VoxelCoord::new(x, here.y(), here.z())),
                    here.z()
                        .checked_add(1)
                        .map(|z| crate::spatial::VoxelCoord::new(here.x(), here.y(), z)),
                    here.z()
                        .checked_sub(1)
                        .map(|z| crate::spatial::VoxelCoord::new(here.x(), here.y(), z)),
                ]
            })
            .flatten()
            .filter_map(|root| self.systems.world.tree_at(root))
    }

    pub(crate) fn world_state_mut(&mut self) -> &mut WorldState {
        &mut self.systems.world
    }

    /// Returns finite loose world matter to owning core systems only.
    #[must_use]
    pub(crate) const fn surface(&self) -> &SurfaceResourceState {
        &self.systems.surface
    }

    /// Iterates currently gatherable loose matter at the admitted player's exact voxel.
    ///
    /// No resources are observable before logistics admission. Callers cannot supply an arbitrary
    /// voxel, so this surface cannot be used to scan remote world state.
    pub fn available_surface_resources(&self) -> impl Iterator<Item = &SurfaceResourceRecord> {
        let player_position = self.player_observation_position();
        self.systems.surface.available_resources_at(player_position)
    }

    pub(crate) fn surface_state_mut(&mut self) -> &mut SurfaceResourceState {
        &mut self.systems.surface
    }

    pub(crate) const fn kobold_state(&self) -> &KoboldState {
        &self.systems.kobolds
    }

    pub(crate) fn kobold_state_mut(&mut self) -> &mut KoboldState {
        &mut self.systems.kobolds
    }

    pub(crate) const fn combat(&self) -> &CombatState {
        &self.systems.combat
    }

    pub(crate) fn combat_state_mut(&mut self) -> &mut CombatState {
        &mut self.systems.combat
    }

    /// Returns authoritative geological truth to owning core systems only.
    ///
    /// Player-facing adapters must use `geological_knowledge()` rather than enumerating hidden
    /// deposit records directly.
    #[must_use]
    pub(crate) const fn geology(&self) -> &GeologyState {
        &self.systems.geology
    }

    pub(crate) fn geology_state_mut(&mut self) -> &mut GeologyState {
        &mut self.systems.geology
    }

    /// Returns acquired geological evidence without exposing it as authoritative world truth.
    #[must_use]
    pub const fn geological_knowledge(&self) -> &GeologicalKnowledgeState {
        &self.systems.geological_knowledge
    }

    pub(crate) fn geological_knowledge_state_mut(&mut self) -> &mut GeologicalKnowledgeState {
        &mut self.systems.geological_knowledge
    }

    /// Returns read-only authoritative stockpile state.
    #[must_use]
    pub const fn inventory(&self) -> &InventoryState {
        &self.systems.inventory
    }

    /// Iterates stationary stockpiles explicitly located at the admitted player's exact voxel.
    ///
    /// The player-carried stockpile is intentionally excluded because it is exposed through
    /// `assess_player_carrying`. No ground stockpiles are observable before logistics admission,
    /// and callers cannot supply an arbitrary voxel to scan remote inventory custody.
    pub fn available_local_ground_stockpiles(&self) -> impl Iterator<Item = &StockpileRecord> {
        let player_position = self.player_observation_position();
        player_position
            .into_iter()
            .flat_map(|position| self.systems.logistics.stockpiles_at(position))
            .map(|stockpile| {
                self.systems
                    .inventory
                    .get_stockpile(stockpile)
                    .unwrap_or_else(|| {
                        panic!(
                            "runtime invariant broken: logistics references missing stockpile {}",
                            stockpile.value()
                        )
                    })
            })
    }

    pub(crate) fn inventory_state_mut(&mut self) -> &mut InventoryState {
        &mut self.systems.inventory
    }

    /// Returns read-only authoritative player world-location and carried-custody state.
    #[must_use]
    pub const fn logistics(&self) -> &LogisticsState {
        &self.systems.logistics
    }

    /// A built enclosure occupies storage floor space and blocks scout traversal.
    /// It is not an opaque full-cell wall: worksite fires and players may share
    /// its voxel. This read resolves the inventory owner through local custody.
    #[must_use]
    pub(crate) fn has_enclosed_stockpile_at(&self, position: VoxelCoord) -> bool {
        self.systems.logistics.stockpiles_at(position).any(|id| {
            self.systems
                .inventory
                .get_stockpile(id)
                .is_some_and(|store| store.enclosure().is_some())
        })
    }

    /// Iterates actor-visible adjacent destinations from the persisted opening-access graph.
    ///
    /// Callers cannot query an arbitrary origin, so this exposes only persisted traversal
    /// destinations adjacent to the admitted player's current voxel rather than the complete
    /// opening-access graph. Continuous body locomotion does not require these edges.
    pub fn available_adjacent_traversal_destinations(
        &self,
    ) -> impl Iterator<Item = crate::spatial::VoxelCoord> + '_ {
        self.player_observation_position()
            .into_iter()
            .flat_map(|position| self.systems.logistics.traversable_destinations(position))
    }

    pub(crate) fn logistics_state_mut(&mut self) -> &mut LogisticsState {
        &mut self.systems.logistics
    }

    pub(crate) fn rebuild_derived_indexes(&mut self) {
        // Trusted load calls this on decoded state before semantic validation. Rebuilders must
        // therefore derive index identity from persisted collection keys, never from unchecked
        // record-internal IDs; owner validation rejects any key/record mismatch afterward.
        self.systems.energy.rebuild_derived_indexes();
        self.systems.inventory.rebuild_derived_indexes();
        self.systems.equipment.rebuild_derived_indexes();
        self.systems.fluid.rebuild_derived_indexes();
        self.systems.structures.rebuild_derived_indexes();
        self.systems.geology.rebuild_derived_indexes();
        self.systems.geological_knowledge.rebuild_derived_indexes();
        self.systems.production.rebuild_derived_indexes();
        self.systems.mining.rebuild_derived_indexes();
        self.systems.surface.rebuild_derived_indexes();
        self.systems.logistics.rebuild_derived_indexes();
        // Survival, player work, and world hold no derived indexes:
        // their persisted records are the complete continuation state.
    }

    /// Returns read-only authoritative production scheduling state.
    #[must_use]
    pub const fn production(&self) -> &ProductionState {
        &self.systems.production
    }

    pub(crate) fn production_state_mut(&mut self) -> &mut ProductionState {
        &mut self.systems.production
    }

    /// Returns read-only durable geological extraction work.
    #[must_use]
    pub const fn mining(&self) -> &MiningState {
        &self.systems.mining
    }

    pub(crate) fn mining_state_mut(&mut self) -> &mut MiningState {
        &mut self.systems.mining
    }

    /// Returns the local player's exclusive active-work owner.
    #[must_use]
    pub const fn player_work(&self) -> &PlayerWorkState {
        &self.systems.player_work
    }

    pub(crate) fn player_work_state_mut(&mut self) -> &mut PlayerWorkState {
        &mut self.systems.player_work
    }

    /// Returns read-only authoritative player survival state.
    #[must_use]
    pub const fn survival(&self) -> &SurvivalState {
        &self.systems.survival
    }

    pub(crate) fn survival_state_mut(&mut self) -> &mut SurvivalState {
        &mut self.systems.survival
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

mod headroom;
mod validation;

#[cfg(test)]
#[path = "state/observation_tests.rs"]
mod observation_tests;

pub(crate) use validation::debug_assert_runtime_invariants;
pub use validation::{StateValidationError, validate_loaded_state};

pub(crate) fn apply_clock_advance(state: &mut AppState, next_tick: SimulationTick) {
    let control_tick = ControlTick::from_simulation_tick(next_tick)
        .unwrap_or_else(|| panic!("simulation tick has no representable control boundary"));
    state.clock.simulation_tick = next_tick;
    state.clock.control_tick = control_tick;
}

pub(crate) fn apply_control_clock_advance(state: &mut AppState, next_tick: ControlTick) {
    assert_eq!(
        next_tick.simulation_tick(),
        state.clock.simulation_tick,
        "control-only clock advance cannot cross a slow-simulation boundary"
    );
    state.clock.control_tick = next_tick;
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
