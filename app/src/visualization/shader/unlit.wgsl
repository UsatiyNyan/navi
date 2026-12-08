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

struct PathOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) lh: vec2<f32>,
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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}

const eps = 0.001;

fn calc_side(t: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var s: vec3<f32> = cross(t, n);
    if length(s) < eps {
        var axis = vec3<f32>();
        for (var i = 0u; i < 3; i++) {
            if abs(t[i]) <= abs(t[(i + 1) % 3]) 
            && abs(t[i]) <= abs(t[(i + 2) % 3]) {
                axis[i] = 1.0;
                break;
            }
        }
        s = cross(t, axis);
    }
    return normalize(s);
}

@vertex
fn vs_path(
    @builtin(vertex_index) vertex_index: u32,
    iin: PathInstance,
) -> PathOutput {
    var out: PathOutput;
    out.clip_position = vec4<f32>();
    out.color = vec4<f32>();
    out.uv = vec2<f32>();
    out.lh = vec2<f32>();

    let frame = s_transform_frames[iin.frame];
    let frame_tf = reconstruct_transform(frame.rotation, vec3<f32>(1.0, 1.0, 1.0), frame.translation);

    let segment_index = vertex_index / 6u;
    let pv0 = s_path_vertices[segment_index];
    let pv1 = s_path_vertices[segment_index + 1];
    let p0 = frame_tf * vec4<f32>(pv0.position, 1.0);
    let p1 = frame_tf * vec4<f32>(pv1.position, 1.0);
    let pd = p1.xyz - p0.xyz;
    let pd_len = length(pd);
    if pd_len < eps {
        return out;
    }
    let pd_normalized = pd / pd_len;
    // world n: iin.normal
    let side = calc_side(pd_normalized, iin.normal);

    let corner = corner_of(vertex_index % 6u);

    let is_start_cap = corner.x < 0 && segment_index == iin.first_index;
    let is_end_cap = corner.x > 0 && segment_index + 1 == iin.last_index;
    let is_cap = is_start_cap || is_end_cap;

    var pos: vec3<f32>;
    var color: vec4<f32> = select(pv1.color, pv0.color, corner.x < 0);
    let endpoint = select(p1.xyz, p0.xyz, corner.x < 0);
    if u_camera.path_mode == 0 { // sdf
        let hw = iin.width / 2;
        let ext = select(hw, 0, is_cap);
        pos = endpoint + pd_normalized * (corner.x * ext) + side * (corner.y * hw);
        let u = select(pd_len, 0, corner.x < 0) + corner.x * ext;
        let v = corner.y * hw;
        out.uv = vec2<f32>(u, v);
        out.lh = vec2<f32>(pd_len, hw);
    } else { // miter
        var neigbour = vec3<f32>();
        if !is_cap {
            if corner.x > 0 {
                neigbour = s_path_vertices[segment_index + 2].position - s_path_vertices[segment_index + 1].position;
            } else {
                neigbour = s_path_vertices[segment_index].position - s_path_vertices[segment_index - 1].position;
            }
        }

        var side_other = side;
        if length(neigbour) > eps {
            side_other = calc_side(normalize((frame_tf * vec4<f32>(neigbour, 0)).xyz), iin.normal);
        }
        let k = length(side + side_other);
        var m: vec3<f32>;
        var l: f32;
        let limit = 8.0;
        if k < (2 / limit) { // butt
            m = side;
            l = iin.width / 2;
        } else { // miter
            m = (side + side_other) / k;
            l = iin.width / k;
        }
        pos = endpoint + m * (corner.y * l);
    }

    out.clip_position = u_camera.mvp * vec4<f32>(pos, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_path(in: PathOutput) -> @location(0) vec4<f32> {
    if u_camera.path_mode == 0 {
        let u = in.uv[0];
        let v = in.uv[1];
        let l = in.lh[0];
        let hw = in.lh[1];
        let q = vec2<f32>(u - clamp(u, 0, l), v);
        if length(q) >= hw {
            discard;
        }
        return in.color;
    } else {
        return in.color;
    }
}
