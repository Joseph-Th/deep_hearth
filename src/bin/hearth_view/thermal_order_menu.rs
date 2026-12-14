//! Live controls for a retained authored thermal order.

use super::{Action, CraftRow, ThermalAction, batch_status, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::core::quantity::Mass;
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::production::{
    LocalOrderError, ProcessId, SingleFeedOrder, ThermalOrderRequest, cancel_thermal_order,
    resume_thermal_order, start_thermal_order, thermal_order_feed_limit,
    validate_resume_thermal_order,
};
use deep_hearth::thermal::validate_start_player_thermal_batch_from_stack;

pub(in crate::crafting) struct Queue {
    process: ProcessId,
    stack: MaterialStackProjection,
    station: EquipmentId,
    energy: EnergyStoreId,
    destination: StockpileId,
    mass: Option<Mass>,
}

impl Queue {
    pub(super) fn new(
        process: ProcessId,
        stack: MaterialStackProjection,
        station: EquipmentId,
        energy: EnergyStoreId,
        destination: StockpileId,
    ) -> Self {
        Self {
            process,
            stack,
            station,
            energy,
            destination,
            mass: None,
        }
    }
    fn request(&self, mass: Mass) -> ThermalOrderRequest<'_> {
        ThermalOrderRequest {
            process: self.process,
            stack: &self.stack,
            mass,
            equipment: self.station,
            energy: self.energy,
            destination: self.destination,
        }
    }
    pub(super) fn has_mass(&self) -> bool {
        self.mass.is_some()
    }
    pub(super) fn eligible(&self, scene: &Scene) -> bool {
        thermal_order_feed_limit(&scene.state, self.request(Mass::from_milligrams(1))) > 0
    }
    pub(super) fn select_mass(&mut self, scene: &Scene, value: u128) -> Result<String, String> {
        let mass = Mass::from_milligrams(u64::try_from(value).map_err(|_| "Mass too large")?);
        let limit = thermal_order_feed_limit(&scene.state, self.request(mass));
        if limit == 0 {
            return Err("Choose positive batch grams within selected feed; local bins and free order slot required".to_owned());
        }
        let _ = validate_start_player_thermal_batch_from_stack(
            &scene.registries,
            &scene.state,
            self.process,
            &self.stack,
            mass,
            self.station,
            self.energy,
            self.destination,
        )
        .map_err(|error| batch_status(&error))?;
        self.mass = Some(mass);
        Ok(format!("{} per batch; enter count 1-{limit}", grams(mass)))
    }
    pub(super) fn execute(&self, scene: &mut Scene, count: u128) -> Result<String, String> {
        let mass = self.mass.ok_or("Enter batch grams first")?;
        let count = u8::try_from(count).map_err(|_| "Count must be 1-32")?;
        let job = start_thermal_order(
            &scene.registries,
            &mut scene.state,
            self.request(mass),
            count,
        )
        .map_err(|error| match error {
            LocalOrderError::Thermal(error) => batch_status(&error),
            other => other.to_string(),
        })?;
        Ok(format!(
            "Queued {count} x {}; job {}",
            grams(mass),
            job.value()
        ))
    }
}

pub(super) fn control_order(
    scene: &mut Scene,
    expected: &SingleFeedOrder,
    resume: bool,
) -> Result<String, String> {
    if scene.state.production().thermal_order(Some(expected.id())) != Ok(expected) {
        return Err("Thermal order changed; refresh K".to_owned());
    }
    if resume {
        let job = resume_thermal_order(&scene.registries, &mut scene.state, Some(expected.id()))
            .map_err(|error| error.to_string())?;
        Ok(format!("Resumed thermal order; job {}", job.value()))
    } else {
        cancel_thermal_order(&mut scene.state, Some(expected.id()))
            .map_err(|error| error.to_string())?;
        Ok("Cleared thermal order; admitted work retained".to_owned())
    }
}

pub(super) fn rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let multiple = scene.state.production().thermal_orders().count() > 1;
    for order in scene.state.production().thermal_orders() {
        let first_row = rows.len();
        let name = scene
            .registries
            .production()
            .get_process(order.process())
            .expect("authored process")
            .name();
        let icon = Icon::Recipe(order.process());
        let status = if order.is_finished() {
            if scene
                .state
                .production()
                .recurring_handoff(order.id())
                .is_some()
            {
                "final handoff pending"
            } else {
                "complete"
            }
            .to_owned()
        } else if let Some(job) = order.active_job() {
            format!("job {}", job.value())
        } else if !scene.state.control_tick().is_simulation_boundary() {
            "B settle".to_owned()
        } else {
            match validate_resume_thermal_order(&scene.registries, &scene.state, Some(order.id())) {
                Ok(()) => "ready to resume".to_owned(),
                Err(error) => error.to_string(),
            }
        };
        rows.push(CraftRow {
            label: format!(
                "Thermal order {}/{} x {} | {name} | {status}",
                order.completed(),
                order.total(),
                grams(order.batch_mass())
            ),
            icon,
            action: None,
        });
        if !order.is_finished() && order.active_job().is_none() {
            rows.push(CraftRow {
                label: "Resume thermal order".to_owned(),
                icon,
                action: Some(Action::Thermal(ThermalAction::ControlOrder(
                    Box::new(order.clone()),
                    true,
                ))),
            });
        }
        rows.push(CraftRow {
            label: "Clear thermal order (keeps admitted batch)".to_owned(),
            icon,
            action: Some(Action::Thermal(ThermalAction::ControlOrder(
                Box::new(order.clone()),
                false,
            ))),
        });
        if multiple {
            for row in &mut rows[first_row..] {
                row.label = format!(
                    "#{} E{} | {}",
                    order.id().value(),
                    order.equipment().value(),
                    row.label
                );
            }
        }
    }
}
