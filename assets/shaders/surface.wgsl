const DH_SURFACE_TILE_SIZE: u32 = 16u;
const DH_SURFACE_MAX_LIGHTS_PER_TILE: u32 = 32u;

struct SurfaceFrame {
    view_projection: mat4x4<f32>,
    // Sun cascades: 0 is the fine cascade near the camera, 1 the wide one.
    shadow_view_projection: array<mat4x4<f32>, 2>,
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
    @location(6) @interpolate(flat) secondary_texture_key: u32,
    @location(7) secondary_weight: f32,
}

@group(0) @binding(0) var<uniform> surface_frame: SurfaceFrame;
@group(0) @binding(1) var surface_shadow_map: texture_depth_2d_array;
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
    let animated = dh_leaf_position(input.world_position, surface_frame.terrain_origin.xyz,
        surface_frame.camera_position_time.w, input.secondary_weight);
    let world_position = vec4<f32>(animated, 1.0);
    output.position = surface_frame.view_projection * world_position;
    output.world_position = animated;
    output.uv = input.uv_light.xy;
    output.normal_ao = input.normal_ao;
    output.light = input.uv_light.zw;
    output.texture_key = input.texture_key;
    output.tint = input.tint;
    output.secondary_texture_key = input.secondary_texture_key;
    output.secondary_weight = input.secondary_weight;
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

// Filtered volumetric pigment. Large color shapes replace micro-relief.
fn terrain_noise(p: vec3<f32>, frequency: vec3<f32>, phase: vec3<f32>, footprint: f32) -> f32 {
    let fade = 1.0 - smoothstep(0.30, 0.85, footprint * max(frequency.x, max(frequency.y, frequency.z)));
    if (fade <= 0.0) {
        return 0.5;
    }
    let q = p * frequency + phase;
    let cell = vec3<i32>(floor(q));
    let period = vec3<u32>(frequency * 1024.0);
    let f = fract(q);
    let t = f * f * (3.0 - 2.0 * f);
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
    return mix(0.5, mix(lo, hi, t.z), fade);
}

// Broad grass caps, ochre earth and cool stone. Shared material fractions
// preserve chunk continuity; filtered marks remain stable at distance.
fn terrain_pigment(p: vec3<f32>, normal: vec3<f32>, soil: f32, moisture: f32, sky_light: f32, footprint: f32) -> vec3<f32> {
    let broad = terrain_noise(p, vec3<f32>(0.25), vec3<f32>(11.3, 2.8, 7.6), footprint);
    let mottle = terrain_noise(p, vec3<f32>(1.0, 2.0, 1.0), vec3<f32>(4.8, 17.2, 31.5), footprint);
    let marks = terrain_noise(p, vec3<f32>(8.0, 4.0, 8.0), vec3<f32>(19.7, 23.1, 5.8), footprint);
    let bedding = terrain_noise(p, vec3<f32>(1.0, 4.0, 1.0), vec3<f32>(7.3, 18.6, 42.2), footprint);
    let cover = smoothstep(0.24, 0.76, soil + (mottle - 0.5) * soil * (1.0 - soil));
    let damp = clamp(moisture * 0.85 + (broad - 0.5) * 0.30, 0.0, 1.0);
    let up = max(normal.y, 0.0);
    let earth = mix(vec3<f32>(0.37, 0.224, 0.109), vec3<f32>(0.21, 0.112, 0.055), damp);
    // Dry scrub reads as straw and ochre, moist woodland as olive and fern.
    // Seasonal dormancy changes only the turf pigment, not stone or soil.
    let lush = smoothstep(0.18, 0.76, damp);
    let active_grass = mix(vec3<f32>(0.32, 0.265, 0.09), vec3<f32>(0.075, 0.235, 0.075), lush);
    let dormant_grass = mix(vec3<f32>(0.32, 0.225, 0.105), vec3<f32>(0.225, 0.215, 0.09), lush);
    let grass = mix(active_grass, dormant_grass, surface_frame.terrain_origin.w);
    // Grass clings to shelves, not vertical dirt. Sharper transitions make
    // the warm soil rim legible without drawing an artificial outline.
    let turf = smoothstep(0.50, 0.78, up + (mottle - 0.5) * 0.31)
        * smoothstep(0.34, 0.80, sky_light) * mix(0.48, 1.0, lush);
    // Paint-like marks have a clear value but fade to a neutral tone at distance.
    let patch_value = mix(0.81, 1.11, smoothstep(0.34, 0.66, mottle));
    // Small, bold pigment strokes read as texture rather than noisy relief.
    let fleck_value = 1.0 + (smoothstep(0.42, 0.58, marks) - 0.5) * 0.26;
    // A shallow green rim and warm exposed earth read differently in profile.
    let turf_color = grass * mix(vec3<f32>(0.85, 0.94, 0.82), vec3<f32>(1.17, 1.05, 0.79), broad);
    let soil_color = mix(earth, turf_color, turf) * patch_value * fleck_value;
    // Broad mineral plates, interrupted bedding and a restrained dark seam.
    // The phase wraps in world coordinates, not per face or chunk. Only the
    // vertical faces receive the strongest exposed stratification.
    let rock = mix(vec3<f32>(0.19, 0.225, 0.24), vec3<f32>(0.38, 0.35, 0.275), broad);
    let band = smoothstep(0.31, 0.69, bedding);
    let phase = fract(p.y * 2.0 + (broad - 0.5) * 0.85 + (mottle - 0.5) * 0.29);
    let distance_to_seam = min(phase, 1.0 - phase);
    let seam = (1.0 - smoothstep(0.035, 0.16, distance_to_seam))
        * smoothstep(0.24, 0.57, bedding) * (1.0 - smoothstep(0.10, 0.40, footprint))
        * (1.0 - up * 0.72);
    let plate = mix(vec3<f32>(0.83, 0.87, 0.91), vec3<f32>(1.17, 1.11, 0.99), band);
    let rock_color = rock * plate * (1.0 - seam * 0.40) * mix(1.0, fleck_value, 0.52);
    return mix(rock_color, soil_color, cover);
}


// Receiver position pushed along the normal by a cascade-sized offset (the
// world size of one texel, from the orthographic x scale). This removes
// grazing-angle acne without detaching contact shadows.
fn surface_shadow_clip(m: mat4x4<f32>, p: vec3<f32>, offset: vec3<f32>) -> vec4<f32> {
    return m * vec4<f32>(p + offset * 2.0 / length(vec3<f32>(m[0].x, m[1].x, m[2].x)), 1.0);
}

// Orthographic cascades need no perspective divide. The fine cascade hands
// off to the wide one through a dithered band, so no seam line is visible.
fn surface_shadow_visibility(p: vec3<f32>, normal: vec3<f32>, pixel: vec2<f32>) -> f32 {
    let size = f32(textureDimensions(surface_shadow_map).x);
    let grazing = 1.0 - dh_saturate(dot(normal, -surface_frame.sun_direction_intensity.xyz));
    let offset = normal * (0.6 + grazing * 1.4) / size;
    let near = surface_shadow_clip(surface_frame.shadow_view_projection[0], p, offset);
    let edge = max(abs(near.x), abs(near.y));
    let fine = dh_interleaved_gradient_noise(pixel, 0u) < (1.0 - smoothstep(0.78, 0.97, edge)) * step(near.z, 0.999);
    let clip = select(surface_shadow_clip(surface_frame.shadow_view_projection[1], p, offset), near, fine);
    if (any(abs(clip.xy) > vec2<f32>(1.0)) || clip.z >= 1.0) {
        return 1.0;
    }
    let uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;
    // Both cascades share one depth range; the fine one has smaller texels.
    let depth = clip.z - mix(0.00005, 0.00030, grazing) * select(1.0, 0.4, fine);
    var lit = 0.0;
    for (var tap = 0u; tap < 4u; tap += 1u) {
        let tap_uv = uv + (vec2<f32>(f32(tap & 1u), f32(tap >> 1u)) - 0.5) / size;
        lit += textureSampleCompareLevel(surface_shadow_map, surface_shadow_sampler, tap_uv, select(1, 0, fine), depth);
    }
    return lit * 0.25;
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
    let leaf = input.secondary_weight < 0.0;
    let shade_delta = i32(round((ramp_light - 0.5) * 5.0));
    // Living leaves already receive direct light and transmission. Avoid lifting
    // their authored pigment a second time at noon; retain the dim-light ramp.
    let palette_delta = select(shade_delta, min(shade_delta, 0), leaf);
    // Derivatives are taken before material branching. The material itself
    // uses the continuous 3D position, not a 2D projection.
    let mip_level = dh_indexed_texture_mip_level(input.uv);
    let footprint = max(length(dpdx(input.world_position)), length(dpdy(input.world_position)));
    var pigment: vec4<f32>;
    let shading_normal = normal;
    let emissive = input.texture_key == 0xfffffffeu;
    if (input.texture_key == 0xffffffffu || emissive) {
        pigment = vec4<f32>(1.0);
    } else if (input.secondary_texture_key != input.texture_key) {
        let terrain = terrain_pigment(input.world_position + surface_frame.terrain_origin.xyz,
            normal, input.uv.x, input.uv.y, sky_light, footprint);
        pigment = vec4<f32>(terrain, 1.0);
    } else {
        pigment = surface_palette_sample(input.uv, mip_level, input.texture_key, palette_delta);
    }
    let base = pigment * input.tint;
    if (base.a < DH_INDEXED_ALPHA_DISCARD_THRESHOLD) {
        discard;
    }

    let view_direction = dh_safe_normalize(
        surface_frame.camera_position_time.xyz - input.world_position,
    );
    let to_sun = -surface_frame.sun_direction_intensity.xyz;
    let sun_light = surface_frame.sun_color.rgb * surface_frame.sun_direction_intensity.w;
    var shadow = 1.0;
    if (sky_light > 0.001 && surface_frame.sun_direction_intensity.w > 0.001) {
        shadow = surface_shadow_visibility(input.world_position, normal, input.position.xy);
    }
    let sun = DhDirectionalLight(
        surface_frame.sun_direction_intensity,
        surface_frame.sun_color,
    );
    let sun_radiance = dh_directional_radiance(shading_normal, view_direction, 0.88, sun) * shadow * sky_light;
    // Cool shelter and warm direct sun are distinct color masses, even where
    // the indirect sky term would otherwise wash out the cast shadows.
    let daylight = smoothstep(0.02, 0.55, surface_frame.sun_direction_intensity.w);
    let shade_tint = mix(vec3<f32>(0.72, 0.85, 1.0), vec3<f32>(1.0), shadow);
    let sky_ambient = dh_sky_ambient(shading_normal, surface_frame.sky_color.rgb) *
        mix(0.12, 1.0, sky_light) * ambient_occlusion * mix(vec3<f32>(1.0), shade_tint, daylight);
    let block_radiance = vec3<f32>(1.0, 0.46, 0.15) * dh_square(block_light) * 1.35;
    let local_radiance = surface_local_radiance(
        input.position,
        input.world_position,
        shading_normal,
        view_direction,
    );
    // Thin living foliage transmits a little sunlight through the leaf. Only
    // the vegetation meshers mark these surfaces; other materials stay opaque.
    let backlight = max(dot(-shading_normal, to_sun), 0.0);
    let transmission = select(vec3<f32>(0.0),
        sun_light * (0.055 + backlight * 0.14) * mix(0.18, 1.0, shadow) * vec3<f32>(0.78, 1.0, 0.48),
        leaf);
    var color = base.rgb * (sky_ambient + sun_radiance + block_radiance + local_radiance + transmission);
    // The reserved opaque emission material glows independently of daylight.
    if (emissive) {
        let phase = dot(input.world_position + surface_frame.terrain_origin.xyz, vec3<f32>(2.3, 5.1, 1.7));
        let flicker = 0.92 + 0.08 * sin(surface_frame.camera_position_time.w * 11.0 + phase);
        color += base.rgb * 2.6 * flicker;
    }
    color = dh_fogged(color, input.world_position, surface_frame.camera_position_time.xyz,
        surface_frame.fog_color_density, surface_frame.fog_height_distance, to_sun, sun_light);
    return vec4<f32>(color, base.a);
}
