struct SkyFrame {
    inverse_view_projection: mat4x4<f32>,
    camera_position_time: vec4<f32>,
    sun_direction_intensity: vec4<f32>,
    sun_color: vec4<f32>,
    zenith_color: vec4<f32>,
    horizon_color: vec4<f32>,
    cloud_coverage_speed: vec4<f32>,
    night_color_strength: vec4<f32>,
    // xz render origin modulo 1024 m, relative cloud altitude, storm strength.
    cloud_origin_height: vec4<f32>,
}

struct SkyVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@group(0) @binding(0) var<uniform> sky_frame: SkyFrame;

@vertex
fn sky_vs(@builtin(vertex_index) vertex_index: u32) -> SkyVertexOutput {
    var output: SkyVertexOutput;
    let x = f32((vertex_index << 1u) & 2u);
    let y = f32(vertex_index & 2u);
    output.uv = vec2<f32>(x, y);
    output.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 1.0, 1.0);
    return output;
}

// Value and analytic slope of a periodic field. Sharing the four lattice
// samples gives directional cloud lighting without another noise lookup.
fn cloud_noise(p: vec2<f32>, period: i32) -> vec3<f32> {
    let cell = vec2<i32>(floor(p));
    let t = fract(p);
    let f = t * t * (3.0 - 2.0 * t);
    let mask = vec2<i32>(period - 1);
    let a = dh_hash_cell_2d(cell & mask);
    let b = dh_hash_cell_2d((cell + vec2<i32>(1, 0)) & mask);
    let c = dh_hash_cell_2d((cell + vec2<i32>(0, 1)) & mask);
    let d = dh_hash_cell_2d((cell + vec2<i32>(1, 1)) & mask);
    let slope = 6.0 * t * (1.0 - t);
    let value = mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
    let dx = mix(b - a, d - c, f.y) * slope.x;
    let dy = mix(c - a, d - b, f.x) * slope.y;
    return vec3<f32>(value, dx, dy);
}

fn cloud_layer(ray: vec3<f32>, sun: vec3<f32>, night: f32) -> vec4<f32> {
    let height = sky_frame.cloud_origin_height.z - sky_frame.camera_position_time.y;
    if (ray.y <= 0.025 || height <= 0.0) {
        return vec4<f32>(0.0);
    }
    let p = sky_frame.camera_position_time.xz + sky_frame.cloud_origin_height.xy +
        ray.xz * height / ray.y - sky_frame.camera_position_time.w * sky_frame.cloud_coverage_speed.yz;
    let broad = cloud_noise(p / 64.0, 16);
    let middle = cloud_noise(p / 32.0 + vec2<f32>(13.2, 29.7), 32);
    let detail = cloud_noise(p / 16.0 + vec2<f32>(37.9, 19.1), 64);
    // The middle/detail fields break the smooth cellular silhouettes into
    // smaller billows. The slope is measured in broad-layer coordinates.
    let shape = broad.x * 0.54 + middle.x * 0.30 + detail.x * 0.16;
    let slope = broad.yz * 0.54 + middle.yz * 0.60 + detail.yz * 0.64;
    let threshold = sky_frame.cloud_coverage_speed.x;
    let alpha = smoothstep(threshold - 0.015, threshold + 0.075, shape) *
        smoothstep(0.075, 0.32, ray.y) * sky_frame.cloud_coverage_speed.w;
    // Optical thickness darkens the underside; the density gradient gives
    // the sun-facing billows brighter rims and the opposite side self-shade.
    let core = smoothstep(threshold + 0.025, threshold + 0.19, shape);
    let normal = dh_safe_normalize(vec3<f32>(-slope.x * 1.8, 0.58, -slope.y * 1.8));
    let lit = dh_saturate(dot(normal, sun) * 0.65 + 0.40);
    let shade = dh_saturate(core * (0.88 - lit * 0.43) + (1.0 - lit) * 0.16);
    let day = 1.0 - night;
    let twilight = (1.0 - smoothstep(0.02, 0.32, abs(sun.y))) * day;
    let toward_sun = pow(dh_saturate(dot(ray, sun)), 5.0);
    let bright = mix(vec3<f32>(1.05, 1.04, 1.00), vec3<f32>(0.90, 0.36, 0.16), twilight * (0.55 + toward_sun * 0.45));
    let shaded = mix(vec3<f32>(0.19, 0.28, 0.40), vec3<f32>(0.16, 0.10, 0.20), twilight);
    let storm = sky_frame.cloud_origin_height.w;
    let cloud_day = mix(mix(bright, shaded, shade),
        mix(vec3<f32>(0.43, 0.49, 0.56), vec3<f32>(0.19, 0.23, 0.30), shade), storm);
    let moonward = pow(dh_saturate(dot(ray, -sun)), 12.0);
    let cloud_night = mix(vec3<f32>(0.010, 0.015, 0.028), vec3<f32>(0.005, 0.008, 0.018), core)
        + vec3<f32>(0.007, 0.011, 0.019) * moonward * (1.0 - core);
    return vec4<f32>(mix(cloud_night, cloud_day, day), alpha);
}

// A fixed celestial dome: a cell contributes a compact point, not its full
// square. Angular sampling makes star positions independent of translation.
fn starlight(ray: vec3<f32>) -> f32 {
    let p = ray.xz / max(1.0 + ray.y, 0.1) * 185.0;
    let cell = vec2<i32>(floor(p));
    let h = dh_hash_cell_2d(cell);
    let center = vec2<f32>(0.5) + (vec2<f32>(fract(h * 173.0), fract(h * 337.0)) - 0.5) * 0.38;
    let radius = mix(0.09, 0.23, fract(h * 67.0));
    let distance = length(fract(p) - center);
    // Wider angular footprints soften subpixel stars instead of blinking.
    let footprint = max(length(dpdx(p)), length(dpdy(p)));
    let aa = clamp(footprint * 0.6, 0.025, 0.24);
    let point = 1.0 - smoothstep(radius, radius + aa, distance);
    return point * step(0.988, h) * mix(0.09, 0.40, fract(h * 53.0)) *
        smoothstep(0.06, 0.25, ray.y);
}

fn moonlight(ray: vec3<f32>, moon: vec3<f32>) -> vec3<f32> {
    // Fixed full-moon presentation opposite the sun; no simulated lunar calendar.
    let alignment = dot(ray, moon);
    let disc = smoothstep(0.99950, 0.99964, alignment);
    let right = dh_safe_normalize(cross(vec3<f32>(0.0, 1.0, 0.0), moon));
    let up = cross(moon, right);
    let p = vec2<f32>(dot(ray, right), dot(ray, up)) / 0.030;
    let marking = (1.0 - smoothstep(0.19, 0.31, length(p - vec2<f32>(-0.27, 0.15)))) * 0.26 +
        (1.0 - smoothstep(0.13, 0.24, length(p - vec2<f32>(0.25, -0.24)))) * 0.19;
    let halo = pow(dh_saturate(alignment), 240.0) * 0.012;
    return vec3<f32>(0.72, 0.83, 1.0) * (disc * (0.29 - marking * 0.40) + halo) *
        smoothstep(-0.015, 0.06, moon.y);
}

@fragment
fn sky_fs(input: SkyVertexOutput) -> @location(0) vec4<f32> {
    let far_world = dh_world_position_from_depth(input.uv, 1.0, sky_frame.inverse_view_projection);
    let ray = dh_safe_normalize(far_world - sky_frame.camera_position_time.xyz);
    let gradient = dh_sky_gradient(ray.y);
    let night = dh_saturate(sky_frame.night_color_strength.w);
    let sun = dh_safe_normalize(-sky_frame.sun_direction_intensity.xyz);
    let alignment = dh_saturate(dot(ray, sun));
    let storm = sky_frame.cloud_origin_height.w;
    // Sunset color is directional, not a flat orange wash around the horizon.
    // Fogged surfaces use the same horizon term, so silhouettes blend into it.
    var color = mix(sky_frame.horizon_color.rgb, sky_frame.zenith_color.rgb, gradient) +
        dh_horizon_color(vec3<f32>(0.0), ray, sun,
            sky_frame.sun_color.rgb * sky_frame.sun_direction_intensity.w, storm);
    color = mix(color, sky_frame.night_color_strength.rgb, night * gradient * 0.35);
    let sun_disc = smoothstep(0.99955, 0.99992, alignment);
    color += sky_frame.sun_color.rgb * sky_frame.sun_direction_intensity.w *
        (sun_disc + pow(alignment, 96.0) * 0.14);

    // Derivatives in starlight are evaluated uniformly, before the cloud branch.
    let star = starlight(ray);
    color += (vec3<f32>(star) + moonlight(ray, -sun)) * night * (1.0 - storm);
    let clouds = cloud_layer(ray, sun, night);
    color = mix(color, clouds.rgb, clouds.a);
    return vec4<f32>(color, 1.0);
}
