//! Exact-local storage menu over material-backed enclosures and maximum-fit transfers.

use super::{Action, CraftRow};
use crate::icons::Icon;
use crate::scene::Scene;
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::{
    MaterialStackProjection, StockpileId, StorageDefinitionId,
    project_player_ambient_solid_cooling, validate_build_storage_enclosure,
    validate_place_player_storage_from, validate_start_storage_enclosure_dismantling,
};
use deep_hearth::logistics::{
    GroundMaterialTransferError, PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY, PlayerQuickMoveError,
    PlayerStockpileProjection, player_open_ground_stockpile, project_player_inventory,
    validate_allocate_player_ground_stockpile, validate_drop_stack_to_ground,
    validate_pickup_stack_from_ground, validate_quick_move_player_stack,
    validate_transfer_cooled_gas, validate_transfer_local_stack,
};

use deep_hearth::surface::{
    PlayerSurfaceGatheringOption, assess_affordable_player_gathering_mass,
    player_surface_gathering_options, validate_drop_player_stack,
    validate_start_player_surface_gathering_option,
};

#[path = "water_menu.rs"]
mod water_menu;

#[derive(Clone)]
pub(super) enum StorageAction {
    Water(water_menu::WaterAction),
    Place(StorageDefinitionId, StockpileId),
    Enclose {
        target: StockpileId,
        definition: StorageDefinitionId,
        source: StockpileId,
    },
    DesignateGround,
    PullTray(StockpileId),
    DropLoose(MaterialStackProjection),
    Gather {
        option: PlayerSurfaceGatheringOption,
        mass: Mass,
    },
    Move {
        stack: MaterialStackProjection,
        destination: StockpileId,
    },
    SealedMove {
        stack: MaterialStackProjection,
        destination: StockpileId,
        mass: Mass,
    },
    Dismantle {
        target: StockpileId,
        recovery: StockpileId,
    },
}

fn grams(mass: Mass) -> String {
    let mg = mass.milligrams();
    if mg % 1000 == 0 {
        format!("{} g", mg / 1000)
    } else {
        format!("{}.{:03} g", mg / 1000, mg % 1000)
    }
}

fn material_name(scene: &Scene, stack: &MaterialStackProjection) -> String {
    scene
        .registries
        .materials()
        .commodity_name(stack.commodity())
        .unwrap_or("material")
        .to_owned()
}

fn move_blocker(error: &PlayerQuickMoveError) -> String {
    match error {
        PlayerQuickMoveError::Transfer(GroundMaterialTransferError::MaterialTooHot {
            temperature,
            maximum,
            ..
        }) => format!(
            "too hot: {:.3} C / max {:.3} C",
            f64::from(temperature.millikelvin()) / 1000.0 - 273.15,
            f64::from(maximum.millikelvin()) / 1000.0 - 273.15,
        ),
        _ => error.to_string(),
    }
}

impl StorageAction {
    pub(super) fn supports_exact_volume(&self) -> bool {
        matches!(self, Self::Water(action) if action.supports_exact_volume())
    }

    pub(super) fn execute_exact_volume(
        &self,
        scene: &mut Scene,
        volume: deep_hearth::core::quantity::Volume,
    ) -> Result<String, String> {
        match self {
            Self::Water(action) => action.execute_exact_volume(scene, volume),
            _ => Err("Select a pour".to_owned()),
        }
    }

    pub(super) fn supports_exact_mass(&self) -> bool {
        matches!(
            self,
            Self::Move { .. } | Self::SealedMove { .. } | Self::Gather { .. } | Self::DropLoose(_)
        )
    }

    pub(super) fn execute_exact_mass(
        &self,
        scene: &mut Scene,
        mass: Mass,
    ) -> Result<String, String> {
        if let Self::DropLoose(stack) = self {
            return drop_loose(scene, stack, mass);
        }
        if let Self::Gather { option, .. } = self {
            return start_gathering(scene, *option, mass);
        }
        if let Self::SealedMove {
            stack, destination, ..
        } = self
        {
            return transfer_sealed(scene, stack, *destination, mass);
        }
        let Self::Move { stack, destination } = self else {
            return Err("Select a storage transfer".to_owned());
        };
        let reg = &scene.registries;
        let state = &mut scene.state;
        let pack = state
            .logistics()
            .player()
            .ok_or("No admitted player")?
            .carried_stockpile();
        let transfer = if stack.stockpile() == pack {
            validate_drop_stack_to_ground(reg, state, *destination, stack, mass)
        } else if *destination == pack {
            validate_pickup_stack_from_ground(reg, state, stack.stockpile(), stack, mass)
        } else {
            validate_transfer_local_stack(reg, state, stack, *destination, mass)
        }
        .map_err(|error| error.to_string())?;
        transfer.commit(state).map_err(|error| error.to_string())?;
        Ok(format!(
            "Moved {} {}",
            grams(mass),
            reg.materials()
                .commodity_name(stack.commodity())
                .unwrap_or("material")
        ))
    }

    pub(super) fn needs_boundary(&self) -> bool {
        matches!(self, Self::Dismantle { .. } | Self::Gather { .. })
            || matches!(self, Self::Water(action) if action.needs_boundary())
    }

    pub(super) fn keeps_menu_open(&self) -> bool {
        !matches!(self, Self::Dismantle { .. } | Self::Gather { .. })
            && !matches!(self, Self::Water(action) if action.needs_boundary())
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Water(action) => action.execute(scene),
            Self::Gather { option, mass } => start_gathering(scene, *option, *mass),
            Self::DropLoose(stack) => drop_loose(scene, stack, stack.mass()),
            Self::PullTray(id) => {
                let plan = deep_hearth::logistics::pull_drag_tray(reg, state, *id)
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "Pulled tray #{} with {}",
                    id.value(),
                    grams(plan.cargo)
                ))
            }
            Self::DesignateGround => {
                if let Some(id) = player_open_ground_stockpile(state) {
                    return Ok(format!("Open ground #{} already available", id.value()));
                }
                let id = validate_allocate_player_ground_stockpile(
                    reg,
                    state,
                    PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY,
                )
                .map_err(|e| e.to_string())?
                .commit(state)
                .map_err(|e| e.to_string())?;
                Ok(format!("Designated open ground #{}", id.value()))
            }
            Self::Place(definition, source) => {
                let id = validate_place_player_storage_from(reg, state, *definition, *source)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Placed container #{}", id.value()))
            }
            Self::Enclose {
                target,
                definition,
                source,
            } => {
                validate_build_storage_enclosure(reg, state, *definition, *target, *source)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Enclosed pile #{}", target.value()))
            }
            Self::Move { stack, destination } => {
                let name = reg
                    .materials()
                    .commodity_name(stack.commodity())
                    .unwrap_or("material");
                let moved = validate_quick_move_player_stack(reg, state, stack, *destination)
                    .map_err(|e| move_blocker(&e))?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Moved {} {name}", grams(moved.mass())))
            }
            Self::SealedMove {
                stack,
                destination,
                mass,
            } => transfer_sealed(scene, stack, *destination, *mass),
            Self::Dismantle { target, recovery } => {
                let _ =
                    validate_start_storage_enclosure_dismantling(reg, state, *target, *recovery)
                        .map_err(|e| e.to_string())?
                        .commit(state)
                        .map_err(|e| e.to_string())?;
                Ok("Started dismantling storage".to_owned())
            }
        }
    }
}

fn transfer_sealed(
    scene: &mut Scene,
    stack: &MaterialStackProjection,
    destination: StockpileId,
    mass: Mass,
) -> Result<String, String> {
    validate_transfer_cooled_gas(&scene.registries, &scene.state, stack, destination, mass)
        .map_err(|error| error.to_string())?
        .commit(&mut scene.state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Transferred {} {} in sealed custody",
        grams(mass),
        material_name(scene, stack)
    ))
}

fn start_gathering(
    scene: &mut Scene,
    option: PlayerSurfaceGatheringOption,
    mass: Mass,
) -> Result<String, String> {
    validate_start_player_surface_gathering_option(&scene.registries, &scene.state, option, mass)
        .map_err(|error| error.to_string())?
        .commit(&mut scene.state)
        .map_err(|error| error.to_string())?;
    let destination = option
        .selected_destination()
        .expect("storage gathering destination");
    Ok(format!(
        "Started gathering {} to #{}",
        grams(mass),
        destination.value()
    ))
}

fn gathering_rows(scene: &Scene, destination: StockpileId, rows: &mut Vec<CraftRow>) {
    let Ok(options) = player_surface_gathering_options(&scene.registries, &scene.state) else {
        return;
    };
    for option in options {
        let option = option.to_stockpile(destination);
        let limit = option.maximum_mass_at(&scene.state);
        if limit.is_zero() {
            continue;
        }
        let (mass, status) = match assess_affordable_player_gathering_mass(
            &scene.registries,
            &scene.state,
            option,
            limit,
        ) {
            Ok(mass) if !mass.is_zero() => {
                (mass, super::duration_label(option.duration_for_mass(mass)))
            }
            Ok(_) => (Mass::ZERO, "no affordable batch".to_owned()),
            Err(error) => (Mass::ZERO, error.to_string()),
        };
        let name = scene
            .registries
            .materials()
            .commodity_name(option.commodity())
            .unwrap_or("material");
        rows.push(CraftRow {
            label: format!(
                "Gather {name} to #{} | {} | {status}",
                destination.value(),
                grams(if mass.is_zero() { limit } else { mass })
            ),
            icon: Icon::Material(option.commodity()),
            action: (!mass.is_zero())
                .then_some(Action::Storage(StorageAction::Gather { option, mass })),
        });
    }
}

fn move_row(
    scene: &Scene,
    stack: &MaterialStackProjection,
    destination: StockpileId,
    verb: &str,
) -> CraftRow {
    let label =
        match validate_quick_move_player_stack(&scene.registries, &scene.state, stack, destination)
        {
            Ok(plan) => format!(
                "{verb} {} {}",
                grams(plan.outcome().mass()),
                material_name(scene, stack)
            ),
            Err(error) => format!(
                "{verb} {} | {}",
                move_blocker(&error),
                material_name(scene, stack)
            ),
        };
    CraftRow {
        label,
        icon: Icon::Material(stack.commodity()),
        // A blocked maximum may still admit a smaller exact amount.
        action: Some(Action::Storage(StorageAction::Move {
            stack: stack.clone(),
            destination,
        })),
    }
}

fn drop_loose(
    scene: &mut Scene,
    stack: &MaterialStackProjection,
    mass: Mass,
) -> Result<String, String> {
    let outcome = validate_drop_player_stack(&scene.registries, &scene.state, stack, mass)
        .map_err(|e| e.to_string())?
        .commit(&mut scene.state)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Dropped {} {} | step away before pickup",
        grams(outcome.dropped_mass()),
        material_name(scene, stack)
    ))
}

fn loose_drop_rows(scene: &Scene, carried: &PlayerStockpileProjection, rows: &mut Vec<CraftRow>) {
    for (index, stack) in carried.stacks().iter().enumerate() {
        // A large stack might exceed the remaining surface identity budget;
        // an exact smaller portion can still be legal.
        let readiness = validate_drop_player_stack(
            &scene.registries,
            &scene.state,
            stack,
            Mass::from_milligrams(1),
        );
        let status = readiness
            .as_ref()
            .map_or_else(|e| e.to_string(), |_| "X grams / Enter all".to_owned());
        rows.push(CraftRow {
            label: format!(
                "Drop loose P{} {} | {} | {status}",
                index + 1,
                material_name(scene, stack),
                grams(stack.mass())
            ),
            icon: Icon::Material(stack.commodity()),
            action: readiness
                .ok()
                .map(|_| Action::Storage(StorageAction::DropLoose(stack.clone()))),
        });
    }
}

fn ground_icon() -> Icon {
    Icon::Material(deep_hearth::material::CommodityKey::new(
        deep_hearth::content::MATERIAL_STONE,
        deep_hearth::content::FORM_LUMP,
    ))
}

fn enclosure_rows(
    scene: &Scene,
    carried: &PlayerStockpileProjection,
    local: &PlayerStockpileProjection,
    containers: &[PlayerStockpileProjection],
    rows: &mut Vec<CraftRow>,
) {
    for source in std::iter::once(carried).chain(containers) {
        let source_id = source.stockpile();
        let source_name = if source_id == carried.stockpile() {
            "pack".to_owned()
        } else {
            format!("#{}", source_id.value())
        };
        for definition in scene.registries.storage().definitions() {
            if validate_build_storage_enclosure(
                &scene.registries,
                &scene.state,
                definition.id(),
                local.stockpile(),
                source_id,
            )
            .is_err()
            {
                continue;
            }
            rows.push(CraftRow {
                label: format!(
                    "Enclose #{}: {} from {source_name} | ready",
                    local.stockpile().value(),
                    definition.name()
                ),
                icon: Icon::Material(definition.assembly_profile().inputs()[0].commodity()),
                action: Some(Action::Storage(StorageAction::Enclose {
                    target: local.stockpile(),
                    definition: definition.id(),
                    source: source_id,
                })),
            });
        }
    }
}

fn sealed_rows(
    scene: &Scene,
    stack: &MaterialStackProjection,
    containers: &[PlayerStockpileProjection],
    rows: &mut Vec<CraftRow>,
) {
    use deep_hearth::material::MaterialPhase;
    rows.push(CraftRow {
        label: format!(
            "#{} {} {} | sealed custody; cool hot exhaust in K heat",
            stack.stockpile().value(),
            grams(stack.mass()),
            material_name(scene, stack)
        ),
        icon: Icon::Material(stack.commodity()),
        action: None,
    });
    for target in containers.iter().filter(|target| {
        target.stockpile() != stack.stockpile()
            && scene
                .state
                .inventory()
                .get_stockpile(target.stockpile())
                .is_some_and(|record| record.storage_profile().can_store_phase(MaterialPhase::Gas))
    }) {
        let destination = target.stockpile();
        let mass = stack.mass().min(target.available());
        let readiness =
            validate_transfer_cooled_gas(&scene.registries, &scene.state, stack, destination, mass);
        let status = readiness
            .as_ref()
            .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!(
                "Sealed transfer {} to #{} | {status}",
                grams(mass),
                destination.value()
            ),
            icon: Icon::Material(stack.commodity()),
            action: readiness.ok().map(|_| {
                Action::Storage(StorageAction::SealedMove {
                    stack: stack.clone(),
                    destination,
                    mass,
                })
            }),
        });
    }
}

fn local_transfer_rows(
    scene: &Scene,
    carried: &PlayerStockpileProjection,
    local: &PlayerStockpileProjection,
    containers: &[PlayerStockpileProjection],
    rows: &mut Vec<CraftRow>,
) {
    let tag = format!("#{}", local.stockpile().value());
    for (index, stack) in local.stacks().iter().enumerate() {
        if scene
            .registries
            .materials()
            .get_form(stack.commodity().form())
            .is_some_and(|form| form.phase() == deep_hearth::material::MaterialPhase::Gas)
        {
            sealed_rows(scene, stack, containers, rows);
            continue;
        }
        rows.push(move_row(
            scene,
            stack,
            carried.stockpile(),
            &format!("Take {tag}:{}:", index + 1),
        ));
        for target in containers
            .iter()
            .filter(|target| target.stockpile() != local.stockpile())
        {
            rows.push(move_row(
                scene,
                stack,
                target.stockpile(),
                &format!(
                    "Move {tag}:{} to #{}:",
                    index + 1,
                    target.stockpile().value()
                ),
            ));
        }
    }
    for (index, stack) in carried.stacks().iter().enumerate() {
        rows.push(move_row(
            scene,
            stack,
            local.stockpile(),
            &format!("Store pack {} in {tag}:", index + 1),
        ));
    }
}

fn local_rows(
    scene: &Scene,
    carried: &PlayerStockpileProjection,
    local: &PlayerStockpileProjection,
    containers: &[PlayerStockpileProjection],
    rows: &mut Vec<CraftRow>,
) {
    let definition = local
        .storage_definition()
        .and_then(|id| scene.registries.storage().get(id));
    let name = definition.map_or("open pile", |d| d.name());
    let tag = format!("#{}", local.stockpile().value());
    if let Some(definition) = definition {
        let result = validate_start_storage_enclosure_dismantling(
            &scene.registries,
            &scene.state,
            local.stockpile(),
            carried.stockpile(),
        );
        let status = result
            .as_ref()
            .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
        let icon = Icon::Material(definition.assembly_profile().inputs()[0].commodity());
        rows.push(CraftRow {
            label: format!(
                "{tag} {name} | {} / {} | {} reserved{}",
                grams(local.stored()),
                grams(local.capacity()),
                grams(local.reserved_inbound()),
                definition.contents_restriction_label(),
            ),
            icon,
            action: None,
        });
        rows.push(CraftRow {
            label: format!("Dismantle {tag} {name} | {status}"),
            icon,
            action: result.ok().map(|_| {
                Action::Storage(StorageAction::Dismantle {
                    target: local.stockpile(),
                    recovery: carried.stockpile(),
                })
            }),
        });
    } else {
        rows.push(CraftRow {
            label: format!(
                "{tag} {name} | {} / {} | {} reserved",
                grams(local.stored()),
                grams(local.capacity()),
                grams(local.reserved_inbound())
            ),
            icon: ground_icon(),
            action: None,
        });
        enclosure_rows(scene, carried, local, containers, rows);
        if let Some(cooling) =
            project_player_ambient_solid_cooling(&scene.registries, &scene.state, local.stockpile())
        {
            let temperature = f64::from(cooling.hottest().millikelvin()) / 1000.0 - 273.15;
            let status = match cooling.ready_horizon() {
                Some(span) if span.is_zero() && cooling.contains_food() => {
                    "within handling/intake limits".to_owned()
                }
                Some(span) if span.is_zero() => "hand-safe".to_owned(),
                Some(span) => format!(
                    "~{} min to safe (constant air)",
                    span.value().saturating_mul(36).div_ceil(600)
                ),
                None => "air too hot".to_owned(),
            };
            rows.push(CraftRow {
                label: format!("{tag} cooling solid {temperature:.1} C | {status}"),
                icon: ground_icon(),
                action: None,
            });
        }
    }
    gathering_rows(scene, local.stockpile(), rows);
    local_transfer_rows(scene, carried, local, containers, rows);
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let carried = inventory.carried();
    let mut rows = Vec::new();
    water_menu::rows(scene, &mut rows);
    for id in deep_hearth::logistics::nearby_drag_trays(&scene.state) {
        let readiness =
            deep_hearth::logistics::assess_drag_tray_pull(&scene.registries, &scene.state, id);
        let status = readiness.as_ref().map_or_else(
            |e| e.to_string(),
            |plan| format!("{} cargo; ready", grams(plan.cargo)),
        );
        rows.push(CraftRow {
            label: format!("Pull adjacent drag tray #{} | {status}", id.value()),
            icon: ground_icon(),
            action: readiness
                .ok()
                .map(|_| Action::Storage(StorageAction::PullTray(id))),
        });
    }
    loose_drop_rows(scene, carried, &mut rows);
    for local in inventory.local_containers() {
        local_rows(
            scene,
            carried,
            local,
            inventory.local_containers(),
            &mut rows,
        );
    }
    for source in std::iter::once(carried).chain(inventory.local_containers()) {
        placement_rows(scene, source.stockpile(), carried.stockpile(), &mut rows);
    }
    if player_open_ground_stockpile(&scene.state).is_none() {
        let readiness = validate_allocate_player_ground_stockpile(
            &scene.registries,
            &scene.state,
            PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY,
        );
        let status = readiness
            .as_ref()
            .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!("Designate open ground | 10 kg | {status}"),
            icon: ground_icon(),
            action: readiness
                .ok()
                .map(|_| Action::Storage(StorageAction::DesignateGround)),
        });
    }
    rows
}

fn placement_rows(scene: &Scene, source: StockpileId, pack: StockpileId, rows: &mut Vec<CraftRow>) {
    let record = scene
        .state
        .inventory()
        .get_stockpile(source)
        .expect("inventory projection");
    let suffix = if source == pack {
        String::new()
    } else {
        format!(" from #{}", source.value())
    };
    for definition in scene.registries.storage().definitions() {
        let inputs = definition.assembly_profile().inputs();
        if !inputs
            .iter()
            .all(|input| record.get_mass(input.commodity()) >= input.mass())
        {
            continue;
        }
        let readiness = validate_place_player_storage_from(
            &scene.registries,
            &scene.state,
            definition.id(),
            source,
        );
        let status = readiness
            .as_ref()
            .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!(
                "Place {}{suffix} | {} capacity | {status}{}",
                definition.name(),
                grams(definition.maximum_stockpile_capacity()),
                definition.contents_restriction_label()
            ),
            icon: Icon::Material(inputs[0].commodity()),
            action: readiness
                .ok()
                .map(|_| Action::Storage(StorageAction::Place(definition.id(), source))),
        });
    }
}
