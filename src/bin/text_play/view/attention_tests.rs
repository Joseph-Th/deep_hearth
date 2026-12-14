//! Regression cases for visible resident-watch changes.

use super::*;

#[test]
fn survival_threshold_receipt_reports_all_changes_and_recoveries() {
    let healthy = Urgency {
        hunger: HungerState::Fed,
        hydration: HydrationState::Hydrated,
        thermal: ThermalComfortState::Comfortable,
        injured: false,
        dead: false,
    };
    let exposed = Urgency {
        hunger: HungerState::Hungry,
        hydration: HydrationState::Thirsty,
        thermal: ThermalComfortState::Chilly,
        injured: true,
        dead: false,
    };
    assert_eq!(
        Urgency::change_description(Some(healthy), Some(healthy)),
        None
    );
    assert_eq!(Urgency::change_description(None, None), None);
    assert_eq!(
        Urgency::change_description(Some(healthy), Some(exposed)).as_deref(),
        Some(
            "food: Fed -> Hungry; hydration: Hydrated -> Thirsty; warmth: Comfortable -> Chilly; injury appeared"
        )
    );
    assert_eq!(
        Urgency::change_description(Some(exposed), Some(healthy)).as_deref(),
        Some(
            "food: Hungry -> Fed; hydration: Thirsty -> Hydrated; warmth: Chilly -> Comfortable; injury recovered"
        )
    );
    assert_eq!(
        Urgency::change_description(Some(exposed), None).as_deref(),
        Some("player survival assessment availability changed")
    );
}

fn resident(x: i64, defending: bool) -> ResidentAttentionRecord {
    ResidentAttentionRecord {
        role: KoboldRole::TempleWarden,
        position: VoxelCoord::new(x, 0, 0),
        defending,
    }
}

#[test]
fn newly_near_resident_cannot_be_hidden_by_departure_of_another_of_the_same_role() {
    let player = VoxelCoord::new(0, 0, 0);
    let before = [resident(-1, false), resident(2, false)];
    let after = [resident(-2, false), resident(1, false)];
    assert_eq!(
        resident_attention(&before, &after, player, player),
        Some("A resident is now visible near your immediate position.")
    );
}

#[test]
fn newly_defensive_resident_cannot_be_hidden_by_another_lowering_guard() {
    let player = VoxelCoord::new(0, 0, 0);
    for (left, right) in [(-1, 1), (-1, 0)] {
        let before = [resident(left, true), resident(right, false)];
        let after = [resident(left, false), resident(right, true)];
        assert_eq!(
            resident_attention(&before, &after, player, player),
            Some("A nearby resident is visibly defensive.")
        );
    }
}

#[test]
fn stationary_defender_cannot_be_reused_to_explain_a_new_adjacent_defender() {
    let player = VoxelCoord::new(0, 0, 0);
    let before = [resident(3, true)];
    let after = [resident(3, false), resident(4, true)];
    assert_eq!(
        resident_attention(&before, &after, player, player),
        Some("A nearby resident is visibly defensive.")
    );
}

#[test]
fn exact_resident_matches_take_priority_independently_of_observation_order() {
    let player = VoxelCoord::new(0, 0, 0);
    let before = [resident(-1, true), resident(1, true)];
    for after in [
        [resident(0, true), resident(-1, true)],
        [resident(-1, true), resident(0, true)],
    ] {
        assert_eq!(resident_attention(&before, &after, player, player), None);
    }
}

#[test]
fn ambiguous_patrol_steps_can_reassign_a_match_without_a_false_warning() {
    let player = VoxelCoord::new(10, 0, 0);
    for before in [
        [resident(0, true), resident(2, true)],
        [resident(2, true), resident(0, true)],
    ] {
        for after in [
            [resident(1, true), resident(-1, true)],
            [resident(-1, true), resident(1, true)],
        ] {
            assert_eq!(resident_attention(&before, &after, player, player), None);
        }
    }
}

#[test]
fn co_located_observations_match_unchanged_posture_before_other_postures() {
    let player = VoxelCoord::new(0, 0, 0);
    let before = [resident(0, false), resident(0, true)];
    let after = [resident(0, true), resident(0, false)];
    assert_eq!(resident_attention(&before, &after, player, player), None);
    let after = [resident(0, true), resident(0, true)];
    assert_eq!(
        resident_attention(&before, &after, player, player),
        Some("A nearby resident is visibly defensive.")
    );
}

#[test]
fn ordinary_one_cell_patrol_does_not_interrupt_but_a_second_resident_does() {
    let player = VoxelCoord::new(0, 0, 0);
    for defending in [false, true] {
        assert_eq!(
            resident_attention(
                &[resident(-1, defending)],
                &[resident(0, defending)],
                player,
                player,
            ),
            None
        );
    }
    assert_eq!(
        resident_attention(
            &[resident(0, false)],
            &[resident(0, false), resident(0, false)],
            player,
            player,
        ),
        Some("A resident is now visible near your immediate position.")
    );
}

#[test]
fn daylight_watch_tolerates_passive_footprints_but_not_a_new_close_resident() {
    let mut session = super::super::super::Session::new(1170684742).unwrap();
    session.command("s 20").unwrap();
    session.command("wait 10").unwrap();
    let player = session.player_position().unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    assert_eq!(
        super::local_resident_sightings(&session.registries, &session.state),
        initial.kobolds,
        "a daylight watch and ordinary observation must share actual resident sightlines"
    );
    assert!(
        !initial.kobolds.is_empty(),
        "the seeded clearing must contain a visible resident"
    );

    // Watches and scheduled work ignore passive patrol traces, scents, and weather.
    let mut passive = initial.clone();
    passive.footfalls.clear();
    passive.tracks.clear();
    passive.scents.clear();
    assert!(initial.changed(&passive).is_some());
    assert_eq!(initial.watch_attention(&passive, player), None);
    assert_eq!(initial.work_attention(&passive, player, None), None);
    assert_eq!(initial.production_attention(&passive, player), None);
    passive.weather = None;
    assert_eq!(initial.watch_attention(&passive, player), None);
    assert_eq!(initial.work_attention(&passive, player, None), None);
    assert_eq!(
        initial.production_attention(&passive, player),
        Some("The wind or weather has shifted.")
    );

    // A newly close resident is still a real reason to stop watching.
    let mut unseen = initial.clone();
    unseen.kobolds.clear();
    let resident_position = initial.kobolds[0].position();
    assert_eq!(
        unseen.watch_attention(&initial, resident_position),
        Some("A resident is now visible near your immediate position.")
    );
    assert_eq!(
        super::resident_watch_attention(
            &[],
            &initial.kobolds,
            resident_position,
            resident_position,
        ),
        unseen.watch_attention(&initial, resident_position),
        "daylight watches must use the same attention policy without surveying unrelated cues"
    );
    assert_eq!(
        unseen.work_attention(&initial, resident_position, None),
        Some("A resident is now visible near your immediate position.")
    );
    assert_eq!(
        unseen.production_attention(&initial, resident_position),
        Some("A resident is now visible near your immediate position.")
    );
}

#[test]
fn watch_attention_counts_same_role_residents_instead_of_treating_roles_as_identities() {
    let mut session = super::super::super::Session::new(1170684742).unwrap();
    session.command("s 20").unwrap();
    session.command("wait 10").unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    let resident = *initial
        .kobolds
        .iter()
        .find(|resident| !resident.is_defending())
        .expect("the seeded clearing contains a non-defending visible resident");
    let position = resident.position();
    let mut before = initial.clone();
    before.kobolds = vec![resident];
    let mut after = before.clone();
    // These are two observation entries of the same caste. Their shared role
    // cannot stand in for a unique resident when evaluating a changed count.
    after.kobolds.push(resident);
    assert_eq!(
        before.watch_attention(&after, position),
        Some("A resident is now visible near your immediate position.")
    );
    assert_eq!(
        before.work_attention(&after, position, None),
        Some("A resident is now visible near your immediate position.")
    );
    assert_eq!(after.watch_attention(&after, position), None);
}

#[test]
fn rolling_resident_watch_notices_a_close_approach_after_a_departure() {
    let mut session = super::super::super::Session::new(1170684742).unwrap();
    session.command("s 20").unwrap();
    session.command("wait 10").unwrap();
    let resident = super::local_resident_sightings(&session.registries, &session.state)
        .into_iter()
        .find(|resident| !resident.is_defending())
        .expect("the seeded clearing contains a non-defending visible resident");
    let position = resident.position();
    let mut watch = super::ResidentWatch {
        position,
        residents: vec![resident],
    };
    assert_eq!(
        watch.observe(super::ResidentWatch {
            position,
            residents: Vec::new(),
        }),
        None
    );
    assert_eq!(
        watch.observe(super::ResidentWatch {
            position,
            residents: vec![resident],
        }),
        Some("A resident is now visible near your immediate position.")
    );
}

#[test]
fn watch_attention_includes_residents_on_an_adjacent_vertical_ledge() {
    let mut session = super::super::super::Session::new(1170684742).unwrap();
    session.command("s 20").unwrap();
    session.command("wait 10").unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    let resident = *initial
        .kobolds
        .iter()
        .find(|resident| !resident.is_defending())
        .expect("the seeded clearing contains a non-defending visible resident");
    let mut unseen = initial.clone();
    unseen.kobolds.clear();
    let position = resident.position();
    let above = deep_hearth::spatial::VoxelCoord::new(position.x(), position.y() + 1, position.z());
    let below = deep_hearth::spatial::VoxelCoord::new(position.x(), position.y() - 1, position.z());
    let two_above =
        deep_hearth::spatial::VoxelCoord::new(position.x(), position.y() + 2, position.z());
    for player in [above, below] {
        assert_eq!(
            unseen.watch_attention(&initial, player),
            Some("A resident is now visible near your immediate position.")
        );
    }
    assert_eq!(unseen.watch_attention(&initial, two_above), None);
}

#[test]
fn work_wait_still_notices_changes_to_physical_food_and_water() {
    let mut session = super::super::super::Session::new(24318).unwrap();
    session.command("e 20").unwrap();
    session.command("wait 10").unwrap();
    let player = session.player_position().unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    assert!(!initial.resources.is_empty());
    let mut changed = initial.clone();
    changed.resources.clear();
    assert_eq!(
        initial.work_attention(&changed, player, None),
        Some("Nearby loose resources have changed.")
    );
    changed = initial.clone();
    changed.water.clear();
    assert!(!initial.water.is_empty());
    assert_eq!(initial.work_attention(&changed, player, None), None);
    assert_eq!(
        initial.changed(&changed),
        Some("Nearby water sightings have changed.")
    );
    assert_eq!(
        changed.work_attention(&initial, player, None),
        Some("New nearby water is visible.")
    );

    // Follow the real opening branch to a drinkable source.
    for command in ["s 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let player = session.player_position().unwrap();
    let at_water = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    assert!(!at_water.local_water.is_empty());
    let catalog = super::super::drink_options(&session.registries, &session.state);
    assert!(super::super::look(&session.registries, &session.state, None).contains(&catalog));
    let mut lost_supply = at_water.clone();
    lost_supply.local_water.clear();
    assert_eq!(
        at_water.work_attention(&lost_supply, player, None),
        Some("Drinkable water at your position has changed.")
    );
}

#[test]
fn completed_batch_exempts_only_its_own_surface_resource_from_attention() {
    let mut session = super::super::super::Session::new(24318).unwrap();
    session.command("e 20").unwrap();
    session.command("wait 10").unwrap();
    let player = session.player_position().unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    let source =
        deep_hearth::surface::player_surface_gathering_options(&session.registries, &session.state)
            .unwrap()[0]
            .resource();
    assert!(
        initial
            .resources
            .iter()
            .any(|resource| resource.resource() == source)
    );
    assert!(initial.resources.len() > 1);
    // Combine actual observations to isolate what the receipt exemption may
    // suppress. It excuses the depleted source, not another local parcel,
    // a new close resident, or newly available drinking water.
    let mut completed = initial.clone();
    completed
        .resources
        .retain(|resource| resource.resource() != source);
    assert_eq!(
        initial.work_attention(&completed, player, Some(source)),
        None,
    );
    assert_eq!(
        initial.work_attention(&completed, player, None),
        Some("Nearby loose resources have changed."),
    );
    let mut other_resource = completed.clone();
    let _ = other_resource.resources.pop().unwrap();
    assert_eq!(
        initial.work_attention(&other_resource, player, Some(source)),
        Some("Nearby loose resources have changed."),
    );

    session.command("s 20").unwrap();
    session.command("wait 10").unwrap();
    let at_water = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    assert!(!at_water.local_water.is_empty());
    let mut water_changed = completed.clone();
    water_changed.local_water = at_water.local_water;
    assert_eq!(
        initial.work_attention(&water_changed, player, Some(source)),
        Some("Drinkable water at your position has changed."),
    );

    let mut resident_session = super::super::super::Session::new(1170684742).unwrap();
    resident_session.command("s 20").unwrap();
    resident_session.command("wait 10").unwrap();
    let resident =
        super::local_resident_sightings(&resident_session.registries, &resident_session.state)
            .into_iter()
            .find(|resident| !resident.is_defending())
            .unwrap();
    let mut before = initial;
    before.kobolds.clear();
    completed.kobolds = vec![resident];
    assert_eq!(
        before.work_attention(&completed, resident.position(), Some(source)),
        Some("A resident is now visible near your immediate position."),
    );
}

#[test]
fn observable_changes_are_named_and_weather_is_not_a_work_interruption() {
    let session = super::super::super::Session::new(24318).unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    assert!(initial.weather.is_some());
    assert!(!initial.scents.is_empty());
    let weather_shift = super::LocalCues {
        weather: None,
        ..initial.clone()
    };
    assert_eq!(
        initial.changed(&weather_shift),
        Some("The wind or weather has shifted."),
    );
    let scent_shift = super::LocalCues {
        scents: Vec::new(),
        ..initial.clone()
    };
    assert_eq!(
        initial.changed(&scent_shift),
        Some("Scents in the area have shifted."),
    );
    assert_eq!(initial.changed(&initial), None);
}

#[test]
fn temperature_only_weather_front_is_observable_even_when_wind_is_unchanged() {
    use deep_hearth::core::quantity::Temperature;

    let session = super::super::super::Session::new(24318).unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    let old_weather = initial.weather.expect("generated world has local weather");
    let mut colder = initial.clone();
    colder.weather = Some(super::LocalWeatherCue {
        ambient_temperature: Temperature::from_millikelvin(
            old_weather.ambient_temperature.millikelvin() - 1_000,
        ),
        ..old_weather
    });
    assert_ne!(colder.weather, initial.weather);
    assert_eq!(
        initial.changed(&colder),
        Some("The wind or weather has shifted."),
        "a changed ambient temperature affects cold exposure and must be visible to the player"
    );
}

#[test]
fn scoped_cues_preserve_every_observation_used_by_each_wait_policy() {
    use super::{CueScope, local_cues};
    for seed in [24318, 1170684742] {
        let mut session = super::super::super::Session::new(seed).unwrap();
        let mut before: Option<[super::LocalCues; 4]> = None;
        for command in ["look", "e 20", "wait 10", "s 20", "wait 10"] {
            session.command(command).unwrap();
            let capture = |scope| local_cues(&session.registries, &session.state, scope);
            let full = capture(CueScope::Ordinary);
            let work = capture(CueScope::Work);
            let production = capture(CueScope::Production);
            let residents = capture(CueScope::Residents);
            for scoped in [&work, &production, &residents] {
                assert_eq!(scoped.kobolds, full.kobolds);
                assert!(scoped.footfalls.is_empty());
                assert!(scoped.tracks.is_empty());
                assert!(scoped.scents.is_empty());
            }
            for scoped in [&work, &production] {
                assert_eq!(scoped.resources, full.resources);
                assert_eq!(scoped.water, full.water);
                assert_eq!(scoped.local_water, full.local_water);
            }
            assert_eq!(production.weather, full.weather);
            assert!(work.weather.is_none());
            assert!(residents.weather.is_none());
            assert!(residents.resources.is_empty());
            assert!(residents.water.is_empty());
            assert!(residents.local_water.is_empty());
            let player = session.player_position().unwrap();
            if let Some([old_full, old_work, old_production, old_residents]) = before.take() {
                assert_eq!(
                    old_full.work_attention(&full, player, None),
                    old_work.work_attention(&work, player, None)
                );
                assert_eq!(
                    old_full.production_attention(&full, player),
                    old_production.production_attention(&production, player)
                );
                assert_eq!(
                    old_full.watch_attention(&full, player),
                    old_residents.watch_attention(&residents, player)
                );
            }
            before = Some([full, work, production, residents]);
        }
    }
}

#[test]
fn precipitation_only_front_is_visible_without_interrupting_ordinary_work() {
    use deep_hearth::world::Precipitation;
    let session = super::super::super::Session::new(24318).unwrap();
    let initial = super::local_cues(
        &session.registries,
        &session.state,
        super::CueScope::Ordinary,
    );
    let old = initial.weather.unwrap();
    let mut next = initial.clone();
    next.weather = Some(super::LocalWeatherCue {
        precipitation: if old.precipitation == Precipitation::Dry {
            Precipitation::Rain
        } else {
            Precipitation::Dry
        },
        ..old
    });
    assert_eq!(
        initial.changed(&next),
        Some("The wind or weather has shifted.")
    );
    assert_eq!(
        initial.work_attention(
            &next,
            session.state.logistics().player().unwrap().position(),
            None
        ),
        None
    );
}
