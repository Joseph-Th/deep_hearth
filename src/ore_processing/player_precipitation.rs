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
use crate::production::{
    ProcessId, ProcessOutputRoute, ProcessOutputStreamId, StartPlayerProcessError,
    ValidatedStartProcess, validate_start_player_process_routed,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerReactionPreview {
    pub duration: TickSpan,
    pub required_energy: Energy,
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
    let definition = registries
        .ore_processing()
        .get_chemical_reaction(request.process)
        .ok_or(PlayerReactionError::UnknownProcess)?;
    let charge = definition.charge();
    let source = request.ore.stockpile();
    if request.reductant.stockpile() != source {
        return Err(PlayerReactionError::DifferentSources);
    }
    let pure = |stack: &MaterialStackProjection| {
        stack
            .composition()
            .parts_per_million(stack.commodity().material())
            == 1_000_000
    };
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
    let start = validate_start_player_process_routed(
        registries,
        state,
        resolution,
        source,
        &[
            ProcessOutputRoute::new(ProcessOutputStreamId::PRIMARY, request.primary_destination),
            ProcessOutputRoute::new(ProcessOutputStreamId::RESIDUE, request.residue_destination),
        ],
    )
    .map_err(PlayerReactionError::Start)?;
    Ok((preview, start))
}
