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

// Opaque terrain never needs the coverage-preservation lookup used by cutouts.
fn terrain_palette_sample(uv: vec2<f32>, mip: i32, key: u32, shade_delta: i32) -> vec3<f32> {
    let packed = textureLoad(
        surface_indexed_textures, dh_indexed_texture_coordinate(uv, mip),
        i32(key & 0xffffu), mip,
    ).x;
    let ramp = textureLoad(surface_palette_rows, vec2<i32>(i32(packed >> 4u), i32(key >> 16u)), 0).x;
    let shade = clamp(i32(packed & 15u) + shade_delta, 0, 15);
    return textureLoad(surface_palette_colors, vec2<i32>(shade, i32(ramp)), 0).rgb;
}

// Each projection is orthogonal, at a fixed two tiles per metre. Unlike the
// old oblique vertex UV, no tile is sheared or compressed along a rock face.
// Integer render-origin shifts preserve the phase of the periodic texture.
fn terrain_triplanar(
    p: vec3<f32>, weights: vec3<f32>, mips: vec3<i32>, key: u32, shade_delta: i32,
) -> vec3<f32> {
    var color = vec3<f32>(0.0);
    if (weights.x > 0.0) {
        color += weights.x * terrain_palette_sample(p.zy, mips.x, key, shade_delta);
    }
    if (weights.y > 0.0) {
        color += weights.y * terrain_palette_sample(p.xz + vec2<f32>(0.25, 0.5), mips.y, key, shade_delta);
    }
    if (weights.z > 0.0) {
        color += weights.z * terrain_palette_sample(p.xy + vec2<f32>(0.5, 0.25), mips.z, key, shade_delta);
    }
    return color;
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
    let bias = mix(0.0015, 0.00025, dh_saturate(dot(normal, light_direction)));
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
    // Compute derivatives before divergent material/projection branches.
    let mip_level = dh_indexed_texture_mip_level(input.uv);
    let p = input.world_position * 2.0;
    let mips = vec3<i32>(
        dh_indexed_texture_mip_level(p.zy),
        dh_indexed_texture_mip_level(p.xz),
        dh_indexed_texture_mip_level(p.xy),
    );
    // Rescale the derivatives before normalization: close-up pixel
    // footprints can be far smaller than the general lighting epsilon.
    let dx = dpdx(p);
    let dy = dpdy(p);
    let area = abs(cross(dx, dy));
    let peak = max(area.x, max(area.y, area.z));
    let geometric = select(abs(normal), dh_safe_normalize(area / max(peak, 1e-30)), peak > 1e-30);
    // Reject grazing projections, even where rounded shading normals differ
    // from the triangle plane. The remaining projections have square texels
    // in world space; gently blend the overlap instead of creating hard seams.
    var influence = max(geometric - vec3<f32>(0.22), vec3<f32>(0.0));
    // At most two axes per fragment: two opaque materials, three indexed
    // lookups per axis, plus four shadow taps fit the existing 16-read cap.
    if (influence.x <= influence.y && influence.x <= influence.z) {
        influence.x = 0.0;
    } else if (influence.y <= influence.z) {
        influence.y = 0.0;
    } else {
        influence.z = 0.0;
    }
    let power = influence * influence * influence;
    let weights = power / max(dot(power, vec3<f32>(1.0)), DH_EPSILON);
    var pigment: vec4<f32>;
    if (input.secondary_texture_key != input.texture_key) {
        let blend = clamp(input.secondary_weight, 0.0, 1.0);
        var primary = vec3<f32>(0.0);
        var secondary = vec3<f32>(0.0);
        if (blend < 1.0) {
            primary = terrain_triplanar(p, weights, mips, input.texture_key, shade_delta);
        }
        if (blend > 0.0) {
            secondary = terrain_triplanar(p, weights, mips, input.secondary_texture_key, shade_delta);
        }
        pigment = vec4<f32>(mix(primary, secondary, blend), 1.0);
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
    let sun_radiance = dh_directional_radiance(normal, view_direction, 0.82, sun) * shadow * sky_light;
    let sky_ambient = dh_sky_ambient(normal, surface_frame.sky_color.rgb) *
        mix(0.12, 1.0, sky_light) * ambient_occlusion;
    let block_radiance = vec3<f32>(1.0, 0.46, 0.15) * dh_square(block_light) * 1.35;
    let local_radiance = surface_local_radiance(
        input.position,
        input.world_position,
        normal,
        view_direction,
    );
    var color = base.rgb * (sky_ambient + sun_radiance + block_radiance + local_radiance);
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
