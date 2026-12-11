//! Exact eye-ray contact against the shared authored upright collision footprint.

use std::cmp::Ordering;

use crate::core::state::AppState;
use crate::spatial::{
    CubeFace, NANOMETERS_PER_VOXEL, VIEW_DIRECTION_PARTS_PER_MILLION, ViewDirection, VoxelCoord,
    WorldPoint,
};

/// Unscaled ray parameter: nanometres divided by a direction component
/// in millionths. Cross-products fit i128 even at i64 voxel limits.
#[derive(Clone, Copy)]
struct Parameter {
    numerator: i128,
    denominator: i128,
}

impl Parameter {
    const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    fn compare(self, other: Self) -> Ordering {
        (self.numerator * other.denominator).cmp(&(other.numerator * self.denominator))
    }
}

/// Bounded ray shared by terrain occlusion and precise structural selection.
#[derive(Clone, Copy)]
pub(crate) struct UprightRay {
    origin: [i128; 3],
    components: [i128; 3],
    end: Parameter,
}

#[derive(Clone, Copy)]
pub(crate) struct UprightRayHit {
    entry: Parameter,
    /// No entered face if an invalid or observation-only origin is inside.
    pub(crate) face: Option<CubeFace>,
}

impl UprightRay {
    pub(super) fn new(origin: WorldPoint, direction: ViewDirection, reach: i64) -> Self {
        Self {
            origin: [
                origin.x_nanometers(),
                origin.y_nanometers(),
                origin.z_nanometers(),
            ]
            .map(i128::from),
            components: [
                direction.x_parts_per_million(),
                direction.y_parts_per_million(),
                direction.z_parts_per_million(),
            ]
            .map(i128::from),
            end: Parameter {
                numerator: i128::from(reach),
                denominator: i128::from(VIEW_DIRECTION_PARTS_PER_MILLION),
            },
        }
    }

    /// Closed-face slab intersection. A ray that touches a physical edge
    /// counts as contact, matching tied-boundary terrain occlusion.
    pub(crate) fn hit(self, voxel: VoxelCoord, (low, high): (i64, i64)) -> Option<UprightRayHit> {
        let base = [voxel.x(), voxel.y(), voxel.z()]
            .map(|cell| i128::from(cell) * i128::from(NANOMETERS_PER_VOXEL));
        let lower = [
            base[0] + i128::from(low),
            base[1],
            base[2] + i128::from(low),
        ];
        let upper = [
            base[0] + i128::from(high),
            base[1] + i128::from(NANOMETERS_PER_VOXEL),
            base[2] + i128::from(high),
        ];
        let faces = [
            (CubeFace::West, CubeFace::East),
            (CubeFace::Bottom, CubeFace::Top),
            (CubeFace::North, CubeFace::South),
        ];
        let mut entry = Parameter::ZERO;
        let mut exit = self.end;
        let mut face = None;
        for axis in 0..3 {
            let start = self.origin[axis];
            let component = self.components[axis];
            if component == 0 {
                if !(lower[axis]..=upper[axis]).contains(&start) {
                    return None;
                }
                continue;
            }
            let (near, far, entered) = if component > 0 {
                (lower[axis] - start, upper[axis] - start, faces[axis].0)
            } else {
                (start - upper[axis], start - lower[axis], faces[axis].1)
            };
            let near = Parameter {
                numerator: near,
                denominator: component.abs(),
            };
            let far = Parameter {
                numerator: far,
                denominator: component.abs(),
            };
            let order = near.compare(entry);
            if order == Ordering::Greater || (order == Ordering::Equal && face.is_none()) {
                entry = near;
                face = Some(entered);
            }
            if far.compare(exit) == Ordering::Less {
                exit = far;
            }
            if entry.compare(exit) == Ordering::Greater {
                return None;
            }
        }
        Some(UprightRayHit { entry, face })
    }

    pub(super) fn first_embodied_hit(
        self,
        state: &AppState,
        voxel: VoxelCoord,
    ) -> Option<UprightRayHit> {
        state
            .structures()
            .elements_covering(voxel)
            .filter(|member| !member.embodied_material().is_empty())
            .filter_map(|member| self.hit(voxel, member.upright_horizontal_offsets()?))
            .min_by(|a, b| a.entry.compare(b.entry))
    }
}

#[cfg(test)]
#[path = "uprights_tests.rs"]
mod tests;
