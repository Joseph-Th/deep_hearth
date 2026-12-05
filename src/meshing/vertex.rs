//! Surface-shader vertex encoding shared by terrain and vegetation meshes.

/// The eight triangles in a nine-vertex terrain patch, also used by ground scatter.
pub(super) const PATCH_TRIANGLES: [[usize; 3]; 8] = [
    [0, 4, 8],
    [0, 8, 7],
    [4, 1, 5],
    [4, 5, 8],
    [8, 5, 2],
    [8, 2, 6],
    [7, 8, 6],
    [7, 6, 3],
];

/// Bytes per encoded [`SurfaceVertex`], matching the surface vertex buffer layout.
pub const SURFACE_VERTEX_STRIDE: usize = 72;

/// Byte offsets of surface vertex locations 0 through 6 inside one encoded vertex.
pub const SURFACE_VERTEX_OFFSETS: [usize; 7] = [0, 12, 28, 44, 48, 64, 68];

/// One vertex in the surface-shader layout documented by `assets/shaders/README.md`.
///
/// Positions are relative to the caller's integer render origin so large world coordinates keep
/// full `f32` precision near the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceVertex {
    position: [f32; 3],
    uv_light: [f32; 4],
    normal_ao: [f32; 4],
    texture_key: u32,
    tint: [f32; 4],
    secondary_texture_key: u32,
    secondary_weight: f32,
}

impl SurfaceVertex {
    #[must_use]
    pub(super) const fn new(
        position: [f32; 3],
        uv: [f32; 2],
        light: [f32; 2],
        normal: [f32; 3],
        ambient_occlusion: f32,
        texture_key: u32,
        tint: [f32; 4],
    ) -> Self {
        Self {
            position,
            uv_light: [uv[0], uv[1], light[0], light[1]],
            normal_ao: [normal[0], normal[1], normal[2], ambient_occlusion],
            texture_key,
            tint,
            secondary_texture_key: texture_key,
            secondary_weight: 0.0,
        }
    }

    /// Reserved material key for opaque vertex-colored presentation geometry.
    pub(super) const fn colored(
        position: [f32; 3],
        normal: [f32; 3],
        color: [f32; 3],
        light: f32,
    ) -> Self {
        Self::new(
            position,
            [0.0; 2],
            [light, 0.0],
            normal,
            1.0,
            u32::MAX,
            [color[0], color[1], color[2], 1.0],
        )
    }

    /// Equal keys and a negative weight encode living foliage and regional wind.
    pub(super) fn with_wind(mut self, wind: super::wind::Wind, compliance: f32) -> Self {
        self.secondary_weight = wind.marker(compliance);
        self
    }

    pub(super) const fn with_blend(mut self, key: u32, weight: f32) -> Self {
        self.secondary_texture_key = key;
        self.secondary_weight = weight;
        self
    }

    #[must_use]
    pub const fn secondary_texture_key(&self) -> u32 {
        self.secondary_texture_key
    }

    #[must_use]
    pub const fn secondary_weight(&self) -> f32 {
        self.secondary_weight
    }

    #[must_use]
    pub const fn position(&self) -> [f32; 3] {
        self.position
    }

    /// Authored UV in block units, or soil fraction and moisture for natural terrain.
    #[must_use]
    pub const fn uv(&self) -> [f32; 2] {
        [self.uv_light[0], self.uv_light[1]]
    }

    /// Normalized sky and block light.
    #[must_use]
    pub const fn light(&self) -> [f32; 2] {
        [self.uv_light[2], self.uv_light[3]]
    }

    #[must_use]
    pub const fn normal(&self) -> [f32; 3] {
        [self.normal_ao[0], self.normal_ao[1], self.normal_ao[2]]
    }

    #[must_use]
    pub const fn ambient_occlusion(&self) -> f32 {
        self.normal_ao[3]
    }

    #[must_use]
    pub const fn texture_key(&self) -> u32 {
        self.texture_key
    }

    #[must_use]
    pub const fn tint(&self) -> [f32; 4] {
        self.tint
    }

    fn write_le_bytes(&self, out: &mut Vec<u8>) {
        let floats = self
            .position
            .iter()
            .chain(&self.uv_light)
            .chain(&self.normal_ao);
        for value in floats {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.texture_key.to_le_bytes());
        for value in &self.tint {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.secondary_texture_key.to_le_bytes());
        out.extend_from_slice(&self.secondary_weight.to_le_bytes());
    }
}

/// Indexed triangle list for one surface pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceMesh {
    vertices: Vec<SurfaceVertex>,
    indices: Vec<u32>,
    moving_parts: Vec<super::motion::MovingPart>,
}

impl SurfaceMesh {
    #[must_use]
    pub fn vertices(&self) -> &[SurfaceVertex] {
        &self.vertices
    }

    #[must_use]
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Little-endian vertex upload bytes in [`SURFACE_VERTEX_STRIDE`] records.
    #[must_use]
    pub fn vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * SURFACE_VERTEX_STRIDE);
        for vertex in &self.vertices {
            vertex.write_le_bytes(&mut bytes);
        }
        bytes
    }

    /// Whether the adapter needs to update this mesh's vertices each frame.
    #[must_use]
    pub fn is_animated(&self) -> bool {
        !self.moving_parts.is_empty()
    }

    /// Conservative additional extent for all authored part motions.
    #[must_use]
    pub fn motion_padding(&self) -> f32 {
        self.moving_parts
            .iter()
            .map(|part| part.padding(&self.vertices))
            .fold(0.0, f32::max)
    }

    /// Encode the same posed vertices for the color and shadow passes.
    #[must_use]
    pub fn posed_vertex_bytes(&self, seconds: f32) -> Vec<u8> {
        if !self.is_animated() || seconds == 0.0 || !seconds.is_finite() {
            return self.vertex_bytes();
        }
        let mut vertices = self.vertices.clone();
        for part in &self.moving_parts {
            let transform = part.transform(seconds);
            for vertex in &mut vertices[part.vertices.clone()] {
                let (position, normal) = transform(vertex.position(), vertex.normal());
                vertex.position = position;
                vertex.normal_ao[..3].copy_from_slice(&normal);
            }
        }
        let mut bytes = Vec::with_capacity(vertices.len() * SURFACE_VERTEX_STRIDE);
        for vertex in &vertices {
            vertex.write_le_bytes(&mut bytes);
        }
        bytes
    }

    pub(super) fn add_motion(&mut self, part: super::motion::MovingPart) {
        debug_assert!(part.vertices.end <= self.vertices.len());
        debug_assert!(
            self.moving_parts
                .iter()
                .all(|other| other.vertices.end <= part.vertices.start)
        );
        if !part.vertices.is_empty() {
            self.moving_parts.push(part);
        }
    }

    /// Little-endian `u32` index upload bytes.
    #[must_use]
    pub fn index_bytes(&self) -> Vec<u8> {
        self.indices
            .iter()
            .flat_map(|index| index.to_le_bytes())
            .collect()
    }

    /// Only the interior vertex of a natural patch may be lowered for a spring.
    /// Its shared perimeter and triangulation are unchanged.
    pub(super) fn shape_spring_center(&mut self, index: usize, height: f32, wet: bool) {
        let center = &mut self.vertices[index];
        center.position[1] = height;
        center.normal_ao[..3].copy_from_slice(&[0.0, 1.0, 0.0]);
        if wet {
            center.tint = [0.55, 0.66, 0.62, 1.0];
        }
    }

    /// Lay an upright local display model flat at its actual stationary site.
    /// Rotate normals with positions and rest the lowest vertex on the floor.
    pub(super) fn place_flat(&mut self, anchor: [f32; 3]) {
        if self.vertices.is_empty() {
            return;
        }
        let rotate = |p: [f32; 3]| [p[0], -p[2], p[1]];
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for v in &mut self.vertices {
            v.position = rotate(v.position);
            let n = rotate(v.normal());
            v.normal_ao[..3].copy_from_slice(&n);
            for axis in 0..3 {
                min[axis] = min[axis].min(v.position[axis]);
                max[axis] = max[axis].max(v.position[axis]);
            }
        }
        let center = [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5];
        for v in &mut self.vertices {
            for i in 0..3 {
                v.position[i] += anchor[i] - center[i];
            }
        }
    }

    /// Presentation-only rigid or uniformly scaled model transform.
    pub(super) fn map_geometry(
        &mut self,
        mut transform: impl FnMut([f32; 3], [f32; 3]) -> ([f32; 3], [f32; 3]),
    ) {
        for vertex in &mut self.vertices {
            let (position, normal) = transform(vertex.position(), vertex.normal());
            vertex.position = position;
            vertex.normal_ao[..3].copy_from_slice(&normal);
        }
    }

    pub(super) fn append(&mut self, other: Self) {
        let base = u32::try_from(self.vertices.len()).expect("bounded surface mesh");
        self.vertices.extend(other.vertices);
        self.moving_parts
            .extend(other.moving_parts.into_iter().map(|mut part| {
                part.vertices.start += base as usize;
                part.vertices.end += base as usize;
                part
            }));
        self.indices
            .extend(other.indices.into_iter().map(|i| i + base));
    }

    pub(super) fn push_triangle(&mut self, vertices: [SurfaceVertex; 3]) {
        let base = u32::try_from(self.vertices.len()).expect("bounded surface mesh");
        self.vertices.extend(vertices);
        self.indices.extend([base, base + 1, base + 2]);
    }

    pub(super) fn push_double_quad(&mut self, vertices: [SurfaceVertex; 4]) {
        self.push_quad(vertices, false);
        let base = u32::try_from(self.vertices.len() - 4).expect("bounded surface mesh");
        self.indices
            .extend([base, base + 2, base + 1, base, base + 3, base + 2]);
    }

    /// Appends a curved natural face with four shared corners, four shared edge
    /// midpoints and one interior point. Each quadrant is independently triangulated.
    pub(super) fn push_patch(&mut self, vertices: [SurfaceVertex; 9]) {
        let base = u32::try_from(self.vertices.len())
            .unwrap_or_else(|_| unreachable!("one bounded mesh cannot exceed u32 vertices"));
        self.vertices.extend_from_slice(&vertices);
        for triangle in PATCH_TRIANGLES {
            self.indices
                .extend(triangle.map(|index| base + index as u32));
        }
    }

    /// Two adjacent quads sharing their central fold. Vertex order is the
    /// six perimeter points, with the fold between indices 1 and 4.
    pub(super) fn push_folded_quad(&mut self, corners: [SurfaceVertex; 6]) {
        let base = u32::try_from(self.vertices.len()).expect("bounded surface mesh");
        self.vertices.extend_from_slice(&corners);
        self.indices
            .extend([0, 1, 4, 0, 4, 5, 1, 2, 3, 1, 3, 4].map(|i| base + i));
    }

    /// Appends one counter-clockwise quad. `split_odd` triangulates across corners 1 and 3,
    /// which keeps anisotropic corner occlusion from creasing along the wrong diagonal.
    pub(super) fn push_quad(&mut self, corners: [SurfaceVertex; 4], split_odd: bool) {
        let base = u32::try_from(self.vertices.len())
            .unwrap_or_else(|_| unreachable!("one bounded mesh cannot exceed u32 vertices"));
        self.vertices.extend_from_slice(&corners);
        let order: [u32; 6] = if split_odd {
            [1, 2, 3, 1, 3, 0]
        } else {
            [0, 1, 2, 0, 2, 3]
        };
        self.indices
            .extend(order.iter().map(|offset| base + offset));
    }
}

/// Opaque, alpha-tested and water geometry; the passes differ in depth, blending and shadow routing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SectionMesh {
    opaque: SurfaceMesh,
    cutout: SurfaceMesh,
    pub(super) water: SurfaceMesh,
}

impl SectionMesh {
    #[must_use]
    pub const fn opaque(&self) -> &SurfaceMesh {
        &self.opaque
    }

    /// Alpha-tested, double-sided geometry that casts shadows through the cutout pass.
    #[must_use]
    pub const fn cutout(&self) -> &SurfaceMesh {
        &self.cutout
    }

    /// Shallow natural water, rendered after the opaque scene without casting shadows.
    #[must_use]
    pub const fn water(&self) -> &SurfaceMesh {
        &self.water
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.opaque.is_empty() && self.cutout.is_empty() && self.water.is_empty()
    }

    pub(super) fn pass_mut(&mut self, cutout: bool) -> &mut SurfaceMesh {
        if cutout {
            &mut self.cutout
        } else {
            &mut self.opaque
        }
    }
}
