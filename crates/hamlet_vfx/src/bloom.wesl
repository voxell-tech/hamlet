// The bloom's steps: the picture is halved over and over into `down`, each
// step a wider blur of the last, then added up again from the smallest, each
// step mixed into the next larger by its share, into `up`. The filters are
// those of the engine's own bloom.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Step {
    // The share of the smaller picture in a step up.
    share: f32,
}

@group(0) @binding(0) var from_picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var<uniform> up_by: Step;
// What the step writes, and, going up, the picture of its own size it is
// mixed into.
@if(!COMPOSE)
@group(0) @binding(3) var to_picture: texture_storage_2d<rgba16float, write>;
@if(UP)
@group(0) @binding(4) var same_size: texture_2d<f32>;

fn tap(uv: vec2<f32>, x: f32, y: f32) -> vec3<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(from_picture));
    return textureSampleLevel(from_picture, smooth_sampler, uv + vec2<f32>(x, y) * texel, 0.0).rgb;
}

// A weight that keeps one very bright pixel from flickering in the blur.
fn calmed(c: vec3<f32>) -> vec3<f32> {
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)) / 4.0;
    return c / (1.0 + luma);
}

fn halved(uv: vec2<f32>) -> vec3<f32> {
    let a = tap(uv, -2.0, 2.0);
    let b = tap(uv, 0.0, 2.0);
    let c = tap(uv, 2.0, 2.0);
    let d = tap(uv, -2.0, 0.0);
    let e = tap(uv, 0.0, 0.0);
    let f = tap(uv, 2.0, 0.0);
    let g = tap(uv, -2.0, -2.0);
    let h = tap(uv, 0.0, -2.0);
    let i = tap(uv, 2.0, -2.0);
    let j = tap(uv, -1.0, 1.0);
    let k = tap(uv, 1.0, 1.0);
    let l = tap(uv, -1.0, -1.0);
    let m = tap(uv, 1.0, -1.0);
@if(FIRST) {
    let sum = calmed((a + b + d + e) * 0.03125)
        + calmed((b + c + e + f) * 0.03125)
        + calmed((d + e + g + h) * 0.03125)
        + calmed((e + f + h + i) * 0.03125)
        + calmed((j + k + l + m) * 0.125);
    // Above nought, so that no step multiplies by it, and finite.
    return clamp(sum, vec3<f32>(0.0001), vec3<f32>(6.0e4));
} @else {
    return (a + c + g + i) * 0.03125
        + (b + d + f + h) * 0.0625
        + (e + j + k + l + m) * 0.125;
}
}

fn spread(uv: vec2<f32>) -> vec3<f32> {
    return tap(uv, 0.0, 0.0) * 0.25
        + (tap(uv, 0.0, 1.0) + tap(uv, -1.0, 0.0) + tap(uv, 1.0, 0.0) + tap(uv, 0.0, -1.0)) * 0.125
        + (tap(uv, -1.0, 1.0) + tap(uv, 1.0, 1.0) + tap(uv, -1.0, -1.0) + tap(uv, 1.0, -1.0)) * 0.0625;
}

@if(!COMPOSE)
@compute @workgroup_size(8, 8, 1)
fn step(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(to_picture);
    if any(id.xy >= size) {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
@if(UP)
    let c = mix(textureLoad(same_size, id.xy, 0).rgb, spread(uv), up_by.share);
@else
    let c = halved(uv);
    textureStore(to_picture, id.xy, vec4<f32>(c, 1.0));
}

// The last step, blended into the picture by its share.
@if(COMPOSE)
@fragment
fn compose(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(spread(in.uv), up_by.share);
}
