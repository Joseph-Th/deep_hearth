//! Player-selected, exact-local galena/iron precipitation through the reaction owner.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::content::{
    FORM_CHIP, FORM_CRUSHED, FORM_SCRAP, MATERIAL_GALENA, MATERIAL_IRON,
    PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
};
use crate::core::quantity::{Energy, Mass};
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::energy::{EnergyStoreId, calculate_mass_specific_energy};
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, MaterialStackProjectionError, StockpileId};
use crate::production::{
    ProcessOutputRoute, ProcessOutputStreamId, StartPlayerProcessError, ValidatedStartProcess,
    validate_start_player_process_routed,
};
use crate::registry::Registries;

use super::precipitation_execution::{
    GALENA_MG, IRON_MG, LEAD_MG, MATTE_MG, PrecipitationRequest, PrecipitationResolutionError,
    resolve_precipitation_process,
};

/// The smallest exactly representable balanced charge. This is not a recipe
/// for generic sulfide ores; other chemistry needs its own physical resolver.
pub const GALENA_PRECIPITATION_CHARGE: PrecipitationCharge = PrecipitationCharge {
    galena: Mass::from_milligrams(GALENA_MG),
    iron: Mass::from_milligrams(IRON_MG),
    lead: Mass::from_milligrams(LEAD_MG),
    matte: Mass::from_milligrams(MATTE_MG),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrecipitationCharge {
    pub galena: Mass,
    pub iron: Mass,
    pub lead: Mass,
    pub matte: Mass,
}

/// Exact authored energy budget for one complete charge, before live supply admission.
pub fn galena_precipitation_energy(registries: &Registries) -> Option<Energy> {
    let profile = registries
        .ore_processing()
        .get_precipitation(PROCESS_PRECIPITATE_LEAD_FROM_GALENA)?
        .operating_profile();
    Some(calculate_mass_specific_energy(
        Mass::from_milligrams(GALENA_MG + IRON_MG),
        profile.specific_energy(),
    ))
}

#[derive(Clone, Copy)]
pub struct PlayerPrecipitationRequest<'a> {
    pub galena: &'a MaterialStackProjection,
    pub iron: &'a MaterialStackProjection,
    pub equipment: EquipmentId,
    pub energy_store: EnergyStoreId,
    pub lead_destination: StockpileId,
    pub matte_destination: StockpileId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerPrecipitationPreview {
    pub duration: TickSpan,
    pub required_energy: Energy,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlayerPrecipitationError {
    DifferentSources,
    WrongGalenaStack,
    WrongIronStack,
    Stack(MaterialStackProjectionError),
    Reaction(PrecipitationResolutionError),
    Start(StartPlayerProcessError),
}

impl Display for PlayerPrecipitationError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DifferentSources => {
                f.write_str("both reactants must be in the same local stockpile")
            }
            Self::WrongGalenaStack => {
                f.write_str("select chemically pure crushed galena (PbS), not mixed ore")
            }
            Self::WrongIronStack => f.write_str("select pure iron scrap or chips"),
            Self::Stack(error) => write!(f, "selected charge unavailable: {error}"),
            Self::Reaction(error) => Display::fmt(error, f),
            Self::Start(error) => Display::fmt(error, f),
        }
    }
}

impl Error for PlayerPrecipitationError {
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
pub fn validate_start_player_precipitation(
    registries: &Registries,
    state: &AppState,
    request: PlayerPrecipitationRequest<'_>,
) -> Result<(PlayerPrecipitationPreview, ValidatedStartProcess), PlayerPrecipitationError> {
    let source = request.galena.stockpile();
    if request.iron.stockpile() != source {
        return Err(PlayerPrecipitationError::DifferentSources);
    }
    let is_pure = |stack: &MaterialStackProjection, material| {
        stack.commodity().material() == material
            && stack.composition().parts_per_million(material) == 1_000_000
    };
    if request.galena.commodity().form() != FORM_CRUSHED
        || !is_pure(request.galena, MATERIAL_GALENA)
    {
        return Err(PlayerPrecipitationError::WrongGalenaStack);
    }
    if !matches!(request.iron.commodity().form(), FORM_SCRAP | FORM_CHIP)
        || !is_pure(request.iron, MATERIAL_IRON)
    {
        return Err(PlayerPrecipitationError::WrongIronStack);
    }
    let mut selections = request
        .galena
        .selections_for_mass(state, source, GALENA_PRECIPITATION_CHARGE.galena)
        .map_err(PlayerPrecipitationError::Stack)?;
    selections.extend(
        request
            .iron
            .selections_for_mass(state, source, GALENA_PRECIPITATION_CHARGE.iron)
            .map_err(PlayerPrecipitationError::Stack)?,
    );
    let reaction = resolve_precipitation_process(
        registries,
        state,
        PrecipitationRequest::new(
            PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
            source,
            &selections,
            request.equipment,
            request.energy_store,
        ),
    )
    .map_err(PlayerPrecipitationError::Reaction)?;
    let resolution = reaction.process_resolution();
    let preview = PlayerPrecipitationPreview {
        duration: resolution.duration(),
        required_energy: reaction.required_energy(),
    };
    let start = validate_start_player_process_routed(
        registries,
        state,
        resolution,
        source,
        &[
            ProcessOutputRoute::new(ProcessOutputStreamId::PRIMARY, request.lead_destination),
            ProcessOutputRoute::new(ProcessOutputStreamId::RESIDUE, request.matte_destination),
        ],
    )
    .map_err(PlayerPrecipitationError::Start)?;
    Ok((preview, start))
}
