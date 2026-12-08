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

// Three periodic value fields, with a 1024-metre world-space domain.
// Each layer is continuous across its wrap and independent of camera heading.
fn cloud_noise(p: vec2<f32>, period: i32) -> f32 {
    let cell = vec2<i32>(floor(p));
    let t = fract(p);
    let f = t * t * (3.0 - 2.0 * t);
    let mask = vec2<i32>(period - 1);
    let a = dh_hash_cell_2d(cell & mask);
    let b = dh_hash_cell_2d((cell + vec2<i32>(1, 0)) & mask);
    let c = dh_hash_cell_2d((cell + vec2<i32>(0, 1)) & mask);
    let d = dh_hash_cell_2d((cell + vec2<i32>(1, 1)) & mask);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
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
    let shape = broad * 0.64 + middle * 0.27 + detail * 0.09;
    let threshold = sky_frame.cloud_coverage_speed.x;
    let alpha = smoothstep(threshold, threshold + 0.055, shape) *
        smoothstep(0.045, 0.24, ray.y) * sky_frame.cloud_coverage_speed.w;
    // Larger tonal shapes instead of noisy volumetric shading. The thin rim
    // takes the warm sun color; thicker interiors are cooler and more opaque.
    let core = smoothstep(threshold + 0.045, threshold + 0.22, shape);
    let day = 1.0 - night;
    let twilight = (1.0 - smoothstep(0.02, 0.32, abs(sun.y))) * day;
    let toward_sun = pow(dh_saturate(dot(ray, sun)), 5.0);
    let bright = mix(vec3<f32>(0.93, 0.96, 0.98), vec3<f32>(0.78, 0.24, 0.13), twilight * (0.65 + toward_sun * 0.35));
    let shaded = mix(vec3<f32>(0.37, 0.48, 0.63), vec3<f32>(0.22, 0.12, 0.24), twilight);
    let storm = sky_frame.cloud_origin_height.w;
    let cloud_day = mix(mix(bright, shaded, core * 0.64),
        mix(vec3<f32>(0.43, 0.49, 0.56), vec3<f32>(0.24, 0.29, 0.35), core), storm);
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
    let elevation = dh_saturate(ray.y);
    let gradient = pow(elevation, 0.42);
    let night = dh_saturate(sky_frame.night_color_strength.w);
    let sun = dh_safe_normalize(-sky_frame.sun_direction_intensity.xyz);
    let alignment = dh_saturate(dot(ray, sun));
    let twilight = (1.0 - smoothstep(0.02, 0.32, abs(sun.y))) * (1.0 - night);
    var color = mix(sky_frame.horizon_color.rgb, sky_frame.zenith_color.rgb, gradient);
    // Sunset color is directional, not a flat orange wash around the horizon.
    let horizon_glow = pow(alignment, 6.0) * (1.0 - smoothstep(0.04, 0.52, elevation));
    let storm = sky_frame.cloud_origin_height.w;
    color += vec3<f32>(0.60, 0.115, 0.025) * twilight * horizon_glow * (1.0 - storm);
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
