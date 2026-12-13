//! Definition-only ore processing discovery, not runtime admission.

use super::{CraftRow, append_matching, append_providers, info, named_commodity, process_name};
use crate::icons::Icon;
use deep_hearth::Registries;
use deep_hearth::material::{CommodityKey, FormId, ParticleSizeRange};
use deep_hearth::production::ProcessId;
use deep_hearth::registry::ProcessExecutionFamily;

fn form_name(reg: &Registries, form: FormId) -> &str {
    reg.materials()
        .get_form(form)
        .expect("authored form")
        .name()
}

fn form_icon(reg: &Registries, form: FormId) -> Icon {
    Icon::Material(
        reg.materials()
            .commodities()
            .find(|key| key.form() == form)
            .expect("authored feed form"),
    )
}

fn header(reg: &Registries, process: ProcessId, icon: Icon) -> CraftRow {
    use ProcessExecutionFamily::*;
    let route = match reg
        .process_topology(process)
        .expect("authored topology")
        .execution_family()
    {
        ManualComminution | ManualSeparation => "M ore",
        Comminution | Screening | ConstituentSeparation => "O mill",
        _ => unreachable!("not an ore preparation process"),
    };
    info(
        format!(
            "ORE #{}: {} | {route}",
            process.value(),
            process_name(reg, process)
        ),
        icon,
    )
}

fn grain_range(label: &str, range: ParticleSizeRange, icon: Icon) -> CraftRow {
    info(
        format!(
            "  {label}: {}-{} um",
            range.minimum_diameter().micrometers(),
            range.maximum_diameter().micrometers()
        ),
        icon,
    )
}

fn form_rows(reg: &Registries, process: ProcessId, input: FormId, output: FormId) -> Vec<CraftRow> {
    let icon = form_icon(reg, input);
    vec![
        header(reg, process, icon),
        info(format!("  Feed form: {}", form_name(reg, input)), icon),
        info(
            format!("  Output form: {}", form_name(reg, output)),
            form_icon(reg, output),
        ),
        info(
            "  See F1 for material-specific relationships".to_owned(),
            icon,
        ),
    ]
}

fn append_comminution(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    for definition in reg.ore_processing().manual_comminution_definitions() {
        let process = definition.process();
        let icon = form_icon(reg, definition.input_form());
        let mut group = form_rows(
            reg,
            process,
            definition.input_form(),
            definition.output_form(),
        );
        if let Some(range) = definition.input_particle_size_range() {
            group.push(grain_range("Feed grain size", range, icon));
        }
        group.push(grain_range(
            "Output grain size",
            definition.output_particle_size(),
            icon,
        ));
        group.push(info(
            format!(
                "  Hand batch limit: {}g",
                super::grams(definition.max_batch_mass())
            ),
            icon,
        ));
        append_providers(reg, process, icon, &mut group);
        append_matching(rows, group, query);
    }
    for definition in reg.ore_processing().comminution_definitions() {
        let process = definition.process();
        let icon = form_icon(reg, definition.input_form());
        let mut group = form_rows(
            reg,
            process,
            definition.input_form(),
            definition.output_form(),
        );
        if let Some(range) = definition.input_particle_size_range() {
            group.push(grain_range("Feed grain size", range, icon));
        }
        group.push(grain_range(
            "Output grain size",
            definition.output_particle_size(),
            icon,
        ));
        append_providers(reg, process, icon, &mut group);
        append_matching(rows, group, query);
    }
}

fn append_screening(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    for definition in reg.ore_processing().screening_definitions() {
        let process = definition.process();
        let icon = form_icon(reg, definition.input_form());
        let mut group = form_rows(
            reg,
            process,
            definition.input_form(),
            definition.output_form(),
        );
        group.push(info(
            format!("  Aperture: {} um", definition.aperture().micrometers()),
            icon,
        ));
        group.push(info(
            "  Separate undersize and oversize streams | route both".to_owned(),
            icon,
        ));
        append_providers(reg, process, icon, &mut group);
        append_matching(rows, group, query);
    }
}

struct Separation {
    process: ProcessId,
    input: FormId,
    target: CommodityKey,
    residue: FormId,
    recovery_ppm: u32,
    grain_size: Option<ParticleSizeRange>,
    required_host: Option<deep_hearth::material::MaterialId>,
}

impl Separation {
    fn rows(self, reg: &Registries) -> Vec<CraftRow> {
        let icon = Icon::Material(self.target);
        let name = reg
            .materials()
            .get_material(self.target.material())
            .expect("authored target")
            .name();
        let feed = if let Some(host) = self.required_host {
            let feed = named_commodity(reg, CommodityKey::new(host, self.input));
            if host == self.target.material() {
                feed.to_owned()
            } else {
                format!("{feed} containing {name}")
            }
        } else {
            format!("{} containing {name}", form_name(reg, self.input))
        };
        let mut rows = vec![
            header(reg, self.process, icon),
            info(format!("  Feed: {feed}"), icon),
            info(
                format!("  Product: {}", named_commodity(reg, self.target)),
                icon,
            ),
            info(
                format!("  Residue form: {}", form_name(reg, self.residue)),
                icon,
            ),
            info(
                format!(
                    "  Recovery: {} ppm of target constituent, not feed mass",
                    self.recovery_ppm
                ),
                icon,
            ),
        ];
        if let Some(range) = self.grain_size {
            rows.push(grain_range("Feed grain size", range, icon));
        }
        append_providers(reg, self.process, icon, &mut rows);
        rows
    }
}

fn append_separation(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    for definition in reg
        .ore_processing()
        .manual_constituent_separation_definitions()
    {
        let group = Separation {
            process: definition.process(),
            input: definition.input_form(),
            target: CommodityKey::new(
                definition.target_material(),
                definition.target_output_form(),
            ),
            residue: definition.residue_output_form(),
            recovery_ppm: definition.target_recovery_ppm(),
            grain_size: Some(definition.input_particle_size_range()),
            required_host: Some(definition.input_host()),
        }
        .rows(reg);
        append_matching(rows, group, query);
    }
    for definition in reg.ore_processing().constituent_separation_definitions() {
        let group = Separation {
            process: definition.process(),
            input: definition.input_form(),
            target: CommodityKey::new(
                definition.target_material(),
                definition.target_output_form(),
            ),
            residue: definition.residue_output_form(),
            recovery_ppm: definition.target_recovery_ppm(),
            grain_size: definition.input_particle_size_range(),
            required_host: definition
                .requires_target_host()
                .then_some(definition.target_material()),
        }
        .rows(reg);
        append_matching(rows, group, query);
    }
}

pub(super) fn append_rows(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    append_comminution(reg, query, rows);
    append_screening(reg, query, rows);
    append_separation(reg, query, rows);
}
