// A boat riding the water: lifted as the waves move the surface at its
// middle, and leaned as one with the surface under its bow and stern and
// under its two sides, as `pads_ride.wesl` leans a lily pad. The standard
// material shades it.

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::view,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
};
import hamlet_vfx::pads_ride::{surface, turned, water};
import hamlet_vfx::shore::coast_at;
import hamlet_vfx::waves::kept_waves;

// `BoatExt::hull` in `boats.rs`: half the boat's length and half its beam,
// and the most it leans, as a slope.
@group(constants::MATERIAL_BIND_GROUP) @binding(120) var<uniform> hull: vec4<f32>;

// The height of the water's surface over the still point `p`, the waves
// `kept` of their height.
fn height(p: vec2<f32>, kept: f32) -> f32 {
    return surface(p, coast_at(p, water.time.z, water.calm.xy), kept).y;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    let middle = world_from_local[3].xyz;
    let kept = kept_waves(distance(middle, view.world_position), water.time.y);
    var lift = vec3<f32>(0.0);
    var up = vec3<f32>(0.0, 1.0, 0.0);
    if kept > 0.0 {
        let c = middle.xz;
        let ahead = normalize(world_from_local[2].xz);
        let aside = normalize(world_from_local[0].xz);
        let here = surface(c, coast_at(c, water.time.z, water.calm.xy), kept);
        lift = here - vec3<f32>(c.x, 0.0, c.y);
        let pitch = (height(c + ahead * hull.x, kept) - height(c - ahead * hull.x, kept)) / (2.0 * hull.x);
        let roll = (height(c + aside * hull.y, kept) - height(c - aside * hull.y, kept)) / (2.0 * hull.y);
        let lean = clamp(vec2<f32>(pitch, roll), vec2<f32>(-hull.z), vec2<f32>(hull.z));
        up = normalize(vec3<f32>(0.0, 1.0, 0.0)
            - vec3<f32>(ahead.x, 0.0, ahead.y) * lean.x
            - vec3<f32>(aside.x, 0.0, aside.y) * lean.y);
    }
    let at = (world_from_local * vec4<f32>(vertex.position, 1.0)).xyz;
    let ridden = middle + lift + turned(at - middle, up);
    out.world_position = vec4<f32>(ridden, 1.0);
    out.position = position_world_to_clip(ridden);
    let normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex.instance_index);
    out.world_normal = turned(normal, up);
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS)
    out.color = vertex.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex.instance_index;
    return out;
}
