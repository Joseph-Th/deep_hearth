//! Operation errors must explain the physical blocker and preserve nested causes.

use super::*;
use crate::content::PROCESS_MELT_PURE_COPPER;

#[test]
fn actual_precipitation_denials_have_actionable_messages_and_error_causes() {
    use std::error::Error;

    let fixture = charge_fixture();
    let before = fixture.state.clone();
    let galena = MaterialLotSelection::new(fixture.galena, Mass::from_milligrams(GALENA_MG));
    let iron = MaterialLotSelection::new(fixture.iron, Mass::from_milligrams(IRON_MG));
    let single = [galena];
    let missing = resolve_chemical_reaction(
        &fixture.registries,
        &fixture.state,
        ChemicalReactionRequest::new(
            PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
            fixture.source,
            &single,
            fixture.furnace,
            fixture.electricity,
        ),
    )
    .unwrap_err();
    let underlying = "chemical charge requires both authored reactants";
    assert_eq!(
        missing.to_string(),
        format!("chemical reaction batch rejected: {underlying}")
    );
    assert_eq!(
        missing.source().map(ToString::to_string),
        Some(underlying.to_owned())
    );

    let wrong_charge = [
        galena,
        MaterialLotSelection::new(fixture.iron, Mass::from_milligrams(IRON_MG - 1)),
    ];
    let imbalance = resolve_chemical_reaction(
        &fixture.registries,
        &fixture.state,
        ChemicalReactionRequest::new(
            PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
            fixture.source,
            &wrong_charge,
            fixture.furnace,
            fixture.electricity,
        ),
    )
    .unwrap_err();
    assert_eq!(
        imbalance.to_string(),
        format!(
            "chemical reaction batch rejected: chemical charge has {GALENA_MG} mg ore and {} mg reductant; whole charge units require {GALENA_MG}:{IRON_MG} mg",
            IRON_MG - 1
        )
    );

    let selected = [galena, iron];
    let unknown = resolve_chemical_reaction(
        &fixture.registries,
        &fixture.state,
        ChemicalReactionRequest::new(
            PROCESS_MELT_PURE_COPPER,
            fixture.source,
            &selected,
            fixture.furnace,
            fixture.electricity,
        ),
    )
    .unwrap_err();
    assert_eq!(
        unknown.to_string(),
        format!(
            "chemical reaction process {} is not registered",
            PROCESS_MELT_PURE_COPPER.value()
        )
    );
    assert!(unknown.source().is_none());

    assert_eq!(fixture.state, before);
    assert_eq!(
        validate_loaded_state(&fixture.registries, &fixture.state),
        Ok(())
    );

    let job_error =
        ChemicalReactionJobValidationError::Powered(PoweredOreJobValidationError::MissingEnergy);
    assert_eq!(
        job_error.to_string(),
        "persisted chemical reaction job violates powered ore physics: missing consumed work-energy trace"
    );
    assert_eq!(
        job_error.source().map(ToString::to_string),
        Some("missing consumed work-energy trace".to_owned())
    );
}
