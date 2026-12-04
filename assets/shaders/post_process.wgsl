struct PostProcessFrame {
    exposure_bloom: vec4<f32>,
    color_grade: vec4<f32>,
    vignette_dither: vec4<f32>,
    viewport_frame: vec4<u32>,
    inverse_view_projection: mat4x4<f32>,
    camera_near: vec4<f32>,
    far_ao: vec4<f32>,
}

struct PostVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@group(0) @binding(0) var<uniform> post_frame: PostProcessFrame;
@group(1) @binding(0) var post_hdr_color: texture_2d<f32>;
@group(1) @binding(1) var post_bloom_color: texture_2d<f32>;
@group(1) @binding(2) var post_linear_sampler: sampler;
@group(1) @binding(3) var post_depth: texture_depth_2d;

@vertex
fn post_process_vs(@builtin(vertex_index) vertex_index: u32) -> PostVertexOutput {
    var output: PostVertexOutput;
    let x = f32((vertex_index << 1u) & 2u);
    let y = f32(vertex_index & 2u);
    output.uv = vec2<f32>(x, y);
    output.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    return output;
}

fn hdr_at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(post_hdr_color, post_linear_sampler, uv, 0.0).rgb;
}

fn edge_luma(c: vec3<f32>) -> f32 {
    return sqrt(dh_luminance(dh_aces_fitted(c * post_frame.exposure_bloom.x)));
}

// Directional edge filter, using display-referred luminance to avoid blurring
// smooth low-contrast detail. HDR remains linear until the final tone mapping.
fn edge_filtered(uv: vec2<f32>, step_uv: vec2<f32>) -> vec3<f32> {
    let center = hdr_at(uv);
    let nw = edge_luma(hdr_at(uv + vec2<f32>(-1.0,-1.0)*step_uv));
    let ne = edge_luma(hdr_at(uv + vec2<f32>(1.0,-1.0)*step_uv));
    let sw = edge_luma(hdr_at(uv + vec2<f32>(-1.0,1.0)*step_uv));
    let se = edge_luma(hdr_at(uv + vec2<f32>(1.0,1.0)*step_uv));
    let mid = edge_luma(center);
    let hi = max(mid,max(max(nw,ne),max(sw,se)));
    let lo = min(mid,min(min(nw,ne),min(sw,se)));
    if hi-lo < max(0.035,hi*0.12) { return center; }
    var direction = vec2<f32>(-((nw+ne)-(sw+se)),(nw+sw)-(ne+se));
    let reduce = max((nw+ne+sw+se)*0.03125,0.0078125);
    direction = clamp(direction/(min(abs(direction.x),abs(direction.y))+reduce),vec2<f32>(-4.0),vec2<f32>(4.0))*step_uv;
    let filtered = (hdr_at(uv-direction/3.0)+hdr_at(uv+direction/3.0))*0.5;
    return mix(center,filtered,0.78);
}

// Local depth-based contact occlusion. A world-space radius and plane test
// avoid darkening distant unrelated silhouettes or a flat unobstructed plane.
fn contact_occlusion(uv: vec2<f32>, pixel: vec2<i32>, size: vec2<i32>) -> f32 {
    let depth = textureLoad(post_depth,pixel,0);
    let world = dh_world_position_from_depth(uv,depth,post_frame.inverse_view_projection);
    let dx = dpdx(world);
    let dy = dpdy(world);
    let n = cross(dx,dy);
    let normal = n*inverseSqrt(max(dot(n,n),1e-20));
    let facing = select(-normal,normal,dot(normal,post_frame.camera_near.xyz-world)>0.0);
    let distance = dh_linear_view_depth(depth,post_frame.camera_near.w,post_frame.far_ao.x);
    // Depth derivatives at discontinuities do not define a valid surface.
    let edge = max(length(dx),length(dy));
    if depth >= 0.999999 || distance > 65.0 || edge > max(0.22,distance*0.018) || dot(n,n)<1e-20 {
        return 1.0;
    }
    let radius = post_frame.far_ao.y;
    let screen_radius = clamp(radius*f32(size.y)*0.71/max(distance,0.2),2.0,64.0);
    var total = 0.0;
    // Three directions on each of two interleaved rings. No frame-random
    // sampling, so static captures and stationary cameras are temporally stable.
    for (var i=0u; i<6u; i+=1u) {
        let a = f32(i)*1.047197551+0.19634954;
        let ring = select(0.45,0.90,(i&1u)==1u);
        let offset = vec2<i32>(round(vec2<f32>(cos(a),sin(a))*screen_radius*ring));
        let q = clamp(pixel+offset,vec2<i32>(0),size-vec2<i32>(1));
        let d = textureLoad(post_depth,q,0);
        let sample_uv = (vec2<f32>(q)+0.5)/vec2<f32>(size);
        let sample_world = dh_world_position_from_depth(sample_uv,d,post_frame.inverse_view_projection);
        let delta = sample_world-world;
        let len = length(delta);
        let horizon = max(dot(facing,delta)/max(len,0.001)-0.10,0.0);
        let fade = (1.0-smoothstep(radius*0.2,radius,len))*smoothstep(0.012,0.055,len);
        total += select(0.0,horizon*fade,d<0.999999);
    }
    let fade = 1.0-smoothstep(35.0,65.0,distance);
    return 1.0-clamp(total*post_frame.far_ao.z*fade,0.0,0.46);
}

@fragment
fn post_process_fs(input: PostVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(post_frame.viewport_frame.xy);
    let step_uv = 1.0/vec2<f32>(size);
    let pixel = clamp(vec2<i32>(input.position.xy),vec2<i32>(0),size-vec2<i32>(1));
    let ao = contact_occlusion(input.uv,pixel,size);
    let hdr = edge_filtered(input.uv,step_uv)*ao;
    let bloom = textureSampleLevel(post_bloom_color,post_linear_sampler,input.uv,0.0).rgb;
    var color = (hdr + bloom * post_frame.exposure_bloom.y) * post_frame.exposure_bloom.x;
    color = dh_aces_fitted(color);
    let luminance = dh_luminance(color);
    color = mix(vec3<f32>(luminance), color, post_frame.color_grade.x);
    color = (color - vec3<f32>(0.5)) * post_frame.color_grade.y + vec3<f32>(0.5);
    color *= post_frame.color_grade.z;
    let centered = input.uv * 2.0 - vec2<f32>(1.0);
    let vignette = dh_saturate(1.0 - dot(centered, centered) * post_frame.vignette_dither.x);
    color *= mix(1.0, vignette, post_frame.vignette_dither.y);
    let dither = dh_interleaved_gradient_noise(input.position.xy,post_frame.viewport_frame.z)-0.5;
    color += vec3<f32>(dither*post_frame.vignette_dither.z*(1.0/255.0));
    return vec4<f32>(dh_saturate_vec3(color),1.0);
}
