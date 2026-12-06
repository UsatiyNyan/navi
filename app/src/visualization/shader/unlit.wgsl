struct TransformFrame {
    rotation: vec4<f32>, // quat
    translation: vec3<f32>,
    padding0: u32,
};
@group(0) @binding(0)
var<storage, read> s_transform_frames: array<TransformFrame>;

struct Camera {
    mvp: mat4x4<f32>,
    viewport: vec2<f32>,
    path_mode: u32,
};
@group(1) @binding(0)
var<uniform> u_camera: Camera;

struct PointVertex {
    position: vec3<f32>,
    color: vec4<f32>,
}
@group(2) @binding(0)
var<storage, read> s_point_cloud: array<PointVertex>;

@group(3) @binding(0)
var<storage, read> s_path_vertices: array<PointVertex>;

// TODO: batch vertex input in SSBO
struct MeshVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct MeshInstance {
    @location(4) translation: vec3<f32>,
    @location(5) frame: u32,
    @location(6) rotation: vec4<f32>, // quat
    @location(7) scale: vec3<f32>,
};

struct PointCloudInstance {
    @location(0) frame: u32,
    @location(1) size_px: f32,
};

struct PathInstance {
    @location(0) frame: u32,
    @location(1) width: f32,
    @location(2) first_index: u32,
    @location(3) last_index: u32,
    @location(4) normal: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

fn reconstruct_rotation(r: vec4<f32>) -> mat3x3<f32> {
    // expect normalized, length(r) == 1

    let x2 = r.x + r.x;
    let y2 = r.y + r.y;
    let z2 = r.z + r.z;
    let xx = r.x * x2;
    let yy = r.y * y2;
    let zz = r.z * z2;
    let xy = r.x * y2;
    let xz = r.x * z2;
    let yz = r.y * z2;
    let wx = r.w * x2;
    let wy = r.w * y2;
    let wz = r.w * z2;

    return mat3x3<f32>(
        vec3<f32>(1.0 - (yy + zz), xy + wz, xz - wy),
        vec3<f32>(xy - wz, 1.0 - (xx + zz), yz + wx),
        vec3<f32>(xz + wy, yz - wx, 1.0 - (xx + yy))
    );
}

fn reconstruct_transform(tf_rotation: vec4<f32>, tf_scale: vec3<f32>, tf_translation: vec3<f32>) -> mat4x4<f32> {
    let rotation = reconstruct_rotation(tf_rotation);
    let scale = mat3x3<f32>(
        tf_scale.x, 0.0, 0.0,
        0.0, tf_scale.y, 0.0,
        0.0, 0.0, tf_scale.z,
    );
    let rs = rotation * scale;
    return mat4x4<f32>(
        vec4<f32>(rs[0], 0.0),
        vec4<f32>(rs[1], 0.0),
        vec4<f32>(rs[2], 0.0),
        vec4<f32>(tf_translation, 1.0),
    );
}

fn corner_of(vertex_index: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    return corners[vertex_index];
}

@vertex
fn vs_mesh(
    vin: MeshVertex,
    iin: MeshInstance,
) -> VertexOutput {
    let frame = s_transform_frames[iin.frame];
    let frame_tf = reconstruct_transform(frame.rotation, vec3<f32>(1.0, 1.0, 1.0), frame.translation);
    let instance_tf = reconstruct_transform(iin.rotation, iin.scale, iin.translation);

    var out: VertexOutput;
    out.clip_position = u_camera.mvp * frame_tf * instance_tf * vec4<f32>(vin.position, 1.0);
    out.color = vin.color;
    return out;
}

@vertex
fn vs_point_cloud(
    @builtin(vertex_index) vertex_index: u32,
    iin: PointCloudInstance,
) -> VertexOutput {
    let frame = s_transform_frames[iin.frame];
    let frame_tf = reconstruct_transform(frame.rotation, vec3<f32>(1.0, 1.0, 1.0), frame.translation);

    let point = s_point_cloud[vertex_index / 6u];
    let corner = corner_of(vertex_index % 6u);

    let clip = u_camera.mvp * frame_tf * vec4<f32>(point.position, 1.0);

    var out: VertexOutput;
    // 1px = 2 / u_camera.viewport
    // halfsize = iin.size_px / 2
    // halfsize * 1px = iin.size_px / u_camer.viewport
    // perspective divide calculate ndc = clip.xyz / clip.w, so to cancel perspective clip_offset * clip.w, so:
    // (clip.xy + clip_offset * clip.w) / clip.w = clip_ndc + offset
    let clip_offset = corner * iin.size_px / u_camera.viewport * clip.w;
    out.clip_position = clip + vec4<f32>(clip_offset, 0.0, 0.0);
    out.color = point.color;
    return out;
}

// TODO: u_camera.path_mode
@vertex
fn vs_path(
    @builtin(vertex_index) vertex_index: u32,
    iin: PathInstance,
) -> VertexOutput {
    let frame = s_transform_frames[iin.frame];
    let frame_tf = reconstruct_transform(frame.rotation, vec3<f32>(1.0, 1.0, 1.0), frame.translation);

    let path_vertex = s_path_vertices[vertex_index / 6u];
    let corner = corner_of(vertex_index % 6u);

    var out: VertexOutput;
    // TODO
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
