//! Read-only action feedback from canonical target and work owners.
use crate::{camera::Camera, scene::Scene};
use deep_hearth::core::time::{ControlTick, SimulationTick};
use deep_hearth::labor::PlayerWork;
use deep_hearth::simulation::{
    project_pointed_structural_break_target, project_pointed_tree_break_target,
};

#[path = "direct_feedback.rs"]
mod direct_feedback;
pub(crate) use direct_feedback::{dismantling_blocker, drop, primary, secondary};

pub struct Target {
    pub label: String,
    pub ambiguous: bool,
    pub block: Option<deep_hearth::world::PlayerBlockTarget>,
}

/// Readiness is an owner projection, never a promise that the aim hits a target.
pub fn melee_status(scene: &Scene) -> Option<String> {
    let assessment =
        deep_hearth::combat::assess_player_melee(&scene.registries, &scene.state).ok()?;
    let mode = if assessment.weapon().is_some() {
        "MELEE"
    } else {
        "SHOVE"
    };
    let status = match assessment.preparation_remaining_ticks() {
        Some(ticks) if ticks > 0 => format!("WINDUP {ticks} TICKS"),
        Some(_) if assessment.prepared_release_ready() => "B RELEASE READY".to_owned(),
        Some(_) => "RELEASE BLOCKED".to_owned(),
        None if assessment.remaining_recovery_ticks() > 0 => {
            format!("RECOVERY {} TICKS", assessment.remaining_recovery_ticks())
        }
        None if assessment.ready() => "READY".to_owned(),
        None => "NOT READY".to_owned(),
    };
    Some(format!("{mode} {status}"))
}

pub fn target(scene: &Scene, camera: &Camera) -> Option<Target> {
    let aim = crate::live::direction(camera).ok()?;
    let (reg, state) = (&scene.registries, &scene.state);
    if let Some(target) = pointed_pickup_target(scene, aim) {
        return Some(target);
    }
    if let Some(root) = project_pointed_tree_break_target(reg, state, aim) {
        let tree = state.world().tree_at(root)?;
        return Some(Target {
            label: format!("{:?} tree", tree.species()),
            ambiguous: false,
            block: None,
        });
    }
    match project_pointed_structural_break_target(reg, state, aim) {
        Ok(Some(element)) => {
            let member = state.structures().get_element(element)?;
            return Some(Target {
                label: structural_target_label(member),
                ambiguous: false,
                block: None,
            });
        }
        Err(count) => {
            return Some(Target {
                label: format!("{count} overlapping members"),
                ambiguous: true,
                block: None,
            });
        }
        Ok(None) => {}
    }
    let hit = deep_hearth::world::raycast_player_block(reg, state, aim).ok()??;
    let block = reg.world().block_for_state(hit.state())?;
    let label = if let Some(deep_hearth::logistics::PlayerActiveSelection::Equipment(equipment)) =
        state.logistics().active_selection()
    {
        match deep_hearth::logistics::validate_place_carried_equipment(reg, state, equipment, aim) {
            Ok(_) => format!("{} | RMB place equipment", block.name()),
            Err(error) => format!("Placement blocked: {error}"),
        }
    } else if let Some(preview) =
        deep_hearth::world::project_pointed_terrain_backfill(reg, state, aim)
    {
        match preview {
            Ok(receipt) => format!(
                "{} | RMB backfill {:.3} g",
                block.name(),
                receipt.added.milligrams() as f64 / 1000.0
            ),
            Err(error) => format!("Backfill blocked: {error}"),
        }
    } else if deep_hearth::simulation::project_pointed_stone_column_target(reg, state, aim)
        .is_some()
    {
        format!("{} | RMB stone column; N build / K fire", block.name())
    } else {
        block.name().to_owned()
    };
    Some(Target {
        label,
        ambiguous: false,
        block: Some(hit),
    })
}

fn pointed_pickup_target(
    scene: &Scene,
    aim: deep_hearth::spatial::ViewDirection,
) -> Option<Target> {
    use deep_hearth::logistics::PointedEquipmentPickupTarget;
    let (reg, state) = (&scene.registries, &scene.state);
    let target = deep_hearth::simulation::project_pointed_equipment_pickup_target(reg, state, aim)?;
    let (label, ambiguous) = match target {
        PointedEquipmentPickupTarget::Unique { equipment, .. } => {
            let record = state.equipment().get_equipment(equipment)?;
            let name = reg.equipment().get_equipment(record.definition())?.name();
            let label =
                match deep_hearth::logistics::validate_pointed_equipment_pickup(reg, state, aim) {
                    Ok(_) => format!("{name} | empty hand RMB take"),
                    Err(error) => format!("Pickup blocked: {error}"),
                };
            (label, false)
        }
        PointedEquipmentPickupTarget::Ambiguous { count } => {
            (format!("{count} overlapping items | approach and E"), true)
        }
    };
    Some(Target {
        label,
        ambiguous,
        block: None,
    })
}

fn structural_target_label(member: &deep_hearth::structural::StructuralElementRecord) -> String {
    if member.has_conductor_switch() {
        format!(
            "Switch {} | empty hand RMB",
            if member.conductor_switch_open() {
                "OPEN"
            } else {
                "CLOSED"
            }
        )
    } else if member.has_channel_gate() {
        format!(
            "Gate {} | empty hand RMB",
            if member.channel_gate_closed() {
                "CLOSED"
            } else {
                "OPEN"
            }
        )
    } else if member.has_timber_gate() {
        format!(
            "Timber gate {} | empty hand RMB / N",
            if member.timber_gate_open() {
                "OPEN"
            } else {
                "CLOSED"
            }
        )
    } else if member.has_shaft_coupling() {
        format!(
            "Shaft {} | empty hand RMB",
            if member.shaft_coupling_disengaged() {
                "DISENGAGED"
            } else {
                "ENGAGED"
            }
        )
    } else {
        "Structural member".to_owned()
    }
}

pub fn highlight(scene: &Scene, target: &Target) -> Option<deep_hearth::meshing::SurfaceMesh> {
    let hit = target.block?;
    let p = hit.voxel();
    let cell = [
        (i128::from(p.x()) - i128::from(scene.origin.x())) as f32,
        (i128::from(p.y()) - i128::from(scene.origin.y())) as f32,
        (i128::from(p.z()) - i128::from(scene.origin.z())) as f32,
    ];
    scene
        .terrain
        .iter()
        .filter(|section| {
            (0..3).all(|axis| {
                section.min[axis] <= cell[axis] + 1.5 && section.max[axis] >= cell[axis] - 0.5
            })
        })
        .find_map(|section| {
            let mesh = deep_hearth::meshing::mesh_target_highlight(
                section.mesh.opaque(),
                hit,
                scene.origin,
            );
            (!mesh.is_empty()).then_some(mesh)
        })
}

pub struct Work {
    pub label: &'static str,
    pub fraction: f32,
    pub suspended: bool,
    pub deadline: Option<ControlTick>,
}

fn fraction(now: u64, start: u64, end: u64) -> f32 {
    let duration = end.saturating_sub(start);
    if duration == 0 {
        return 0.0;
    }
    (now.saturating_sub(start).min(duration) as f64 / duration as f64) as f32
}

fn slow(
    now: ControlTick,
    label: &'static str,
    start: SimulationTick,
    end: SimulationTick,
) -> Option<Work> {
    let deadline = ControlTick::from_simulation_tick(end)?;
    Some(Work {
        label,
        fraction: fraction(
            now.value(),
            ControlTick::from_simulation_tick(start)?.value(),
            deadline.value(),
        ),
        suspended: false,
        deadline: Some(deadline),
    })
}

pub fn work(scene: &Scene) -> Option<Work> {
    let state = &scene.state;
    let now = state.control_tick();
    macro_rules! timed {
        ($label:literal, $w:expr) => {
            slow(now, $label, $w.started_at(), $w.completes_at())
        };
    }
    match state.player_work().active()? {
        PlayerWork::BlockExcavation { work } => Some(Work {
            label: "Excavating",
            fraction: fraction(
                now.value(),
                work.started_at().value(),
                work.completes_at().value(),
            ),
            suspended: false,
            deadline: Some(work.completes_at()),
        }),
        PlayerWork::TreeFelling { work } => timed!("Felling tree", work),
        PlayerWork::SurfaceGathering { work } => timed!("Gathering", work),
        PlayerWork::ManualPower { work } => timed!("Generating power", work),
        PlayerWork::Prospecting { work } => timed!("Prospecting", work),
        PlayerWork::Eating { work } => timed!("Eating", work),
        PlayerWork::Drinking { work } => timed!("Drinking", work),
        PlayerWork::Sleeping { work } => timed!("Sleeping", work),
        PlayerWork::EquipmentMaintenance { work } => timed!("Maintaining equipment", work),
        PlayerWork::StorageEnclosureDismantling { work } => timed!("Dismantling storage", work),
        PlayerWork::StructuralConstruction { work } => timed!("Building", work),
        PlayerWork::StructuralDismantling { work } => timed!("Dismantling structure", work),
        PlayerWork::Mining { job } => {
            let job = state.mining().get_job(job)?;
            timed!("Mining", job)
        }
        PlayerWork::ManualProduction { job } => {
            let job = state.production().get_job(job)?;
            let total = ControlTick::from_simulation_tick(SimulationTick::new(
                job.active_duration().value(),
            ))?
            .value();
            let remaining = if let Some(s) = job.suspension() {
                ControlTick::from_simulation_tick(SimulationTick::new(
                    s.remaining_active_time().value(),
                ))?
                .value()
            } else {
                ControlTick::from_simulation_tick(job.completes_at())?
                    .value()
                    .saturating_sub(now.value())
            };
            Some(Work {
                label: "Crafting",
                fraction: fraction(total.saturating_sub(remaining), 0, total),
                suspended: job.is_suspended(),
                deadline: if job.is_suspended() {
                    None
                } else {
                    ControlTick::from_simulation_tick(job.completes_at())
                },
            })
        }
    }
}

/// A conditional warning, not a promise of the player's future comfort.
pub fn work_heat_warning(scene: &Scene, work: &Work) -> Option<String> {
    use deep_hearth::core::time::CONTROL_TICK_DURATION;
    use deep_hearth::energy::project_player_nearby_warmth_loss_horizon;

    let deadline = work.deadline?;
    let loss = project_player_nearby_warmth_loss_horizon(&scene.registries, &scene.state)?;
    let expiry =
        ControlTick::from_simulation_tick(scene.state.tick().checked_add_executable_span(loss)?)?;
    if expiry >= deadline {
        return None;
    }
    let seconds = (u128::from(
        expiry
            .value()
            .saturating_sub(scene.state.control_tick().value()),
    ) * u128::from(CONTROL_TICK_DURATION.microseconds()))
    .div_ceil(1_000_000);
    let duration = if seconds >= 60 {
        format!("{}m{}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    };
    Some(format!("Fire may go out in {duration}"))
}

/// Only committed local receipts produce success feedback. Releasing work
/// alone may mean cancellation; remote production is not player completion.
pub fn completion(
    scene: &Scene,
    outcome: &deep_hearth::simulation::ControlTickOutcome,
) -> Option<String> {
    use deep_hearth::core::quantity::Mass;
    let mass = |label: &str, mass: Mass| {
        format!("{label} {:.2} KG", mass.milligrams() as f64 / 1_000_000.0)
    };
    if let Some(cut) = outcome.block_excavation() {
        return Some(mass("Excavated", cut.excavated_mass()));
    }
    if let Some(slow) = outcome.simulation() {
        if let Some(cut) = slow.block_excavation() {
            return Some(mass("Excavated", cut.excavated_mass()));
        }
        if let Some(tree) = slow.tree_felling() {
            return Some(mass("Felled tree", tree.wood()));
        }
        if let Some(gather) = slow.surface_gathering() {
            return Some(gathering_destination_label(
                scene,
                gather.destination(),
                mass("Gathered", gather.gathered_mass()),
            ));
        }
        if slow.field_prospecting().is_some() {
            return Some("Survey complete; inspect geology (M)".to_owned());
        }
        if slow.mining_output().is_some() {
            return Some("Mining complete".to_owned());
        }
        if slow.manual_power().is_some() {
            return Some("Power generated".to_owned());
        }
        if slow.equipment_maintenance().is_some() {
            return Some("Maintenance complete".to_owned());
        }
        if slow.structural_dismantling().is_some() || slow.storage_enclosure_dismantling().is_some()
        {
            return Some("Materials recovered".to_owned());
        }
        if let Some(PlayerWork::ManualProduction { job }) = slow.released_player_work()
            && slow.production_completions().iter().any(|r| r.job() == job)
        {
            return Some("Crafting complete".to_owned());
        }
        if let Some(label) = local_production_completion(scene, slow.production_completions()) {
            return Some(label);
        }
    }
    outcome
        .surface_drop_pickup()
        .map(|pickup| mass("Picked up", pickup.picked_mass()))
}

fn gathering_destination_label(
    scene: &Scene,
    destination: deep_hearth::inventory::StockpileId,
    mut label: String,
) -> String {
    if scene
        .state
        .logistics()
        .player()
        .is_some_and(|player| player.carried_stockpile() != destination)
    {
        label.push_str(&format!(" to #{}", destination.value()));
    }
    label
}

/// Unattended work is observable only through outputs at the current player's
/// carried or exact-local storage custody, never remote job completions.
fn local_production_completion(
    scene: &Scene,
    completions: &[deep_hearth::production::ProcessCompletion],
) -> Option<String> {
    if completions.is_empty()
        || scene.state.survival().player()?.vitality() == deep_hearth::survival::Vitality::ZERO
    {
        return None;
    }
    let pack = scene.state.logistics().player()?.carried_stockpile();
    let completion = completions.iter().find(|completion| {
        completion.landings().iter().any(|landing| {
            landing.destination() == pack
                || scene
                    .state
                    .available_local_ground_stockpiles()
                    .any(|pile| pile.id() == landing.destination())
        })
    })?;
    let name = scene
        .registries
        .production()
        .get_process(completion.process())?
        .name();
    Some(format!("Finished {name}"))
}

#[cfg(test)]
#[path = "feedback_tests.rs"]
mod tests;
