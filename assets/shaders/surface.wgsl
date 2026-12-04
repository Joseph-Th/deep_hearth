const DH_SURFACE_TILE_SIZE: u32 = 16u;
const DH_SURFACE_MAX_LIGHTS_PER_TILE: u32 = 32u;

struct SurfaceFrame {
    view_projection: mat4x4<f32>,
    shadow_view_projection: mat4x4<f32>,
    camera_position_time: vec4<f32>,
    sun_direction_intensity: vec4<f32>,
    sun_color: vec4<f32>,
    sky_color: vec4<f32>,
    fog_color_density: vec4<f32>,
    fog_height_distance: vec4<f32>,
    viewport_size_inverse: vec4<f32>,
    light_grid: vec4<u32>,
    terrain_origin: vec4<f32>,
}

struct SurfaceVertexInput {
    @location(0) world_position: vec3<f32>,
    @location(1) uv_light: vec4<f32>,
    @location(2) normal_ao: vec4<f32>,
    @location(3) texture_key: u32,
    @location(4) tint: vec4<f32>,
    @location(5) secondary_texture_key: u32,
    @location(6) secondary_weight: f32,
}

struct SurfaceVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal_ao: vec4<f32>,
    @location(3) light: vec2<f32>,
    @location(4) @interpolate(flat) texture_key: u32,
    @location(5) tint: vec4<f32>,
    @location(6) shadow_position: vec4<f32>,
    @location(7) @interpolate(flat) secondary_texture_key: u32,
    @location(8) secondary_weight: f32,
}

@group(0) @binding(0) var<uniform> surface_frame: SurfaceFrame;
@group(0) @binding(1) var surface_shadow_map: texture_depth_2d;
@group(0) @binding(2) var surface_shadow_sampler: sampler_comparison;
@group(1) @binding(0) var surface_indexed_textures: texture_2d_array<u32>;
@group(1) @binding(1) var surface_palette_rows: texture_2d<u32>;
@group(1) @binding(2) var surface_palette_colors: texture_2d<f32>;
@group(2) @binding(0) var<storage, read> surface_point_lights: array<DhPointLight>;
@group(2) @binding(1) var<storage, read> surface_tile_light_counts: array<u32>;
@group(2) @binding(2) var<storage, read> surface_tile_light_indices: array<u32>;

@vertex
fn surface_vs(input: SurfaceVertexInput) -> SurfaceVertexOutput {
    var output: SurfaceVertexOutput;
    let world_position = vec4<f32>(input.world_position, 1.0);
    output.position = surface_frame.view_projection * world_position;
    output.world_position = input.world_position;
    output.uv = input.uv_light.xy;
    output.normal_ao = input.normal_ao;
    output.light = input.uv_light.zw;
    output.texture_key = input.texture_key;
    output.tint = input.tint;
    output.secondary_texture_key = input.secondary_texture_key;
    output.secondary_weight = input.secondary_weight;
    output.shadow_position = surface_frame.shadow_view_projection * world_position;
    return output;
}

fn surface_palette_sample(uv: vec2<f32>, mip_level: i32, texture_key: u32, shade_delta: i32) -> vec4<f32> {
    let layer = i32(texture_key & 0xffffu);
    let palette_row = i32(texture_key >> 16u);
    let texel_coordinate = dh_indexed_texture_coordinate(uv, mip_level);
    let packed = textureLoad(
        surface_indexed_textures,
        texel_coordinate,
        layer,
        mip_level,
    ).x;
    let palette_slot = i32(packed >> 4u);
    let original_shade = i32(packed & 15u);
    let shade = clamp(original_shade + shade_delta, 0, 15);
    let ramp = textureLoad(
        surface_palette_rows,
        vec2<i32>(palette_slot, palette_row),
        0,
    ).x;
    let lit_color = textureLoad(
        surface_palette_colors,
        vec2<i32>(shade, i32(ramp)),
        0,
    );
    // Light changes pigment, not material coverage. The shadow pass samples
    // the original shade, so keep that alpha for cutouts and translucent ramps.
    if (shade == original_shade) {
        return lit_color;
    }
    let original_color = textureLoad(
        surface_palette_colors,
        vec2<i32>(original_shade, i32(ramp)),
        0,
    );
    // A palette shade representing a hole must not donate its RGB to an
    // opaque texel (or vice versa). Keep the source pigment at alpha edges.
    let rgb = select(lit_color.rgb, original_color.rgb, lit_color.a != original_color.a);
    return vec4<f32>(rgb, original_color.a);
}

// Integer hashing, rather than a repeated image or sine-wave pattern. The
// 1024-metre domain is shared by every octave and stable under render rebasing.
fn terrain_hash(cell: vec3<i32>, period: vec3<u32>) -> f32 {
    let wrapped = bitcast<vec3<u32>>(cell) & (period - vec3<u32>(1u));
    var h = wrapped.x * 0x9e3779b9u ^ wrapped.y * 0x85ebca6bu ^ wrapped.z * 0xc2b2ae35u;
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    h ^= h >> 16u;
    return f32(h >> 8u) * (1.0 / 16777215.0);
}

// Analytic gradient of a smoothly interpolated 3D field. Subpixel frequencies
// fade out instead of crawling or aliasing when seen at a distance.
fn terrain_noise(p: vec3<f32>, frequency: vec3<f32>, phase: vec3<f32>, footprint: f32) -> vec4<f32> {
    let fade = 1.0 - smoothstep(0.30, 0.85, footprint * max(frequency.x, max(frequency.y, frequency.z)));
    if (fade <= 0.0) {
        return vec4<f32>(0.5, 0.0, 0.0, 0.0);
    }
    let q = p * frequency + phase;
    let cell = vec3<i32>(floor(q));
    let period = vec3<u32>(frequency * 1024.0);
    let f = fract(q);
    let t = f * f * (3.0 - 2.0 * f);
    let dt = 6.0 * f * (1.0 - f);
    let a = terrain_hash(cell, period);
    let b = terrain_hash(cell + vec3<i32>(1, 0, 0), period);
    let c = terrain_hash(cell + vec3<i32>(0, 1, 0), period);
    let d = terrain_hash(cell + vec3<i32>(1, 1, 0), period);
    let e = terrain_hash(cell + vec3<i32>(0, 0, 1), period);
    let g = terrain_hash(cell + vec3<i32>(1, 0, 1), period);
    let h = terrain_hash(cell + vec3<i32>(0, 1, 1), period);
    let i = terrain_hash(cell + vec3<i32>(1, 1, 1), period);
    let lo = mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
    let hi = mix(mix(e, g, t.x), mix(h, i, t.x), t.y);
    let grad = vec3<f32>(
        mix(mix(b - a, d - c, t.y), mix(g - e, i - h, t.y), t.z),
        mix(mix(c - a, d - b, t.x), mix(h - e, i - g, t.x), t.z),
        hi - lo,
    ) * dt * frequency;
    return vec4<f32>(mix(0.5, mix(lo, hi, t.z), fade), grad * fade);
}

struct TerrainPigment {
    color: vec3<f32>,
    gradient: vec3<f32>,
}

// Material relief is volumetric and independent of face orientation. Soil
// has humus, clods, grit and patchy moss; stone has irregular mineral masses,
// branching fracture traces, chips and pits. No terrain UV tile is sampled.
fn terrain_pigment(p: vec3<f32>, normal: vec3<f32>, soil: f32, moisture: f32, footprint: f32) -> TerrainPigment {
    let broad = terrain_noise(p, vec3<f32>(0.25), vec3<f32>(11.3, 2.8, 7.6), footprint);
    let mottle = terrain_noise(p, vec3<f32>(1.0), vec3<f32>(4.8, 17.2, 31.5), footprint);
    let clod = terrain_noise(p, vec3<f32>(8.0), vec3<f32>(19.7, 23.1, 5.8), footprint);
    let mass = terrain_noise(p, vec3<f32>(2.0), vec3<f32>(41.2, 6.3, 9.1), footprint);
    let warp = vec3<f32>(mottle.x - 0.5, broad.x - 0.5, mass.x - 0.5) * 0.29;
    let fault = terrain_noise(p + warp, vec3<f32>(2.0, 4.0, 2.0), vec3<f32>(7.3, 18.6, 42.2), footprint);
    let chip = terrain_noise(p, vec3<f32>(16.0), vec3<f32>(37.1, 5.3, 10.9), footprint);
    let grit = terrain_noise(p, vec3<f32>(64.0), vec3<f32>(2.7, 29.4, 8.1), footprint);
    let dust = terrain_noise(p, vec3<f32>(128.0), vec3<f32>(13.4, 1.5, 39.7), footprint);

    // Break up the material boundary locally, without changing the actual soil
    // fraction at a pure soil or rock corner.
    let cover = smoothstep(0.17, 0.83, soil + (mottle.x - 0.5) * 1.65 * soil * (1.0 - soil));
    let damp = clamp(moisture * 0.80 + (broad.x - 0.5) * 0.35, 0.0, 1.0);
    let dry_earth = vec3<f32>(0.26, 0.169, 0.092);
    let wet_earth = vec3<f32>(0.105, 0.064, 0.039);
    var earth = mix(dry_earth, wet_earth, damp);
    let clump = 0.53 + clod.x * 0.70 + chip.x * 0.30;
    earth *= clump * (0.78 + mottle.x * 0.44);
    let pebbles = smoothstep(0.68, 0.85, chip.x) * smoothstep(0.40, 0.72, clod.x);
    earth = mix(earth, vec3<f32>(0.26, 0.24, 0.205), pebbles * 0.85);
    let up = max(normal.y, 0.0);
    let moss_field = damp * 0.77 + broad.x * 0.28 + mottle.x * 0.32 + clod.x * 0.12 + up * 0.17;
    let moss = smoothstep(0.68, 0.92, moss_field) * smoothstep(0.20, 0.78, up);
    let moss_color = mix(vec3<f32>(0.045, 0.083, 0.020), vec3<f32>(0.126, 0.182, 0.055), clod.x);
    earth = mix(earth, moss_color, moss * 0.89);
    earth *= 0.66 + grit.x * 0.49 + dust.x * 0.19;

    let rock_warm = vec3<f32>(0.285, 0.247, 0.196);
    let rock_cool = vec3<f32>(0.165, 0.178, 0.180);
    var rock = mix(rock_cool, rock_warm, smoothstep(0.22, 0.80, broad.x * 0.55 + mass.x * 0.45));
    // Uneven weathered mineral faces, with faint local bedding instead of
    // uniformly rough gravel. The bands follow a warped volumetric field.
    let stratification = sin((p.y + p.x * 0.125 + p.z * 0.0625 + (broad.x - 0.5) * 1.1 + (mass.x - 0.5) * 0.14) * 12.5663706);
    let strata = mix(0.5, smoothstep(-0.58,0.50,stratification), 1.0 - smoothstep(0.06, 0.23, footprint));
    let bedding = mix(smoothstep(0.28, 0.72, fault.x + (clod.x - 0.5) * 0.16), strata, (1.0 - up) * (0.35 + broad.x * 0.26));
    rock *= (0.82 + mass.x * 0.26 + chip.x * 0.19) * mix(0.70, 1.23, bedding);
    rock = mix(rock, rock * vec3<f32>(1.14, 1.06, 0.91), bedding * broad.x * 0.65);
    // Short, irregular fracture fragments rather than a dark network of closed polygons.
    let fissure = abs(fault.x - 0.5 + (chip.x - 0.5) * 0.085);
    let exposed = smoothstep(0.40, 0.72, mass.x * 0.65 + mottle.x * 0.35);
    let crack = (1.0 - smoothstep(0.006, 0.029 + grit.x * 0.012, fissure)) * exposed *
        (1.0 - smoothstep(0.018, 0.095, footprint));
    rock *= 1.0 - 0.37 * crack;
    let minerals = smoothstep(0.72, 0.90, chip.x) * (0.40 + grit.x * 0.60);
    rock = mix(rock, vec3<f32>(0.39, 0.355, 0.295), minerals * 0.70);
    let pits = smoothstep(0.14, 0.34, grit.x);
    rock *= (0.79 + grit.x * 0.28 + dust.x * 0.14) * mix(0.83, 1.0, pits);
    let lichen = smoothstep(0.81, 1.0, damp * 0.50 + mottle.x * 0.38 + chip.x * 0.30) * up;
    rock = mix(rock, vec3<f32>(0.17, 0.195, 0.085), lichen * 0.60);

    // A shallow relief gradient perturbs lighting but never the voxel collision
    // or silhouette. High-frequency slopes are filtered by the same footprint.
    let earth_gradient = clod.yzw * 0.017 + chip.yzw * 0.009 + grit.yzw * 0.0025;
    let rock_gradient = mass.yzw * 0.012 + fault.yzw * sign(fault.x - 0.5) * exposed * 0.013 +
        clod.yzw * 0.010 + chip.yzw * 0.012 + grit.yzw * 0.0028 + dust.yzw * 0.0006;
    return TerrainPigment(mix(rock, earth, cover), mix(rock_gradient, earth_gradient, cover));
}

fn terrain_shading_normal(normal: vec3<f32>, gradient: vec3<f32>) -> vec3<f32> {
    let tangent = gradient - normal * dot(gradient, normal);
    return dh_safe_normalize(normal - tangent);
}


fn surface_shadow_visibility(shadow_position: vec4<f32>, normal: vec3<f32>) -> f32 {
    let projected = shadow_position.xyz / max(abs(shadow_position.w), DH_EPSILON);
    let uv = projected.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || projected.z >= 1.0) {
        return 1.0;
    }
    let dimensions = vec2<f32>(textureDimensions(surface_shadow_map));
    let texel = vec2<f32>(1.0) / dimensions;
    let light_direction = dh_safe_normalize(-surface_frame.sun_direction_intensity.xyz);
    let bias = mix(0.00045, 0.00008, dh_saturate(dot(normal, light_direction)));
    let comparison_depth = projected.z - bias;
    let first = textureSampleCompare(
        surface_shadow_map,
        surface_shadow_sampler,
        uv + vec2<f32>(-0.5, -0.5) * texel,
        comparison_depth,
    );
    let second = textureSampleCompare(
        surface_shadow_map,
        surface_shadow_sampler,
        uv + vec2<f32>(0.5, -0.5) * texel,
        comparison_depth,
    );
    let third = textureSampleCompare(
        surface_shadow_map,
        surface_shadow_sampler,
        uv + vec2<f32>(-0.5, 0.5) * texel,
        comparison_depth,
    );
    let fourth = textureSampleCompare(
        surface_shadow_map,
        surface_shadow_sampler,
        uv + vec2<f32>(0.5, 0.5) * texel,
        comparison_depth,
    );
    return (first + second + third + fourth) * 0.25;
}

fn surface_local_radiance(
    fragment_position: vec4<f32>,
    world_position: vec3<f32>,
    normal: vec3<f32>,
    view_direction: vec3<f32>,
) -> vec3<f32> {
    let available_lights = min(surface_frame.light_grid.z, arrayLength(&surface_point_lights));
    // Adapters without a point-light producer bind only neutral dummy buffers.
    // Do not index those buffers by the viewport tile when lighting is disabled.
    if (available_lights == 0u) {
        return vec3<f32>(0.0);
    }
    let tile_coordinate = vec2<u32>(fragment_position.xy) / DH_SURFACE_TILE_SIZE;
    let tile_index = tile_coordinate.y * surface_frame.light_grid.x + tile_coordinate.x;
    let tile_count = min(
        surface_tile_light_counts[tile_index],
        DH_SURFACE_MAX_LIGHTS_PER_TILE,
    );
    var radiance = vec3<f32>(0.0);
    var local_index = 0u;
    loop {
        if (local_index >= tile_count || local_index >= DH_SURFACE_MAX_LIGHTS_PER_TILE) {
            break;
        }
        let light_index = surface_tile_light_indices[
            tile_index * DH_SURFACE_MAX_LIGHTS_PER_TILE + local_index
        ];
        if (light_index < available_lights) {
            radiance += dh_point_radiance(
                world_position,
                normal,
                view_direction,
                0.78,
                surface_point_lights[light_index],
            );
        }
        local_index += 1u;
    }
    return radiance;
}

@fragment
fn surface_fs(input: SurfaceVertexOutput) -> @location(0) vec4<f32> {
    let normal = dh_safe_normalize(input.normal_ao.xyz);
    let ambient_occlusion = dh_saturate(input.normal_ao.w);
    let sky_light = dh_saturate(input.light.x);
    let block_light = dh_saturate(input.light.y);
    let ramp_light = max(sky_light * surface_frame.sun_direction_intensity.w, block_light);
    let shade_delta = i32(round((ramp_light - 0.5) * 5.0));
    // Derivatives are taken before material branching. The material itself
    // uses the continuous 3D position, not a 2D projection.
    let mip_level = dh_indexed_texture_mip_level(input.uv);
    let footprint = max(length(dpdx(input.world_position)), length(dpdy(input.world_position)));
    var pigment: vec4<f32>;
    var shading_normal = normal;
    if (input.texture_key == 0xffffffffu) {
        pigment = vec4<f32>(1.0);
    } else if (input.secondary_texture_key != input.texture_key) {
        let terrain = terrain_pigment(input.world_position + surface_frame.terrain_origin.xyz,
            normal, input.uv.x, input.uv.y, footprint);
        pigment = vec4<f32>(terrain.color, 1.0);
        shading_normal = terrain_shading_normal(normal, terrain.gradient);
    } else {
        pigment = surface_palette_sample(input.uv, mip_level, input.texture_key, shade_delta);
    }
    let base = pigment * input.tint;
    if (base.a < DH_INDEXED_ALPHA_DISCARD_THRESHOLD) {
        discard;
    }

    let view_direction = dh_safe_normalize(
        surface_frame.camera_position_time.xyz - input.world_position,
    );
    var shadow = 1.0;
    if (sky_light > 0.001 && surface_frame.sun_direction_intensity.w > 0.001) {
        shadow = surface_shadow_visibility(input.shadow_position, normal);
    }
    let sun = DhDirectionalLight(
        surface_frame.sun_direction_intensity,
        surface_frame.sun_color,
    );
    let sun_radiance = dh_directional_radiance(shading_normal, view_direction, 0.88, sun) * shadow * sky_light;
    let sky_ambient = dh_sky_ambient(shading_normal, surface_frame.sky_color.rgb) *
        mix(0.12, 1.0, sky_light) * ambient_occlusion;
    let block_radiance = vec3<f32>(1.0, 0.46, 0.15) * dh_square(block_light) * 1.35;
    let local_radiance = surface_local_radiance(
        input.position,
        input.world_position,
        shading_normal,
        view_direction,
    );
    // Thin living foliage transmits a little sunlight through the leaf. Only
    // the tree mesher marks these cutouts; screens and other materials stay opaque.
    let leaf = input.secondary_weight < 0.0;
    let backlight = max(dot(-shading_normal,dh_safe_normalize(-surface_frame.sun_direction_intensity.xyz)),0.0);
    let transmission = select(vec3<f32>(0.0), surface_frame.sun_color.rgb * surface_frame.sun_direction_intensity.w * (0.09+backlight*0.18) * mix(0.25,1.0,shadow)*vec3<f32>(0.62,1.0,0.35),leaf);
    var color = base.rgb * (sky_ambient + sun_radiance + block_radiance + local_radiance + transmission);
    let fog = dh_height_fog_amount(
        input.world_position,
        surface_frame.camera_position_time.xyz,
        surface_frame.fog_color_density.w,
        surface_frame.fog_height_distance.x,
        surface_frame.fog_height_distance.y,
        surface_frame.fog_height_distance.z,
    );
    color = mix(color, surface_frame.fog_color_density.rgb, fog);
    return vec4<f32>(color, base.a);
}
