struct OpaqueShadowFrame {
    view_projection: mat4x4<f32>,
    origin_time: vec4<f32>,
}

@group(0) @binding(0) var<uniform> opaque_shadow_frame: OpaqueShadowFrame;

@vertex
fn shadow_opaque_vs(
    @location(0) world_position: vec3<f32>,
    @location(6) secondary_weight: f32,
) -> @builtin(position) vec4<f32> {
    let animated = dh_leaf_position(world_position, opaque_shadow_frame.origin_time.xyz,
        opaque_shadow_frame.origin_time.w, secondary_weight);
    return opaque_shadow_frame.view_projection * vec4<f32>(animated, 1.0);
}
