//! Graphical access to witnessed, food-backed den agreements.

use super::{Action, CraftRow, ProvisionAction, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::kobolds::{
    DenDuty, DenPassageTerms, DenSupplyTerms, assess_den_duty, assess_den_forage_offer,
    assess_den_haul_offer, assess_den_passage_offer, assess_den_provision_offer, assess_den_supply,
    authorize_den_supply, available_den_passage, available_nearby_kobold_scouts, end_den_passage,
    offer_den_forage, offer_den_haul, offer_den_passage, offer_den_provision, request_den_duty,
};
use deep_hearth::material::CommodityKey;
use deep_hearth::spatial::VoxelCoord;

#[derive(Clone, Copy)]
enum AgreementAction {
    Passage,
    Haul,
    Forage,
    Provision,
    Duty(DenDuty),
}

impl AgreementAction {
    fn label(self) -> &'static str {
        match self {
            Self::Passage => "Offer stand-down",
            Self::Haul => "Pay for haul",
            Self::Forage => "Pay for forage",
            Self::Provision => "Offer renewable provisions",
            Self::Duty(DenDuty::Haul) => "Request haul",
            Self::Duty(DenDuty::Forage) => "Request forage",
        }
    }

    fn preview(self, scene: &Scene) -> Result<DenPassageTerms, &'static str> {
        let (reg, state) = (&scene.registries, &scene.state);
        match self {
            Self::Passage => assess_den_passage_offer(reg, state),
            Self::Haul => assess_den_haul_offer(reg, state),
            Self::Forage => assess_den_forage_offer(reg, state),
            Self::Provision => assess_den_provision_offer(reg, state),
            Self::Duty(duty) => assess_den_duty(reg, state, duty),
        }
    }

    fn accept(self, scene: &mut Scene) -> Result<DenPassageTerms, &'static str> {
        let (reg, state) = (&scene.registries, &mut scene.state);
        match self {
            Self::Passage => offer_den_passage(reg, state),
            Self::Haul => offer_den_haul(reg, state),
            Self::Forage => offer_den_forage(reg, state),
            Self::Provision => offer_den_provision(reg, state),
            Self::Duty(duty) => request_den_duty(reg, state, duty),
        }
    }
}

pub(in crate::crafting) struct DenAction(Choice);

enum Choice {
    Agreement(AgreementAction, DenPassageTerms),
    Supply(DenSupplyTerms),
    End(DenPassageTerms),
}

impl DenAction {
    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let stale = "Den terms changed; inspect the provisions menu again";
        match self.0 {
            Choice::Agreement(operation, expected) => {
                if operation.preview(scene)? != expected {
                    return Err(stale.to_owned());
                }
                let terms = operation.accept(scene)?;
                if matches!(operation, AgreementAction::Duty(_)) {
                    return Ok("Duty accepted; no additional food taken".to_owned());
                }
                Ok(format!(
                    "Agreement accepted: {}g {} paid; {}",
                    grams(terms.paid()),
                    name(scene, terms.commodity()),
                    deadline(scene, terms)
                ))
            }
            Choice::Supply(expected) => {
                if assess_den_supply(&scene.registries, &scene.state)? != expected {
                    return Err(stale.to_owned());
                }
                authorize_den_supply(&scene.registries, &mut scene.state)?;
                Ok("Replacement supply authorized; no food taken now".to_owned())
            }
            Choice::End(expected) => {
                if available_den_passage(&scene.registries, &scene.state) != Some(expected) {
                    return Err(stale.to_owned());
                }
                end_den_passage(&scene.registries, &mut scene.state)?;
                Ok("Agreement ended; consumed food is not refunded".to_owned())
            }
        }
    }
}

fn name(scene: &Scene, key: CommodityKey) -> &str {
    scene
        .registries
        .materials()
        .commodity_name(key)
        .unwrap_or("material")
}

fn position(pos: VoxelCoord) -> String {
    format!("({},{},{})", pos.x(), pos.y(), pos.z())
}

fn deadline(scene: &Scene, terms: DenPassageTerms) -> String {
    let seconds = terms
        .expires_at()
        .value()
        .saturating_sub(scene.state.tick().value())
        .saturating_mul(36)
        .div_ceil(10);
    let event = if terms.provisioned() {
        "next meal"
    } else {
        "stand-down ends"
    };
    format!("{event} in {}m {:02}s", seconds / 60, seconds % 60)
}

fn info(rows: &mut Vec<CraftRow>, icon: Icon, label: impl Into<String>) {
    // Leave room for the row icon and the largest detailed-menu text scale.
    // Keep long owner refusals intact rather than clipping the recovery hint.
    const MAX_ROW_CHARS: usize = 88;
    let label = label.into();
    let mut line = String::new();
    for word in label.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > MAX_ROW_CHARS {
            rows.push(CraftRow {
                label: std::mem::take(&mut line),
                icon,
                action: None,
            });
            line.push_str("  ");
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        rows.push(CraftRow {
            label: line,
            icon,
            action: None,
        });
    }
}

fn task_summary(scene: &Scene, terms: DenPassageTerms) -> Option<(CommodityKey, String)> {
    if let Some(haul) = terms.haul() {
        Some((
            haul.commodity(),
            format!(
                "Haul {}g {} to {} | {:?}",
                grams(haul.mass()),
                name(scene, haul.commodity()),
                position(haul.destination()),
                haul.status()
            ),
        ))
    } else {
        terms.forage().map(|forage| {
            (
                forage.commodity(),
                format!(
                    "Forage {}g {} from {} to {} | {:?}",
                    grams(forage.mass()),
                    name(scene, forage.commodity()),
                    position(forage.source()),
                    position(forage.destination()),
                    forage.status()
                ),
            )
        })
    }
}

fn choice(label: String, icon: Icon, action: Choice) -> CraftRow {
    CraftRow {
        label,
        icon,
        action: Some(Action::Provision(ProvisionAction::Den(DenAction(action)))),
    }
}

fn offer_row(scene: &Scene, rows: &mut Vec<CraftRow>, icon: Icon, operation: AgreementAction) {
    let terms = match operation.preview(scene) {
        Ok(terms) => terms,
        Err(reason) => {
            info(
                rows,
                icon,
                format!("{} | blocked: {reason}", operation.label()),
            );
            return;
        }
    };
    let payment = if matches!(operation, AgreementAction::Duty(_)) {
        "meal already paid".to_owned()
    } else {
        format!(
            "{}g {}",
            grams(terms.paid()),
            name(scene, terms.commodity())
        )
    };
    rows.push(choice(
        format!(
            "{} | {payment} | {} | ready",
            operation.label(),
            deadline(scene, terms)
        ),
        Icon::Material(terms.commodity()),
        Choice::Agreement(operation, terms),
    ));
    if let Some((commodity, summary)) = task_summary(scene, terms) {
        info(rows, Icon::Material(commodity), summary);
    }
}

fn supply_row(scene: &Scene, rows: &mut Vec<CraftRow>, icon: Icon) {
    match assess_den_supply(&scene.registries, &scene.state) {
        Ok(terms) => rows.push(choice(
            format!(
                "Replace future supply | {}g {} | ready",
                grams(terms.mass()),
                name(scene, terms.commodity())
            ),
            Icon::Material(terms.commodity()),
            Choice::Supply(terms),
        )),
        Err(reason) => info(
            rows,
            icon,
            format!("Replace future supply | blocked: {reason}"),
        ),
    }
}

fn active_rows(scene: &Scene, rows: &mut Vec<CraftRow>, terms: DenPassageTerms) {
    let icon = Icon::Material(terms.commodity());
    let kind = if terms.provisioned() {
        "Renewable provisions"
    } else {
        "Stand-down"
    };
    info(
        rows,
        icon,
        format!("{kind} active | {}", deadline(scene, terms)),
    );
    info(
        rows,
        icon,
        "No raids; drawing a melee weapon ends cooperation",
    );
    if let Some((commodity, summary)) = task_summary(scene, terms) {
        info(rows, Icon::Material(commodity), summary);
    }
    if terms.provisioned() {
        for duty in [DenDuty::Haul, DenDuty::Forage] {
            offer_row(scene, rows, icon, AgreementAction::Duty(duty));
        }
        supply_row(scene, rows, icon);
    }
    rows.push(choice(
        "End agreement | no refund".to_owned(),
        icon,
        Choice::End(terms),
    ));
}

pub(super) fn append_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let (reg, state) = (&scene.registries, &scene.state);
    let icon = Icon::Material(CommodityKey::new(
        deep_hearth::content::MATERIAL_BERRIES,
        deep_hearth::content::FORM_FOOD,
    ));
    if let Some(terms) = available_den_passage(reg, state) {
        active_rows(scene, rows, terms);
        return;
    }
    if available_nearby_kobold_scouts(reg, state).next().is_none() {
        return;
    }
    info(
        rows,
        icon,
        "Den offers: drop fresh food at den, step aside, empty hand",
    );
    for operation in [
        AgreementAction::Passage,
        AgreementAction::Haul,
        AgreementAction::Forage,
        AgreementAction::Provision,
    ] {
        offer_row(scene, rows, icon, operation);
    }
    info(
        rows,
        icon,
        "Renewable provisions need food for future meals and den water",
    );
}
