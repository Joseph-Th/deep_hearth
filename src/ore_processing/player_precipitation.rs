//! Player-selected exact-local chemical reaction through the production owner.

use std::error::Error;
use std::fmt::{Display, Formatter};

use super::{ChemicalReactionRequest, ChemicalReactionResolutionError, resolve_chemical_reaction};
use crate::core::quantity::Energy;
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::energy::{EnergyStoreId, calculate_mass_specific_energy};
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, MaterialStackProjectionError, StockpileId};
use crate::logistics::PlayerInventoryProjection;
use crate::material::MaterialPhase;
use crate::production::{
    ProcessId, ProcessOutputRoute, ProcessOutputStreamId, StartPlayerProcessError,
    ValidatedStartProcess,
};
use crate::registry::Registries;

/// Exact authored energy budget for one complete charge, before live supply admission.
pub fn chemical_reaction_energy(registries: &Registries, process: ProcessId) -> Option<Energy> {
    let definition = registries.ore_processing().get_chemical_reaction(process)?;
    let charge = definition.charge();
    Some(calculate_mass_specific_energy(
        charge.ore_mass.checked_add(charge.reductant_mass)?,
        definition.operating_profile().specific_energy(),
    ))
}

#[derive(Clone, Copy)]
pub struct PlayerReactionRequest<'a> {
    pub process: ProcessId,
    pub ore: &'a MaterialStackProjection,
    pub reductant: &'a MaterialStackProjection,
    pub equipment: EquipmentId,
    pub energy_store: EnergyStoreId,
    pub primary_destination: StockpileId,
    pub residue_destination: StockpileId,
}

impl PlayerReactionRequest<'_> {
    /// Observe the exact unconsumed reactant cohorts after the caller has
    /// received this charge's completion receipt. Never choose replacement
    /// material by row or name. This is not authorization for another charge.
    pub fn remaining_after_charge(
        self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<Option<(MaterialStackProjection, MaterialStackProjection)>, PlayerReactionError>
    {
        let charge = registries
            .ore_processing()
            .get_chemical_reaction(self.process)
            .ok_or(PlayerReactionError::UnknownProcess)?
            .charge();
        let ore = self
            .ore
            .remainder_after_consumption(registries, state, charge.ore_mass)
            .map_err(PlayerReactionError::Stack)?;
        let reductant = self
            .reductant
            .remainder_after_consumption(registries, state, charge.reductant_mass)
            .map_err(PlayerReactionError::Stack)?;
        Ok(ore.zip(reductant))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerReactionPreview {
    pub duration: TickSpan,
    pub required_energy: Energy,
}

/// A currently observable candidate, not an authorization. Both adapters
/// obtain admission from the same exact-stack, routed production validator.
pub struct PlayerReactionChoice<'a> {
    pub request: PlayerReactionRequest<'a>,
    pub admission: Result<PlayerReactionPreview, PlayerReactionError>,
}

/// Nominally absent requirements, separate from live start admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingReactionPrerequisite {
    ChargePair,
    Station,
    EnergyCapacity,
    ProductDestination,
    ResidueDestination,
}

#[derive(Default)]
pub struct PlayerReactionCatalog<'a> {
    pub choices: Vec<PlayerReactionChoice<'a>>,
    pub missing: Vec<MissingReactionPrerequisite>,
}

struct ReactionRoutes {
    stations: Vec<EquipmentId>,
    stores: Vec<EnergyStoreId>,
    products: Vec<StockpileId>,
    residues: Vec<StockpileId>,
}

impl ReactionRoutes {
    fn missing(&self) -> Vec<MissingReactionPrerequisite> {
        use MissingReactionPrerequisite::*;
        [
            (self.stations.is_empty(), Station),
            (self.stores.is_empty(), EnergyCapacity),
            (self.products.is_empty(), ProductDestination),
            (self.residues.is_empty(), ResidueDestination),
        ]
        .into_iter()
        .filter_map(|(absent, requirement)| absent.then_some(requirement))
        .collect()
    }
}

fn reaction_destinations(
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    phase: MaterialPhase,
    temperature: crate::core::quantity::Temperature,
) -> Vec<StockpileId> {
    inventory
        .local_containers()
        .iter()
        .map(|pile| pile.stockpile())
        .filter(|id| {
            state.inventory().get_stockpile(*id).is_some_and(|pile| {
                let profile = pile.storage_profile();
                profile.can_store_phase(phase) && profile.maximum_temperature() >= temperature
            })
        })
        .collect()
}

fn pure(stack: &MaterialStackProjection) -> bool {
    stack
        .composition()
        .parts_per_million(stack.commodity().material())
        == 1_000_000
}

fn reaction_routes(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    definition: super::ChemicalReactionDefinition,
) -> Option<ReactionRoutes> {
    let topology = registries.process_topology(definition.process())?;
    let energy = chemical_reaction_energy(registries, definition.process())?;
    let charge = definition.charge();
    let destinations = |commodity: crate::material::CommodityKey| {
        reaction_destinations(
            state,
            inventory,
            registries
                .materials()
                .get_form(commodity.form())
                .expect("authored reaction form")
                .phase(),
            definition.operating_temperature(),
        )
    };
    Some(ReactionRoutes {
        stations: state
            .available_local_equipment()
            .filter(|record| {
                !state.logistics().is_equipment_carried(record.id())
                    && topology.nominal_providers().contains(&record.definition())
            })
            .map(|record| record.id())
            .collect(),
        stores: state
            .available_local_energy_stores()
            .filter(|record| {
                topology
                    .compatible_energy_stores()
                    .contains(&record.definition())
                    && registries
                        .energy()
                        .get_store(record.definition())
                        .is_some_and(|store| store.capacity() >= energy)
            })
            .map(|record| record.id())
            .collect(),
        products: destinations(charge.primary),
        residues: destinations(charge.residue),
    })
}

fn append_reaction_choices<'a>(
    registries: &Registries,
    state: &AppState,
    routes: &ReactionRoutes,
    process: ProcessId,
    (ore, reductant): (&'a MaterialStackProjection, &'a MaterialStackProjection),
    choices: &mut Vec<PlayerReactionChoice<'a>>,
) {
    for &equipment in &routes.stations {
        for &energy_store in &routes.stores {
            for &primary_destination in &routes.products {
                for &residue_destination in &routes.residues {
                    let request = PlayerReactionRequest {
                        equipment,
                        energy_store,
                        primary_destination,
                        residue_destination,
                        process,
                        ore,
                        reductant,
                    };
                    let admission = validate_start_player_reaction(registries, state, request)
                        .map(|(preview, _)| preview);
                    choices.push(PlayerReactionChoice { request, admission });
                }
            }
        }
    }
}

/// Enumerate complete pure charge pairs in one accessible stockpile and
/// nominally suitable local infrastructure, including absent prerequisites.
/// Live reservations, wear, energy
/// and temperature admission are checked separately on each route.
pub fn player_reaction_catalog<'a>(
    registries: &Registries,
    state: &AppState,
    inventory: &'a PlayerInventoryProjection,
    process: ProcessId,
) -> PlayerReactionCatalog<'a> {
    let Some(definition) = registries.ore_processing().get_chemical_reaction(process) else {
        return PlayerReactionCatalog::default();
    };
    let Some(routes) = reaction_routes(registries, state, inventory, definition) else {
        return PlayerReactionCatalog::default();
    };
    let charge = definition.charge();
    let mut catalog = PlayerReactionCatalog {
        choices: Vec::new(),
        missing: routes.missing(),
    };
    let mut has_pair = false;
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        for ore in pile.stacks().iter().filter(|stack| {
            stack.commodity() == charge.ore && pure(stack) && stack.mass() >= charge.ore_mass
        }) {
            for reductant in pile.stacks().iter().filter(|stack| {
                charge.matches_reductant(stack.commodity())
                    && pure(stack)
                    && stack.mass() >= charge.reductant_mass
            }) {
                has_pair = true;
                append_reaction_choices(
                    registries,
                    state,
                    &routes,
                    process,
                    (ore, reductant),
                    &mut catalog.choices,
                );
            }
        }
    }
    if !has_pair {
        catalog
            .missing
            .push(MissingReactionPrerequisite::ChargePair);
    }
    catalog
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlayerReactionError {
    UnknownProcess,
    DifferentSources,
    WrongOreStack,
    WrongReductantStack,
    Stack(MaterialStackProjectionError),
    Reaction(ChemicalReactionResolutionError),
    Start(StartPlayerProcessError),
}

impl Display for PlayerReactionError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownProcess => f.write_str("select a registered chemical reaction"),
            Self::DifferentSources => {
                f.write_str("both reactants must be in the same local stockpile")
            }
            Self::WrongOreStack => {
                f.write_str("select the reaction's chemically pure crushed ore, not mixed ore")
            }
            Self::WrongReductantStack => {
                f.write_str("select the reaction's pure reductant in an accepted form")
            }
            Self::Stack(error) => write!(f, "selected charge unavailable: {error}"),
            Self::Reaction(error) => Display::fmt(error, f),
            Self::Start(error) => Display::fmt(error, f),
        }
    }
}

impl Error for PlayerReactionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Stack(error) => Some(error),
            Self::Reaction(error) => Some(error),
            Self::Start(error) => Some(error),
            _ => None,
        }
    }
}

/// Exact stack slices and both output reservations are resolved through the
/// same reaction and player production admission used for all other work.
/// Read-only until the returned validated start is committed.
pub fn validate_start_player_reaction(
    registries: &Registries,
    state: &AppState,
    request: PlayerReactionRequest<'_>,
) -> Result<(PlayerReactionPreview, ValidatedStartProcess), PlayerReactionError> {
    validate_order_reaction(
        registries,
        state,
        request,
        crate::production::OrderAdmission::Player,
    )
}

pub(crate) fn validate_order_reaction(
    registries: &Registries,
    state: &AppState,
    request: PlayerReactionRequest<'_>,
    admission: crate::production::OrderAdmission,
) -> Result<(PlayerReactionPreview, ValidatedStartProcess), PlayerReactionError> {
    let definition = registries
        .ore_processing()
        .get_chemical_reaction(request.process)
        .ok_or(PlayerReactionError::UnknownProcess)?;
    let charge = definition.charge();
    let source = request.ore.stockpile();
    if request.reductant.stockpile() != source {
        return Err(PlayerReactionError::DifferentSources);
    }
    if request.ore.commodity() != charge.ore || !pure(request.ore) {
        return Err(PlayerReactionError::WrongOreStack);
    }
    if !charge.matches_reductant(request.reductant.commodity()) || !pure(request.reductant) {
        return Err(PlayerReactionError::WrongReductantStack);
    }
    let mut selections = request
        .ore
        .selections_for_mass(state, source, charge.ore_mass)
        .map_err(PlayerReactionError::Stack)?;
    selections.extend(
        request
            .reductant
            .selections_for_mass(state, source, charge.reductant_mass)
            .map_err(PlayerReactionError::Stack)?,
    );
    let reaction = resolve_chemical_reaction(
        registries,
        state,
        ChemicalReactionRequest::new(
            request.process,
            source,
            &selections,
            request.equipment,
            request.energy_store,
        ),
    )
    .map_err(PlayerReactionError::Reaction)?;
    let resolution = reaction.process_resolution();
    let preview = PlayerReactionPreview {
        duration: resolution.duration(),
        required_energy: reaction.required_energy(),
    };
    let start = admission
        .start_routed(
            registries,
            state,
            resolution,
            source,
            &[
                ProcessOutputRoute::new(
                    ProcessOutputStreamId::PRIMARY,
                    request.primary_destination,
                ),
                ProcessOutputRoute::new(
                    ProcessOutputStreamId::RESIDUE,
                    request.residue_destination,
                ),
            ],
        )
        .map_err(PlayerReactionError::Start)?;
    Ok((preview, start))
}
