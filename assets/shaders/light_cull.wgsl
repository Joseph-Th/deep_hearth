const DH_CULL_TILE_SIZE: u32 = 16u;
const DH_CULL_MAX_LIGHTS_PER_TILE: u32 = 32u;
const DH_CULL_MAX_VISIBLE_LIGHTS: u32 = 512u;
const DH_CULL_WORKGROUP_SIZE: u32 = 64u;
const DH_CULL_LIGHTS_PER_LANE: u32 = 8u;

struct LightCullFrame {
    view_projection: mat4x4<f32>,
    camera_right: vec4<f32>,
    viewport_tiles: vec4<u32>,
    light_count: vec4<u32>,
}

@group(0) @binding(0) var<uniform> light_cull_frame: LightCullFrame;
@group(1) @binding(0) var<storage, read> cull_point_lights: array<DhPointLight>;
@group(1) @binding(1) var<storage, read_write> cull_tile_light_counts: array<u32>;
@group(1) @binding(2) var<storage, read_write> cull_tile_light_indices: array<u32>;

var<workgroup> cull_lane_counts: array<u32, 64>;

fn light_overlaps_tile(light: DhPointLight, tile: vec2<u32>) -> bool {
    let vp = light_cull_frame.view_projection;
    let center = vp * vec4<f32>(light.position_radius.xyz, 1.0);
    let radius = light.position_radius.w;
    // Bound the projected sphere by the intervals of its clip coordinates.
    // A light intersecting the eye plane conservatively affects every tile;
    // this avoids losing light when walking past or into a campfire's range.
    let dw = radius * length(vec3<f32>(vp[0].w, vp[1].w, vp[2].w));
    let near_w = center.w - dw;
    let far_w = center.w + dw;
    if (far_w <= DH_EPSILON) {
        return false;
    }
    if (near_w <= DH_EPSILON) {
        return true;
    }
    let d = radius * vec2<f32>(
        length(vec3<f32>(vp[0].x, vp[1].x, vp[2].x)),
        length(vec3<f32>(vp[0].y, vp[1].y, vp[2].y)),
    );
    let a = center.xy - d;
    let b = center.xy + d;
    let ndc_min = min(a / near_w, a / far_w);
    let ndc_max = max(b / near_w, b / far_w);
    let viewport = vec2<f32>(light_cull_frame.viewport_tiles.xy);
    let pixel_min = (vec2<f32>(ndc_min.x, -ndc_max.y) * 0.5 + 0.5) * viewport;
    let pixel_max = (vec2<f32>(ndc_max.x, -ndc_min.y) * 0.5 + 0.5) * viewport;
    let tile_min = vec2<f32>(tile * DH_CULL_TILE_SIZE);
    let tile_max = tile_min + f32(DH_CULL_TILE_SIZE);
    return all(pixel_min <= tile_max) && all(pixel_max >= tile_min);
}

@compute @workgroup_size(64, 1, 1)
fn light_cull_cs(
    @builtin(workgroup_id) workgroup_id: vec3<u32>,
    @builtin(local_invocation_index) local_index: u32,
) {
    let tile = workgroup_id.xy;
    if (tile.x >= light_cull_frame.viewport_tiles.z ||
        tile.y >= light_cull_frame.viewport_tiles.w) {
        return;
    }
    let available_lights = min(
        min(light_cull_frame.light_count.x, arrayLength(&cull_point_lights)),
        DH_CULL_MAX_VISIBLE_LIGHTS,
    );
    var selected_indices: array<u32, 8>;
    var selected_count = 0u;
    var lane_light_offset = 0u;
    loop {
        if (lane_light_offset >= DH_CULL_LIGHTS_PER_LANE) {
            break;
        }
        let light_index = local_index * DH_CULL_LIGHTS_PER_LANE + lane_light_offset;
        if (light_index < available_lights) {
            let light = cull_point_lights[light_index];
            if (light_overlaps_tile(light, tile)) {
                selected_indices[selected_count] = light_index;
                selected_count += 1u;
            }
        }
        lane_light_offset += 1u;
    }
    cull_lane_counts[local_index] = selected_count;
    workgroupBarrier();

    let tile_index = tile.y * light_cull_frame.viewport_tiles.z + tile.x;
    var scan_stride = 1u;
    loop {
        if (scan_stride >= DH_CULL_WORKGROUP_SIZE) {
            break;
        }
        let scan_index = (local_index + 1u) * scan_stride * 2u - 1u;
        if (scan_index < DH_CULL_WORKGROUP_SIZE) {
            cull_lane_counts[scan_index] += cull_lane_counts[scan_index - scan_stride];
        }
        workgroupBarrier();
        scan_stride *= 2u;
    }
    if (local_index == 0u) {
        let total_count = cull_lane_counts[DH_CULL_WORKGROUP_SIZE - 1u];
        cull_tile_light_counts[tile_index] = min(total_count, DH_CULL_MAX_LIGHTS_PER_TILE);
        cull_lane_counts[DH_CULL_WORKGROUP_SIZE - 1u] = 0u;
    }
    workgroupBarrier();

    var down_stride = DH_CULL_WORKGROUP_SIZE / 2u;
    loop {
        let scan_index = (local_index + 1u) * down_stride * 2u - 1u;
        if (scan_index < DH_CULL_WORKGROUP_SIZE) {
            let left_count = cull_lane_counts[scan_index - down_stride];
            cull_lane_counts[scan_index - down_stride] = cull_lane_counts[scan_index];
            cull_lane_counts[scan_index] += left_count;
        }
        workgroupBarrier();
        if (down_stride == 1u) {
            break;
        }
        down_stride /= 2u;
    }
    let lane_output_offset = cull_lane_counts[local_index];
    var lane_selected_index = 0u;
    loop {
        let output_index = lane_output_offset + lane_selected_index;
        if (lane_selected_index >= selected_count || output_index >= DH_CULL_MAX_LIGHTS_PER_TILE) {
            break;
        }
        cull_tile_light_indices[
            tile_index * DH_CULL_MAX_LIGHTS_PER_TILE + output_index
        ] = selected_indices[lane_selected_index];
        lane_selected_index += 1u;
    }
}
