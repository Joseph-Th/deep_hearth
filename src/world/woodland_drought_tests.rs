//! Species-specific hydric stress, recovery and mortality contracts.

use super::*;

#[test]
fn stress_is_bounded_recoverable_and_species_specific() {
    let spring = SimulationTick::new(POPULATION_TICKS);
    let summer = SimulationTick::new(WOODLAND_SEASON_TICKS);
    let winter = SimulationTick::new(3 * WOODLAND_SEASON_TICKS);
    let willow = demand_ppm(TreeSpecies::Willow, spring);
    let juniper = demand_ppm(TreeSpecies::Juniper, spring);
    assert!(willow > juniper);
    assert_eq!(demand_ppm(TreeSpecies::Willow, summer), willow * 3 / 2);
    assert_eq!(demand_ppm(TreeSpecies::Willow, winter), 0);
    assert_eq!(demand_ppm(TreeSpecies::Juniper, winter), juniper / 2);
    assert_eq!(
        HydricState::UNOBSERVED.observe(willow, 0),
        HydricState::UNOBSERVED
    );
    let healthy = HydricState::UNOBSERVED.observe(willow, willow);
    assert!(healthy.reliant);
    let mild = healthy.observe(willow, willow / 2);
    assert_eq!(mild.stress, 1);
    let severe = mild.observe(willow, 0);
    assert_eq!(severe.stress, 3);
    assert_eq!(severe.productivity_ppm(), 625_000);
    assert!(!severe.can_reproduce());
    assert_eq!(severe.observe(0, 0), severe);
    assert_eq!(severe.observe(willow, willow).stress, 1);
    let dead = (0..4).fold(healthy, |state, _| state.observe(willow, 0));
    assert!(dead.is_lethal());
    assert_eq!(dead.productivity_ppm(), 0);
}
