//! Local campfire construction and finite fuel charging through the energy owner.

use std::fmt::Write as _;

use super::{Session, quantity, storage, view};
use deep_hearth::content::{ENERGY_STONE_LINED_HEARTH, ENERGY_STONE_RING_CAMPFIRE};
use deep_hearth::core::quantity::{Energy, Mass};
use deep_hearth::energy::{
    CombustionError, EnergyStoreAssemblyError, EnergyStoreDefinition, EnergyStoreId,
    ValidatedCombustion, validate_assemble_energy_store, validate_combust_stack_fuel,
    validate_combust_stack_fuel_fitting, validate_combust_stack_fuel_mass,
    validate_upgrade_energy_store,
};
use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::logistics::{
    PlayerInventoryProjection, PlayerStockpileProjection, project_player_inventory,
};
use deep_hearth::{AppState, Registries};

pub fn energy_label(stored: deep_hearth::core::quantity::Energy) -> String {
    let nanojoules = stored.nanojoules();
    const NANOJOULES_PER_MEGAJOULE: u128 = 1_000_000_000_000_000;
    let fraction = format!("{:015}", nanojoules % NANOJOULES_PER_MEGAJOULE);
    let precision = fraction.trim_end_matches('0').len().max(3);
    format!(
        "{}.{} MJ",
        nanojoules / NANOJOULES_PER_MEGAJOULE,
        &fraction[..precision],
    )
}

pub(super) fn burn_runway_label(
    registries: &Registries,
    definition: deep_hearth::energy::EnergyStoreDefinitionId,
    stored: deep_hearth::core::quantity::Energy,
) -> String {
    match deep_hearth::energy::passive_dissipation_ticks_until_empty(registries, definition, stored)
    {
        Ok(Some(ticks)) if ticks.value() == 0 => "extinguished".to_owned(),
        Ok(Some(ticks)) => format!(
            "passive burn remaining ~{}",
            view::runway_label(Some(ticks.value()))
        ),
        _ => "burn duration not projected".to_owned(),
    }
}

fn campfires(state: &AppState, registries: &Registries) -> Vec<EnergyStoreId> {
    state
        .available_local_energy_stores()
        .filter(|store| {
            registries
                .energy()
                .get_store(store.definition())
                .is_some_and(|definition| definition.is_campfire())
        })
        .map(|store| store.id())
        .collect()
}

fn projected_burn_label(
    registries: &Registries,
    state: &AppState,
    id: EnergyStoreId,
    charge: &ValidatedCombustion,
) -> String {
    let Some(store) = state.energy().get_store(id) else {
        return "burn duration not projected".to_owned();
    };
    let Some(stored) = store.stored().checked_add(charge.released_energy()) else {
        return "burn duration not projected".to_owned();
    };
    burn_runway_label(registries, store.definition(), stored)
}

pub(super) fn assembly_blocker(registries: &Registries, error: EnergyStoreAssemblyError) -> String {
    match error {
        EnergyStoreAssemblyError::PlayerBusy => super::errors::BUSY_WORK_GUIDANCE.to_owned(),
        EnergyStoreAssemblyError::PreparedStrikeActive => {
            "Cancel the prepared strike with 'cancel' before assembling energy storage.".to_owned()
        }
        EnergyStoreAssemblyError::PlayerAirborne => {
            "Stand on fixed footing before assembling energy storage; use 'wait 10' to settle if moving.".to_owned()
        }
        EnergyStoreAssemblyError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => view::missing_construction_material(registries, commodity, available, required),
        EnergyStoreAssemblyError::AssemblyMaterialTooHot {
            commodity,
            temperature,
            maximum,
        } => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "hand assembly",
        ),
        other => other.to_string(),
    }
}

pub(super) fn fuel_blocker(registries: &Registries, error: CombustionError) -> String {
    match error {
        CombustionError::InsufficientThermalCapacity {
            stored,
            released,
            capacity,
            ..
        } => format!(
            "fire has {} stored / {} capacity; this charge adds {}. Specify a smaller charge in grams or let it burn down before adding fuel",
            energy_label(stored),
            energy_label(capacity),
            energy_label(released),
        ),
        CombustionError::InsufficientFuel {
            available,
            required,
            ..
        } => format!(
            "selected fuel stack has {} g; one charge needs {} g",
            view::grams(available),
            view::grams(required),
        ),
        CombustionError::ChargeMassExceedsMaximum { requested, maximum } => format!(
            "requested {} g exceeds the maximum charge of {} g",
            view::grams(requested),
            view::grams(maximum)
        ),
        CombustionError::FractionalChargeTooSmall { available } if available.is_zero() => {
            "fuel charge must be greater than zero grams".to_owned()
        }
        CombustionError::UnsupportedFuel { fuel, .. } => format!(
            "selected {} is not accepted fuel for this store; use 'fire' to see eligible local and carried stacks for campfires, or 'thermal' for other stores",
            view::name(registries, fuel)
        ),
        CombustionError::NoCombustionProfile { .. } => {
            "selected store does not burn solid fuel; inspect 'thermal' for its role and select a fueled store".to_owned()
        }
        CombustionError::PlayerBusy => {
            "finish active work with 'wait finish' before tending fuel".to_owned()
        }
        CombustionError::ImpureFuel { fuel } => format!(
            "selected {} stack contains impurities; this fire needs pure fuel",
            registries
                .materials()
                .commodity_name(fuel)
                .unwrap_or("unidentified material"),
        ),
        CombustionError::FuelTooHot {
            fuel,
            temperature,
            maximum,
        } => view::unsafe_handling_material(registries, fuel, temperature, maximum, "hand fueling"),
        other => other.to_string(),
    }
}

/// Both fire and workshop discovery use the same exact-stack combustion admission.
pub(super) fn append_fuel_choices(
    registries: &Registries,
    state: &AppState,
    id: EnergyStoreId,
    definition: &EnergyStoreDefinition,
    source: (&PlayerStockpileProjection, Option<usize>),
    command_prefix: &str,
    output: &mut String,
) {
    let (carried, container) = source;
    for profile in definition.combustion_profiles() {
        let material = registries
            .materials()
            .commodity_name(profile.fuel())
            .unwrap_or("unidentified material");
        let _ = writeln!(
            output,
            "     Fuel: up to {} g {material} per charge",
            view::grams(profile.fuel_mass()),
        );
        let mut matching = false;
        for (index, stack) in carried
            .stacks()
            .iter()
            .enumerate()
            .filter(|(_, stack)| stack.commodity() == profile.fuel())
        {
            matching = true;
            let stack_index = match container {
                Some(c) => format!("{c}:{}", index + 1),
                None => (index + 1).to_string(),
            };
            let choice = match validate_combust_stack_fuel_fitting(
                registries,
                state,
                id,
                carried.stockpile(),
                stack,
            ) {
                Ok(charge) => {
                    let mut choice =
                        if charge.consumed_mass() < stack.mass().min(profile.fuel_mass()) {
                            format!(
                                "{command_prefix} {stack_index} {} (capacity-limited top-up, {})",
                                view::grams(charge.consumed_mass()),
                                energy_label(charge.released_energy()),
                            )
                        } else {
                            format!(
                                "{command_prefix} {stack_index} ({} g, {})",
                                view::grams(charge.consumed_mass()),
                                energy_label(charge.released_energy()),
                            )
                        };
                    if definition.is_local_warmth_source() {
                        let _ = write!(
                            choice,
                            " | after charge: {}",
                            projected_burn_label(registries, state, id, &charge)
                        );
                    }
                    choice
                }
                Err(error) => format!(
                    "stack {stack_index} blocked: {}",
                    fuel_blocker(registries, error),
                ),
            };
            let _ = writeln!(
                output,
                "       {choice} | {} C",
                view::celsius(stack.temperature())
            );
        }
        if !matching {
            if let Some(c) = container {
                let _ = writeln!(output, "       no matching stack in container {c}");
            } else {
                output.push_str("       no matching carried stack\n");
            }
        }
    }
}

fn append_hearth_construction(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    output: &mut String,
) {
    let definition = registries
        .energy()
        .get_store(ENERGY_STONE_LINED_HEARTH)
        .expect("authored hearth");
    let _ = writeln!(
        output,
        "Overnight hearth (build-fire hearth): {} | {} at full charge",
        validate_assemble_energy_store(
            registries,
            state,
            definition.id(),
            inventory.carried().stockpile()
        )
        .map_or_else(|e| assembly_blocker(registries, e), |_| "ready".to_owned()),
        burn_runway_label(registries, definition.id(), definition.capacity())
    );
    for input in definition
        .assembly_profile()
        .expect("hearth assembly")
        .inputs()
    {
        super::infrastructure::append_requirement(
            registries,
            input.commodity(),
            input.mass(),
            output,
        );
    }
    for (index, pile) in inventory.local_containers().iter().enumerate() {
        if validate_assemble_energy_store(registries, state, definition.id(), pile.stockpile())
            .is_ok()
        {
            let _ = writeln!(output, "  build-fire hearth from {} | ready", index + 1);
        }
    }
}

fn append_hearth_upgrade(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    (index, id): (usize, EnergyStoreId),
    output: &mut String,
) {
    if state
        .energy()
        .get_store(id)
        .expect("local fire")
        .definition()
        != ENERGY_STONE_RING_CAMPFIRE
    {
        return;
    }
    let readiness = |source| {
        validate_upgrade_energy_store(registries, state, id, ENERGY_STONE_LINED_HEARTH, source)
    };
    let _ = writeln!(
        output,
        "     upgrade-fire {index}: stone-lined overnight hearth | {}",
        readiness(inventory.carried().stockpile()).map_or_else(
            |error| super::power::upgrade_blocker(registries, state, error),
            |_| "ready".to_owned()
        )
    );
    let target = registries
        .energy()
        .get_store(ENERGY_STONE_LINED_HEARTH)
        .expect("authored hearth");
    for input in target
        .upgrade_profile()
        .expect("hearth upgrade")
        .additions()
        .inputs()
    {
        super::infrastructure::append_requirement(
            registries,
            input.commodity(),
            input.mass(),
            output,
        );
    }
    for (i, pile) in inventory.local_containers().iter().enumerate() {
        if readiness(pile.stockpile()).is_ok() {
            let _ = writeln!(output, "     upgrade-fire {index} from {} | ready", i + 1);
        }
    }
}

pub fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let source = inventory.carried().stockpile();
    let definition = registries
        .energy()
        .get_store(ENERGY_STONE_RING_CAMPFIRE)
        .ok_or("built-in campfire has no definition")?;
    let mut output = String::new();
    let placement =
        validate_assemble_energy_store(registries, state, ENERGY_STONE_RING_CAMPFIRE, source);
    let missing_material = match &placement {
        Err(EnergyStoreAssemblyError::InsufficientMaterial { commodity, .. }) => Some(*commodity),
        _ => None,
    };
    let mut ready = placement.is_ok();
    let _ = writeln!(
        output,
        "Campfire construction (build-fire): {}",
        match placement {
            Ok(_) => "ready".to_owned(),
            Err(error) => format!("blocked: {}", assembly_blocker(registries, error)),
        },
    );
    for (index, pile) in inventory.local_containers().iter().enumerate() {
        if validate_assemble_energy_store(
            registries,
            state,
            ENERGY_STONE_RING_CAMPFIRE,
            pile.stockpile(),
        )
        .is_ok()
        {
            ready = true;
            let _ = writeln!(output, "  build-fire from {} | ready", index + 1);
        }
    }
    for input in definition
        .assembly_profile()
        .ok_or("campfire has no physical assembly")?
        .inputs()
    {
        let material = registries
            .materials()
            .commodity_name(input.commodity())
            .unwrap_or("unidentified material");
        let _ = writeln!(
            output,
            "  Requires {} g {material}",
            view::grams(input.mass()),
        );
    }
    append_hearth_construction(registries, state, &inventory, &mut output);
    output.push_str("Local fires (feed-fire FIRE STACK|C:STACK [grams|fill]):\n");
    let mut count = 0;
    for id in campfires(state, registries) {
        count += 1;
        let record = state
            .energy()
            .get_store(id)
            .ok_or("local fire disappeared")?;
        let definition = registries
            .energy()
            .get_store(record.definition())
            .ok_or("local fire has no authored definition")?;
        let _ = writeln!(
            output,
            "  {count}. {} | {} stored / {} capacity | {} | stable store ID {}",
            definition.name(),
            energy_label(record.stored()),
            energy_label(definition.capacity()),
            burn_runway_label(registries, record.definition(), record.stored()),
            id.value(),
        );
        append_hearth_upgrade(registries, state, &inventory, (count, id), &mut output);
        append_fuel_choices(
            registries,
            state,
            id,
            definition,
            (inventory.carried(), None),
            &format!("feed-fire {count}"),
            &mut output,
        );
        for (index, pile) in inventory.local_containers().iter().enumerate() {
            append_fuel_choices(
                registries,
                state,
                id,
                definition,
                (pile, Some(index + 1)),
                &format!("feed-fire {count}"),
                &mut output,
            );
        }
    }
    if count > 0 {
        output.push_str("Cooking: assemble the covered stone cooking slab (gear find cooking slab), designate ground, then use 'thermal find cook'. The same fire supplies 250 W for food, not pottery or metalworking.\n");
        output.push_str("Use 'plan-feed-fire FIRE STACK|C:STACK [grams]' to preview a fuel charge without burning it. Forecasts assume no further fuel or energy transfers; they do not guarantee comfort.\n");
        output.push_str("Use 'feed-fire FIRE STACK|C:STACK fill' to add successive capacity-fitting charges from one selected stack without waiting (up to 32 charges).\n");
        output.push_str("Use 'tend-fire FIRE STACK|C:STACK MINUTES' for an awake, stationary fire watch (1-60 minutes); it adds ordinary charges at or below one-quarter capacity and stops for interruptions or insufficient fuel.\n");
        output.push_str("Use 'recover-energy' to inspect recovery readiness and 'wait empty ID' to watch passive emptying; use stable store IDs, not fire row numbers.\n");
    }
    if count == 0 {
        output.push_str("  (none at your current location)\n");
        view::campfire_sight_report(registries, state, &mut output);
        if !ready && let Some(commodity) = missing_material {
            view::matching_surface_sight_report(
                registries,
                state,
                |candidate| candidate == commodity,
                "Visible campfire construction material",
                &mut output,
            );
            let material = view::name(registries, commodity);
            let _ = writeln!(
                output,
                "Stand at a visible {material} source and inspect 'gather', or search with 'trek DIRECTION CELLS [rugged] find {material}'."
            );
        }
        output.push_str("  Once built, the campfire accepts these fuel charges (actual admission depends on the stack and remaining capacity):\n");
        for profile in definition.combustion_profiles() {
            let material = view::name(registries, profile.fuel());
            let _ = writeln!(
                output,
                "     Fuel: up to {} g {material} per charge",
                view::grams(profile.fuel_mass()),
            );
        }
    }
    let missing_fuel = !storage::stacks(&inventory).any(|(_, stack)| {
        definition
            .combustion_profile_for(stack.commodity())
            .is_some()
    });
    if missing_fuel {
        view::campfire_fuel_sight_report(registries, state, definition, &mut output);
    }
    if count == 0 || missing_fuel {
        output.push_str(view::KNOWN_DESTINATION_GUIDANCE);
    }
    Ok(output)
}

pub fn build(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let (definition, args) = if let Some(args) = args.strip_prefix(&["hearth"]) {
        (ENERGY_STONE_LINED_HEARTH, args)
    } else {
        (ENERGY_STONE_RING_CAMPFIRE, args)
    };
    let source = match args {
        [] => "pack",
        ["from", source] => *source,
        _ => return Err("usage: build-fire [hearth] [from CONTAINER]".to_owned()),
    };
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = storage::destination(&inventory, source)?;
    let id = validate_assemble_energy_store(registries, state, definition, source)
        .map_err(|error| {
            let missing_material =
                matches!(error, EnergyStoreAssemblyError::InsufficientMaterial { .. });
            let mut message = assembly_blocker(registries, error);
            if missing_material {
                message.push_str(
                    ". Inspect 'fire' for local construction choices and visible material sources.",
                );
            }
            message
        })?
        .commit(state)
        .map_err(|error| error.to_string())?;
    let local_number = campfires(state, registries)
        .iter()
        .position(|&fire| fire == id)
        .map(|index| format!(" (local fire {})", index + 1))
        .unwrap_or_default();
    let name = registries
        .energy()
        .get_store(definition)
        .expect("authored fire")
        .name();
    Ok(format!(
        "Built a {name}{local_number}. Stable store ID {} for 'recover-energy' or 'wait empty'; use the listed 'feed-fire' choices below to charge it.\n",
        id.value()
    ))
}

pub(super) fn upgrade(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let (index, source) = match args {
        [index] => (*index, "pack"),
        [index, "from", source] => (*index, *source),
        _ => return Err("usage: upgrade-fire FIRE [from CONTAINER]".to_owned()),
    };
    let local = campfires(state, registries);
    let id = local[super::command::parse_index(index, local.len())? - 1];
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = storage::destination(&inventory, source)?;
    validate_upgrade_energy_store(registries, state, id, ENERGY_STONE_LINED_HEARTH, source)
        .map_err(|error| super::power::upgrade_blocker(registries, state, error))?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Upgraded fire #{} to stone-lined overnight hearth.\n",
        id.value()
    ))
}

pub fn fuel(
    registries: &Registries,
    state: &mut AppState,
    fire_index: usize,
    stack_index: &str,
    grams: Option<&str>,
    preview: bool,
) -> Result<String, String> {
    let store = *campfires(state, registries)
        .get(fire_index.checked_sub(1).ok_or("fire indices start at 1")?)
        .ok_or("no local campfire at that index; use 'fire' for current local fire numbers")?;
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let stack = storage::stack(&inventory, stack_index)?;
    let commodity = stack.commodity();
    let material = registries
        .materials()
        .commodity_name(commodity)
        .unwrap_or("unidentified material")
        .to_owned();
    let charge = validate_fuel_charge(registries, state, store, stack, grams)?;
    let mass = view::grams(charge.consumed_mass());
    if preview {
        return Ok(format!(
            "Would burn {mass} g {material}, releasing {} | after charge: {}. No fuel consumed. Forecast assumes no further fuel or energy transfers; comfort is not guaranteed.\n",
            energy_label(charge.released_energy()),
            projected_burn_label(registries, state, store, &charge),
        ));
    }
    charge.commit(state).map_err(|error| error.to_string())?;
    let energy = state
        .energy()
        .get_store(store)
        .ok_or("campfire disappeared after fueling")?
        .stored();
    let report = format!(
        "Burned {mass} g {material} in the campfire; thermal store now has {}.\n",
        energy_label(energy),
    );
    Ok(report + &catalog(registries, state)?)
}

pub(super) fn validate_fuel_charge(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    stack: &MaterialStackProjection,
    grams: Option<&str>,
) -> Result<ValidatedCombustion, String> {
    let charge = match grams {
        Some(grams) => validate_combust_stack_fuel_mass(
            registries,
            state,
            store,
            stack.stockpile(),
            stack,
            quantity::parse_decimal_grams(grams, "fuel charge")?,
        ),
        None => validate_combust_stack_fuel(registries, state, store, stack.stockpile(), stack),
    };
    charge.map_err(|error| fuel_blocker(registries, error))
}

/// Explicit local charging, not autonomous combustion. The chosen physical
/// stack and fire ID survive row changes, and each charge uses owner admission.
struct FuelSequence {
    store: EnergyStoreId,
    fuel: Option<MaterialStackProjection>,
    burned: Mass,
    charges: usize,
}

impl FuelSequence {
    fn stored(&self, session: &Session) -> Result<Energy, String> {
        session
            .state
            .available_local_energy_stores()
            .find(|record| record.id() == self.store)
            .map(|record| record.stored())
            .ok_or_else(|| "selected fuel store is no longer local".to_owned())
    }

    fn charge(&mut self, session: &mut Session, output: &mut String) -> Result<(), String> {
        let original = self.fuel.as_ref().ok_or("selected fuel is exhausted")?;
        let stack = original
            .refreshed(&session.registries, &session.state)
            .map_err(|e| format!("selected fuel changed: {e}"))?;
        let charge = validate_combust_stack_fuel_fitting(
            &session.registries,
            &session.state,
            self.store,
            stack.stockpile(),
            &stack,
        )
        .map_err(|e| fuel_blocker(&session.registries, e))?;
        let mass = charge.consumed_mass();
        let next_mass = self.burned.checked_add(mass).ok_or("fuel total overflow")?;
        charge
            .commit(&mut session.state)
            .map_err(|e| e.to_string())?;
        self.burned = next_mass;
        self.charges += 1;
        let _ = writeln!(
            output,
            "Burned {} g in the selected store; now holds {}.",
            view::grams(mass),
            energy_label(self.stored(session)?)
        );
        self.fuel = stack
            .remainder_after_consumption(&session.registries, &session.state, mass)
            .map_err(|e| format!("selected fuel changed after charging: {e}"))?;
        Ok(())
    }

    fn run(
        &mut self,
        session: &mut Session,
        duration: u64,
        reserve: Energy,
        output: &mut String,
    ) -> Result<(), String> {
        use super::stepping::{TimedStop, TimedWaitMode};
        use deep_hearth::simulation::PlayerDirectControlInput;

        let start = session.state.control_tick().value();
        loop {
            let elapsed = session.state.control_tick().value() - start;
            if elapsed >= duration {
                return Ok(());
            }
            if self.stored(session)? <= reserve {
                if self.charges >= 32 {
                    return Err("32-charge attention limit reached".to_owned());
                }
                self.charge(session, output)?;
                continue;
            }
            let report = session.advance_many_with_report(
                PlayerDirectControlInput::NEUTRAL,
                duration - elapsed,
                false,
                TimedWaitMode::EnergyAtMost(self.store, reserve),
            )?;
            output.push_str(&report.output);
            if report.stop == TimedStop::Interrupted {
                return Err(
                    "local watch interrupted; reassess surroundings and survival".to_owned(),
                );
            }
        }
    }
}

/// Fill through ordinary charge admission; never substitute a different cohort.
pub(super) fn fill(session: &mut Session, args: &[&str]) -> Result<String, String> {
    let [fire, fuel, "fill"] = args else {
        return Err("usage: feed-fire FIRE STACK|C:STACK fill".to_owned());
    };
    let fires = campfires(&session.state, &session.registries);
    let store = fires[super::command::parse_index(fire, fires.len())? - 1];
    let output = fill_store(session, store, fuel, "Fire", "fire")?;
    Ok(output + &catalog(&session.registries, &session.state)?)
}

pub(super) fn fill_store(
    session: &mut Session,
    store: EnergyStoreId,
    fuel: &str,
    label: &str,
    store_label: &str,
) -> Result<String, String> {
    let inventory = project_player_inventory(&session.registries, &session.state)
        .map_err(|error| error.to_string())?;
    let stack = storage::stack(&inventory, fuel)?.clone();
    let record = session
        .state
        .energy()
        .get_store(store)
        .expect("local store");
    let definition = session
        .registries
        .energy()
        .get_store(record.definition())
        .expect("authored store");
    if definition
        .combustion_profile_for(stack.commodity())
        .is_none()
    {
        return Err(
            "selected store does not accept this fuel; inspect the local fuel choices".to_owned(),
        );
    }
    let capacity = definition.capacity();
    let mut sequence = FuelSequence {
        store,
        fuel: Some(stack),
        burned: Mass::ZERO,
        charges: 0,
    };
    let mut output = String::new();
    let reason = loop {
        if sequence.stored(session)? == capacity {
            break format!("{store_label} is full");
        }
        if sequence.charges == 32 {
            break "32-charge limit reached".to_owned();
        }
        if let Err(error) = sequence.charge(session, &mut output) {
            if sequence.charges == 0 {
                return Err(error);
            }
            break error;
        }
    };
    let _ = writeln!(
        output,
        "{label} fill stopped: {reason}; {} g burned in {} charges.",
        view::grams(sequence.burned),
        sequence.charges
    );
    Ok(output)
}

pub(super) fn tend(session: &mut Session, args: &[&str]) -> Result<String, String> {
    let [fire, fuel, minutes] = args else {
        return Err("usage: tend-fire FIRE STACK|C:STACK MINUTES (1-60)".to_owned());
    };
    let duration = minutes
        .parse::<u64>()
        .ok()
        .filter(|n| (1..=60).contains(n))
        .ok_or("fire watch requires 1-60 whole minutes")?
        * 1200;
    let fires = campfires(&session.state, &session.registries);
    let store = fires[super::command::parse_index(fire, fires.len())? - 1];
    let state = &session.state;
    let reg = &session.registries;
    if state.player_work().active().is_some()
        || state.logistics().has_pending_direct_action()
        || !deep_hearth::logistics::player_body_is_grounded(reg, state)
        || state.logistics().player().is_none_or(|player| {
            player.body().horizontal_velocity() != deep_hearth::spatial::HorizontalVelocity::ZERO
                || player.body().vertical_velocity() != deep_hearth::spatial::VerticalVelocity::ZERO
        })
    {
        return Err(
            "finish work, lower prepared weapons and settle on fixed ground before tending fire"
                .to_owned(),
        );
    }
    if view::urgency(reg, state).is_none_or(view::Urgency::requires_provisions_or_warmth) {
        return Err("resolve current survival warnings before tending fire".to_owned());
    }
    let inventory = project_player_inventory(reg, state).map_err(|e| e.to_string())?;
    let stack = storage::stack(&inventory, fuel)?.clone();
    let record = state.energy().get_store(store).expect("local fire");
    let definition = reg
        .energy()
        .get_store(record.definition())
        .expect("authored fire");
    if definition
        .combustion_profile_for(stack.commodity())
        .is_none()
    {
        return Err("selected stack is not fuel for this fire".to_owned());
    }
    if stack.composition().pure_material() != Some(stack.commodity().material())
        || stack.temperature() > deep_hearth::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE
    {
        return Err("selected fuel must be pure and hand-safe".to_owned());
    }
    // Owner admission catches work, weapon preparation, access and other
    // blockers before we advance time. A full fire can legitimately wait.
    match validate_combust_stack_fuel_fitting(reg, state, store, stack.stockpile(), &stack) {
        Ok(_) | Err(CombustionError::InsufficientThermalCapacity { .. }) => {}
        Err(error) => return Err(fuel_blocker(reg, error)),
    }
    let reserve = Energy::from_nanojoules(definition.capacity().nanojoules() / 4);
    let mut watch = FuelSequence {
        store,
        fuel: Some(stack),
        burned: Mass::ZERO,
        charges: 0,
    };
    let mut output = String::new();
    let result = watch.run(session, duration, reserve, &mut output);
    match result {
        Ok(()) => output.push_str("Fire watch reached its time limit.\n"),
        Err(reason) if output.is_empty() => return Err(reason),
        Err(reason) => {
            let _ = writeln!(output, "Fire watch stopped: {reason}.");
        }
    }
    let _ = writeln!(
        output,
        "Fire watch: {} g burned in {} charges.",
        view::grams(watch.burned),
        watch.charges
    );
    Ok(output)
}

#[cfg(test)]
#[path = "fire_tests.rs"]
mod tests;
