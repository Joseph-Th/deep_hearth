//! Read-only projection of the non-equipment world owners into actual models.

use super::infrastructure::{energy_motion_speed, pigment};
use super::machine_parts::cylinder;
use super::model::{Model, P, Paint};
use super::model_scene::{ModelInput, ModelKey, ObservedModel, relative};
use super::vertex::SectionMesh;
use crate::content::*;
use crate::core::state::AppState;
use crate::material::MaterialId;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::{StructuralElementRecord, StructuralLifecycle, StructuralProfileId};
use crate::surface::SurfaceResourceKind;
use crate::texture::BakedTextureArray;
use crate::world::{ChunkCoord, has_open_sky};

pub(super) struct Projection<'a> {
    pub registries: &'a Registries,
    pub state: &'a AppState,
    pub chunks: &'a [ChunkCoord],
    pub origin: VoxelCoord,
}

impl Projection<'_> {
    pub(super) fn site(&self, p: VoxelCoord) -> (P, f32) {
        let [x, y, z] = relative(p, self.origin);
        let light = if has_open_sky(self.registries, self.state, p) {
            1.0
        } else {
            0.0
        };
        ([x + 0.5, y, z + 0.5], light)
    }

    fn stockpiles(&self, models: &mut Vec<ObservedModel>) {
        for (id, p) in self
            .state
            .logistics()
            .stockpile_locations_in_chunks(self.chunks)
        {
            let Some(record) = self.state.inventory().get_stockpile(id) else {
                continue;
            };
            let (anchor, light) = self.site(p);
            if let Some(enclosure) = record.enclosure() {
                models.push((
                    ModelKey::Storage(id),
                    ModelInput::Storage {
                        definition: enclosure.definition(),
                        anchor,
                        light,
                    },
                ));
                // Closed enclosures deliberately do not reveal their contents.
                if enclosure.definition() != STORAGE_CLAY_LINED_SPOIL_BAY
                    && enclosure.definition() != STORAGE_PRIMITIVE_FUELWOOD_RACK
                {
                    continue;
                }
            }
            // Open piles retain actual commodity identity. Limit the display to
            // the four largest constituents; no empty or fictional piles.
            let mut contents: Vec<_> = record.contents().collect();
            contents.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            for (i, (key, mass)) in contents.into_iter().take(4).enumerate() {
                let mut at = anchor;
                at[0] += (i % 2) as f32 * 0.25 - 0.125;
                at[2] += (i / 2) as f32 * 0.25 - 0.125;
                at[1] += match record.enclosure().map(|e| e.definition()) {
                    Some(STORAGE_CLAY_LINED_SPOIL_BAY) => 0.12,
                    Some(STORAGE_PRIMITIVE_FUELWOOD_RACK) => 0.17,
                    _ => 0.0,
                };
                models.push((
                    ModelKey::StockpileCommodity(id, i),
                    ModelInput::Commodity {
                        key,
                        mass,
                        anchor: at,
                        yaw: i as f32 * 1.4,
                        light,
                    },
                ));
            }
        }
    }

    fn utilities(&self, models: &mut Vec<ObservedModel>) {
        for (id, p) in self
            .state
            .logistics()
            .energy_store_locations_in_chunks(self.chunks)
        {
            let Some(record) = self.state.energy().get_store(id) else {
                continue;
            };
            let (anchor, light) = self.site(p);
            // Energy stores expose charge, not measured RPM. The square-root
            // fraction is a visual speed convention for mechanical flywheels.
            let speed = self
                .registries
                .energy()
                .get_store(record.definition())
                .map_or(0.0, |d| {
                    let capacity = d.capacity().nanojoules() as f64;
                    if capacity > 0.0 {
                        ((record.stored().nanojoules() as f64 / capacity)
                            .clamp(0.0, 1.0)
                            .sqrt() as f32)
                            * 1.8
                    } else {
                        0.0
                    }
                });
            models.push((
                ModelKey::Energy(id),
                ModelInput::Energy {
                    definition: record.definition(),
                    anchor,
                    light,
                    charged: !record.stored().is_zero(),
                    speed: energy_motion_speed(record.definition(), speed),
                },
            ));
        }
        for (id, p) in self
            .state
            .logistics()
            .fluid_store_locations_in_chunks(self.chunks)
        {
            if self.state.fluid().is_natural_spring(id) {
                continue;
            }
            let Some(record) = self.state.fluid().get_store(id) else {
                continue;
            };
            let (anchor, light) = self.site(p);
            let cap = record.capacity().microliters() as f32;
            let fill = record.stored_volume().microliters() as f32 / cap.max(1.0);
            models.push((
                ModelKey::Vessel(id),
                ModelInput::Vessel {
                    anchor,
                    light,
                    capacity: cap / 1_000_000_000.0,
                    fill,
                },
            ));
        }
    }

    fn resources(&self, models: &mut Vec<ObservedModel>) {
        for &chunk in self.chunks {
            for record in self.state.surface().available_resources_in_chunk(chunk) {
                let key = record.commodity();
                // The landscape pass already projects these rooted opportunities.
                if record.kind() == SurfaceResourceKind::Opportunity
                    && matches!(
                        key.material(),
                        MATERIAL_BERRIES
                            | MATERIAL_WILD_NUTS
                            | MATERIAL_WILD_TUBERS
                            | MATERIAL_EDIBLE_FUNGI
                            | MATERIAL_GRAIN
                            | MATERIAL_LEGUMES
                    )
                {
                    continue;
                }
                let (mut anchor, light) = self.site(record.position());
                let id = record.id().value();
                let yaw = (id.wrapping_mul(137) % 360) as f32 * std::f32::consts::PI / 180.0;
                if record.kind() == SurfaceResourceKind::Drop {
                    anchor[0] += 0.13 * yaw.cos();
                    anchor[2] += 0.13 * yaw.sin();
                }
                models.push((
                    ModelKey::Resource(record.id()),
                    ModelInput::Commodity {
                        key,
                        mass: record.remaining_mass(),
                        anchor,
                        yaw,
                        light,
                    },
                ));
            }
        }
    }

    fn structures(&self, models: &mut Vec<ObservedModel>) {
        for member in self.state.structures().elements_in_chunks(self.chunks) {
            if member.embodied_material().is_empty() {
                continue;
            }
            let bounds = member.bounds();
            let (lo, hi) = (bounds.min(), bounds.max_exclusive());
            let a = relative(lo, self.origin);
            // Compute extent before casting; subtracting large f32 positions
            // would erase the member's represented thickness.
            let size = relative(hi, lo);
            let (_, light) = self.site(lo);
            models.push((
                ModelKey::Structure(member.id()),
                ModelInput::Structure {
                    appearance: StructureAppearance::observe(member),
                    anchor: a,
                    size,
                    light,
                },
            ));
        }
    }

    pub(super) fn append(&self, models: &mut Vec<ObservedModel>) {
        self.structures(models);
        self.stockpiles(models);
        self.utilities(models);
        self.resources(models);
    }
}

fn material_paint(textures: &BakedTextureArray, id: MaterialId) -> Paint {
    match id {
        MATERIAL_WOOD => pigment(textures, TEXTURE_WOOD_SIDE),
        MATERIAL_STONE | MATERIAL_FLINT => pigment(textures, TEXTURE_STONE),
        MATERIAL_CLAY => pigment(textures, TEXTURE_CLAY_EARTH),
        MATERIAL_COPPER => pigment(textures, TEXTURE_COPPER_HAMMERED),
        _ => pigment(textures, TEXTURE_WORKING_METAL),
    }
}

fn beam(m: &mut Model, size: P, length: f32, section: f32, paint: Paint, cracked: bool) {
    // Ordinary posts are one-voxel upright members; longer prisms follow
    // the longest represented bound. Square cross section is a visual
    // convention for the scalar physical cross-sectional area.
    let axis = if size[1] >= size[0] && size[1] >= size[2] {
        1
    } else if size[0] >= size[2] {
        0
    } else {
        2
    };
    let mut center = size.map(|v| v * 0.5);
    let radius = (section.sqrt() * 0.5).max(0.003);
    let mut half = [radius; 3];
    half[axis] = (length * 0.5).min(size[axis] * 0.5);
    if axis == 1 {
        center[1] = half[1];
    }
    if cracked {
        let mut a = center;
        let mut b = center;
        a[axis] -= half[axis] * 0.51;
        b[axis] += half[axis] * 0.51;
        let mut piece = half;
        piece[axis] *= 0.48;
        m.box_part(a, piece, paint.tint(0.78));
        m.box_part(b, piece, paint);
    } else {
        m.box_part(center, half, paint);
    }
}

fn cover(m: &mut Model, size: P, thickness: f32, paint: Paint, cracked: bool) {
    let count = (size[0] / 0.18).ceil().clamp(1.0, 64.0) as usize;
    let width = size[0] / count as f32;
    let half = thickness * 0.5;
    for i in 0..count {
        let x = width * (i as f32 + 0.5);
        let gap = if cracked && i == count / 2 {
            width * 0.15
        } else {
            width * 0.004
        };
        m.box_part(
            [x, half, size[2] * 0.5],
            [width * 0.5 - gap, half, size[2] * 0.5],
            paint.tint(0.87 + (i % 4) as f32 * 0.045),
        );
    }
}

fn roller(m: &mut Model, size: P, paint: Paint, section: f32, cracked: bool, disengaged: bool) {
    // The runtime has no persisted axis. Show a single roller in a
    // neutral display orientation; do not invent a connected shaft path.
    let r = (section / std::f32::consts::PI).sqrt().max(0.005);
    let c = [size[0] * 0.5, r + 0.01, size[2] * 0.5];
    let mut a = c;
    let mut b = c;
    if disengaged {
        // Rotate the same one-metre roller away from the display axis.
        // This depicts disengagement, not a persisted world-space shaft axis.
        let half = size[0] * std::f32::consts::FRAC_1_SQRT_2 * 0.5;
        a[0] -= half;
        a[2] -= half;
        b[0] += half;
        b[2] += half;
    } else {
        a[0] = 0.0;
        b[0] = size[0];
    }
    cylinder(m, a, b, r, if cracked { paint.tint(0.65) } else { paint });
}

fn conductor(m: &mut Model, size: P, paint: Paint, cracked: bool, isolated: bool) {
    // Stylized four-sided contact terminal. These are physical connection
    // faces, not an assertion that current is flowing or a voltage diagram.
    let center = [size[0] * 0.5, 0.035, size[2] * 0.5];
    let contact = if cracked { paint.tint(0.65) } else { paint };
    if !cracked && !isolated {
        m.box_part(center, [0.09, 0.028, 0.09], contact);
    }
    if !cracked {
        // Visible contact bridge: horizontal when connected, raised when open.
        let base = [center[0] + 0.15, center[1], center[2]];
        m.box_part(base, [0.035, 0.025, 0.055], contact.tint(0.7));
        let tip = if isolated {
            [base[0] - 0.04, base[1] + 0.19, base[2]]
        } else {
            [center[0] - 0.10, center[1] + 0.035, center[2]]
        };
        cylinder(m, base, tip, 0.025, contact);
        m.box_part(tip, [0.035; 3], contact.tint(0.7));
    }
    for axis in [0, 2] {
        let transverse = 2 - axis;
        for end in [0.0, size[axis]] {
            let mut a = center;
            let mut b = center;
            a[axis] = end;
            b[axis] +=
                if end == 0.0 { -1.0 } else { 1.0 } * if cracked || isolated { 0.17 } else { 0.05 };
            for offset in [-0.047, 0.047] {
                a[transverse] = center[transverse] + offset;
                b[transverse] = a[transverse];
                cylinder(m, a, b, 0.014, contact);
            }
        }
    }
}

/// Exposed wooden 1:1 coupling with a neutral four-port orientation.
fn geared_junction(m: &mut Model, size: P, paint: Paint, cracked: bool, disengaged: bool) {
    let center = [size[0] * 0.5, 0.21, size[2] * 0.5];
    let paint = if cracked { paint.tint(0.65) } else { paint };
    m.box_part(
        [center[0], 0.035, center[2]],
        [0.23, 0.035, 0.23],
        paint.tint(0.8),
    );
    for (axis, offset) in [(0, -0.12), (2, 0.12)] {
        let transverse = 2 - axis;
        let mut a = center;
        let mut b = center;
        a[axis] = 0.0;
        b[axis] = size[axis];
        if cracked {
            let mut inner = center;
            inner[axis] -= 0.08;
            cylinder(m, a, inner, 0.035, paint);
            inner[axis] += 0.16;
            cylinder(m, inner, b, 0.035, paint);
        } else {
            cylinder(m, a, b, 0.035, paint);
        }
        let mut wheel = center;
        wheel[axis] += offset * if disengaged { 2.5 } else { 1.0 };
        a = wheel;
        b = wheel;
        a[axis] -= 0.04;
        b[axis] += 0.04;
        cylinder(m, a, b, 0.145, paint.tint(0.9));
        for tooth in 0..12 {
            let angle = tooth as f32 * std::f32::consts::TAU / 12.0;
            let mut position = wheel;
            position[1] += 0.15 * angle.sin();
            position[transverse] += 0.15 * angle.cos();
            m.box_part(position, [0.028; 3], paint);
        }
    }
}

/// Narrow folded trough in a neutral display orientation, as with rollers.
/// A cracked trough shows a physical gap; no water is invented by rendering.
fn water_channel(m: &mut Model, size: P, paint: Paint, cracked: bool, closed: bool) {
    let ranges = if cracked {
        [(0.0, 0.44), (0.56, 1.0)]
    } else {
        [(0.0, 1.0), (0.0, 0.0)]
    };
    for (start, end) in ranges {
        if end <= start {
            continue;
        }
        let x = size[0] * (start + end) * 0.5;
        let half = size[0] * (end - start) * 0.5;
        let z = size[2] * 0.5;
        m.box_part([x, 0.022, z], [half, 0.009, 0.045], paint.tint(0.8));
        for side in [-1.0, 1.0] {
            m.box_part([x, 0.05, z + side * 0.044], [half, 0.027, 0.008], paint);
        }
    }
    if !cracked {
        let x = size[0] * 0.5;
        let z = size[2] * 0.5;
        // A thin folded flap pivots beside the trough when open.
        let (at, half) = if closed {
            ([x, 0.057, z], [0.009, 0.042, 0.044])
        } else {
            ([x + 0.044, 0.057, z + 0.044], [0.044, 0.042, 0.009])
        };
        m.box_part(at, half, paint.tint(0.62));
    }
}

/// Copy only the facts consumed by structural geometry, not physical loads,
/// material traces, or unrelated lifecycle bookkeeping.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct StructureAppearance {
    material: MaterialId,
    profile: StructuralProfileId,
    cracked: bool,
    length: f32,
    area: f32,
    coupling_disengaged: bool,
    conductor_open: bool,
    channel_closed: bool,
    offsets: Option<[(i64, i64); 2]>,
    cover: bool,
}

impl StructureAppearance {
    fn observe(member: &StructuralElementRecord) -> Self {
        Self {
            material: member.material(),
            profile: member.profile(),
            cracked: member.is_cracked() || member.lifecycle() == StructuralLifecycle::Failed,
            length: member.length().micrometers() as f32 / 1_000_000.0,
            area: member.cross_section().square_millimeters() as f32 / 1_000_000.0,
            coupling_disengaged: member.shaft_coupling_disengaged(),
            conductor_open: member.conductor_switch_open(),
            channel_closed: member.channel_gate_closed(),
            offsets: member.partial_horizontal_offsets(),
            cover: member.geometry().covers_horizontal_footprint(),
        }
    }
}

pub(super) fn structure(
    textures: &BakedTextureArray,
    appearance: StructureAppearance,
    anchor: P,
    size: P,
    light: f32,
) -> SectionMesh {
    let StructureAppearance {
        material,
        profile,
        cracked,
        length,
        area,
        coupling_disengaged,
        conductor_open,
        channel_closed,
        offsets,
        cover: is_cover,
    } = appearance;
    let paint = material_paint(textures, material);
    let mut m = Model::new(anchor, 0.0, [1.0; 3], light);
    if profile == STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING {
        roller(&mut m, size, paint, area, cracked, coupling_disengaged);
    } else if profile == STRUCTURAL_PROFILE_COPPER_CONDUCTOR {
        conductor(&mut m, size, paint, cracked, conductor_open);
    } else if profile == STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION {
        geared_junction(&mut m, size, paint, cracked, coupling_disengaged);
    } else if profile == STRUCTURAL_PROFILE_COPPER_CHANNEL {
        water_channel(&mut m, size, paint, cracked, channel_closed);
    } else if let Some([x, z]) = offsets {
        // Match the authoritative partial collision prism, including its
        // exact center and width. Damage affects appearance, not occupied
        // volume while the member retains its embodied material.
        let center = |(low, high): (i64, i64)| (low + high) as f32 / 2_000_000_000.0;
        let half = |(low, high): (i64, i64)| (high - low) as f32 / 2_000_000_000.0;
        m.box_part(
            [center(x), length * 0.5, center(z)],
            [half(x), length * 0.5, half(z)],
            if cracked { paint.tint(0.65) } else { paint },
        );
    } else if is_cover {
        cover(&mut m, size, length.min(size[1]), paint, cracked);
    } else {
        beam(&mut m, size, length, area, paint, cracked);
    }
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(m.mesh);
    mesh
}

/// Isolated primitives using the same production structural geometry.
pub(super) fn structural_sample(textures: &BakedTextureArray, anchor: P, kind: u8) -> SectionMesh {
    let wood = material_paint(textures, MATERIAL_WOOD);
    let mut m = Model::new(anchor, 0.0, [1.0; 3], 1.0);
    match kind {
        0 => beam(&mut m, [1.0, 1.0, 1.0], 1.0, 0.005, wood, false),
        1 => beam(&mut m, [2.0, 1.0, 1.0], 2.0, 0.005, wood, false),
        2 => cover(&mut m, [1.0, 1.0, 1.0], 0.01, wood, false),
        3 => roller(&mut m, [1.0; 3], wood, 0.0003, false, false),
        4 => beam(&mut m, [1.0; 3], 1.0, 0.005, wood, true),
        5 => conductor(
            &mut m,
            [1.0; 3],
            material_paint(textures, MATERIAL_COPPER),
            false,
            false,
        ),
        9 => conductor(
            &mut m,
            [1.0; 3],
            material_paint(textures, MATERIAL_COPPER),
            false,
            true,
        ),
        6 => geared_junction(&mut m, [1.0; 3], wood, false, false),
        _ => water_channel(
            &mut m,
            [1.0; 3],
            material_paint(textures, MATERIAL_COPPER),
            false,
            kind == 8,
        ),
    }
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(m.mesh);
    mesh
}
