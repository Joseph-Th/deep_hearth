struct DhDirectionalLight {
    direction_intensity: vec4<f32>,
    color: vec4<f32>,
}

struct DhPointLight {
    position_radius: vec4<f32>,
    color_intensity: vec4<f32>,
}

fn dh_directional_radiance(
    normal: vec3<f32>,
    view_direction: vec3<f32>,
    roughness: f32,
    light: DhDirectionalLight,
) -> vec3<f32> {
    let light_direction = dh_safe_normalize(-light.direction_intensity.xyz);
    let half_direction = dh_safe_normalize(light_direction + view_direction);
    let diffuse = dh_saturate(dot(normal, light_direction));
    let specular_power = mix(64.0, 4.0, dh_saturate(roughness));
    let specular = pow(dh_saturate(dot(normal, half_direction)), specular_power) *
        (1.0 - roughness) * 0.18;
    return light.color.rgb * light.direction_intensity.w * (diffuse + specular);
}

fn dh_point_radiance(
    world_position: vec3<f32>,
    normal: vec3<f32>,
    view_direction: vec3<f32>,
    roughness: f32,
    light: DhPointLight,
) -> vec3<f32> {
    let to_light = light.position_radius.xyz - world_position;
    let distance_squared = max(dot(to_light, to_light), DH_EPSILON);
    let distance = sqrt(distance_squared);
    let radius = max(light.position_radius.w, 0.001);
    let range_fade = dh_square(dh_saturate(1.0 - distance / radius));
    let attenuation = range_fade / (1.0 + distance_squared * 0.08);
    let light_direction = to_light / distance;
    let half_direction = dh_safe_normalize(light_direction + view_direction);
    let diffuse = dh_saturate(dot(normal, light_direction));
    let specular_power = mix(48.0, 4.0, dh_saturate(roughness));
    let specular = pow(dh_saturate(dot(normal, half_direction)), specular_power) *
        (1.0 - roughness) * 0.12;
    return light.color_intensity.rgb * light.color_intensity.w * attenuation *
        (diffuse + specular);
}

fn dh_sky_ambient(normal: vec3<f32>, sky_color: vec3<f32>) -> vec3<f32> {
    let sky_visibility = normal.y * 0.5 + 0.5;
    let ground_bounce = vec3<f32>(0.10, 0.075, 0.055);
    return mix(ground_bounce, sky_color, sky_visibility);
}

// Sky brightness from horizon (0) to zenith (1). The offset keeps the
// horizon slope finite, so dim night skies have no hard line at the horizon.
fn dh_sky_gradient(elevation: f32) -> f32 {
    return (pow(dh_saturate(elevation) + 0.03, 0.42) - 0.2293) / 0.7832;
}

// Sun-side horizon light shared by the sky and fogged distant surfaces, so
// silhouettes dissolve into the same directional twilight glow and haze
// halo as the sky behind them. `sun` points toward the sun; `light` is its
// radiance times intensity.
fn dh_horizon_color(horizon: vec3<f32>, ray: vec3<f32>, sun: vec3<f32>, light: vec3<f32>, storm: f32) -> vec3<f32> {
    let twilight = (1.0 - smoothstep(0.02, 0.32, abs(sun.y))) * smoothstep(-0.23, 0.12, sun.y);
    let a = dh_saturate(dot(ray, sun));
    let glow = vec3<f32>(0.60, 0.115, 0.025) * twilight * pow(a, 6.0) + light * pow(a, 10.0) * 0.07;
    return horizon + glow * (1.0 - smoothstep(0.04, 0.52, max(ray.y, 0.0))) * (1.0 - storm);
}

// Thin haze that thickens in valleys; even ridges above the valley layer
// retain some aerial perspective. `fog` is color plus density; `shape` is
// base height, height falloff, maximum distance and storm strength.
fn dh_fogged(color: vec3<f32>, p: vec3<f32>, eye: vec3<f32>, fog: vec4<f32>, shape: vec4<f32>, sun: vec3<f32>, light: vec3<f32>) -> vec3<f32> {
    let distance = min(length(p - eye), shape.z);
    let density = 0.28 + 0.72 * exp(-max((p.y + eye.y) * 0.5 - shape.x, 0.0) * shape.y);
    let amount = 1.0 - exp(-distance * fog.w * density);
    return mix(color, dh_horizon_color(fog.rgb, dh_safe_normalize(p - eye), sun, light, shape.w), amount);
}
