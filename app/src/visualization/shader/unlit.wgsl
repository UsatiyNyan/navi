struct TransformFrame {
    rotation: vec4<f32>,
    translation: vec3<f32>,
    padding0: u32,
}
struct Camera {
    mvp: mat4x4<f32>,
    viewport: vec2<f32>,
}
struct PointVertex {
    position: vec3<f32>,
    color: u32,
}
struct MeshVertex {
    @location(0) position: vec3<f32>,
    @location(1) @interpolate(flat) color: u32,
}
struct MeshInstance {
    @location(4) translation: vec3<f32>,
    @location(5) frame: u32,
    @location(6) rotation: vec4<f32>, // quat
    @location(7) scale: vec3<f32>,
}
struct PointCloudInstance {
    @location(0) frame: u32,
    @location(1) size_px: f32,
}
struct PathInstance {
    @location(0) frame: u32,
    @location(1) width: f32,
    @location(2) first_index: u32,
    @location(3) last_index: u32,
    @location(4) normal: vec3<f32>,
}
struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
}
struct PathOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) lh: vec2<f32>,
};

const EPS = 0.001;

@group(0) @binding(0)
var<storage, read> s_transform_frames: array<TransformFrame>;
@group(1) @binding(0)
var<uniform> u_camera: Camera;
@group(2) @binding(0)
var<storage, read> s_point_cloud: array<PointVertex>;
@group(3) @binding(0)
var<storage, read> s_path_vertices: array<PointVertex>;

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

fn frame_transform(frame_id: u32) -> mat4x4<f32> {
    let frame = s_transform_frames[frame_id];
    let frame_tf = reconstruct_transform(frame.rotation, vec3<f32>(1.0, 1.0, 1.0), frame.translation);
    return frame_tf;
}

fn transform_point(tf: mat4x4<f32>, p: vec3<f32>) -> vec3<f32> {
    return (tf * vec4<f32>(p, 1.0)).xyz;
}

fn transform_dir(tf: mat4x4<f32>, d: vec3<f32>) -> vec3<f32> {
    return (tf * vec4<f32>(d, 0.0)).xyz;
}

fn corner_of(vertex_index: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    return corners[vertex_index];
}

// TODO: batch vertex input in SSBO
@vertex
fn vs_mesh(
    vin: MeshVertex,
    iin: MeshInstance,
) -> VertexOutput {
    let frame_tf = frame_transform(iin.frame);
    let instance_tf = reconstruct_transform(iin.rotation, iin.scale, iin.translation);

    let out = VertexOutput(
        u_camera.mvp * frame_tf * instance_tf * vec4<f32>(vin.position, 1.0),
        unpack4x8unorm(vin.color)
    );
    return out;
}

@vertex
fn vs_point_cloud(
    @builtin(vertex_index) vertex_index: u32,
    iin: PointCloudInstance,
) -> VertexOutput {
    let frame_tf = frame_transform(iin.frame);

    let point = s_point_cloud[vertex_index / 6u];
    let corner = corner_of(vertex_index % 6u);

    let clip = u_camera.mvp * frame_tf * vec4<f32>(point.position, 1.0);

    // 1px = 2 / u_camera.viewport
    // halfsize = iin.size_px / 2
    // halfsize * 1px = iin.size_px / u_camer.viewport
    // perspective divide calculate ndc = clip.xyz / clip.w, so to cancel perspective clip_offset * clip.w, so:
    // (clip.xy + clip_offset * clip.w) / clip.w = clip_ndc + offset
    let clip_offset = corner * iin.size_px / u_camera.viewport * clip.w;
    let out = VertexOutput(
        clip + vec4<f32>(clip_offset, 0.0, 0.0),
        unpack4x8unorm(point.color)
    );
    return out;
}

fn path_side(t: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var s = cross(t, n);
    // find the smallest axis and cross with it
    if length(s) < EPS {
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

struct PathSegment {
    dir: vec3<f32>,
    side: vec3<f32>,
    endpoint: vec3<f32>,
    corner: vec2<f32>,
    len: f32,
    index: u32,
    color: u32,
    is_valid: bool,
    is_cap: bool,
}
fn path_segment(vertex_index: u32, iin: PathInstance, tf: mat4x4<f32>) -> PathSegment {
    var out = PathSegment();
    out.index = vertex_index / 6u;

    let pv0 = s_path_vertices[out.index];
    let pv1 = s_path_vertices[out.index + 1];
    let p0 = transform_point(tf, pv0.position);
    let p1 = transform_point(tf, pv1.position);
    let pd = p1 - p0;
    out.len = length(pd);
    out.is_valid = out.len >= EPS;
    if !out.is_valid {
        return out;
    }

    out.dir = pd / out.len;
    out.side = path_side(out.dir, iin.normal);
    out.corner = corner_of(vertex_index % 6u);

    let is_start_cap = out.corner.x < 0 && out.index == iin.first_index;
    let is_end_cap = out.corner.x > 0 && out.index + 1 == iin.last_index;
    out.is_cap = is_start_cap || is_end_cap;

    out.endpoint = select(p1, p0, out.corner.x < 0);
    out.color = select(pv1.color, pv0.color, out.corner.x < 0);

    return out;
}

fn to_clip(pos: vec3<f32>) -> vec4<f32> {
    return u_camera.mvp * vec4<f32>(pos, 1.0);
}

@vertex
fn vs_path_miter(
    @builtin(vertex_index) vertex_index: u32,
    iin: PathInstance,
) -> VertexOutput {
    var out = VertexOutput();
    let frame_tf = frame_transform(iin.frame);
    let ps = path_segment(vertex_index, iin, frame_tf);
    if !ps.is_valid {
        return out;
    }

    var neigbour = vec3<f32>();
    if !ps.is_cap {
        if ps.corner.x > 0 {
            neigbour = s_path_vertices[ps.index + 2].position - s_path_vertices[ps.index + 1].position;
        } else {
            neigbour = s_path_vertices[ps.index].position - s_path_vertices[ps.index - 1].position;
        }
    }

    var side_other = ps.side;
    if length(neigbour) > EPS {
        side_other = path_side(normalize(transform_dir(frame_tf, neigbour)), iin.normal);
    }

    let k = length(ps.side + side_other);
    var m: vec3<f32>;
    var l: f32;
    let limit = 8.0;
    if k < (2 / limit) {
        // butt
        m = ps.side;
        l = iin.width / 2;
    } else {
        // miter
        m = (ps.side + side_other) / k;
        l = iin.width / k;
    }
    let pos = ps.endpoint + m * (ps.corner.y * l);

    out.clip_position = to_clip(pos);
    out.color = unpack4x8unorm(ps.color);
    return out;
}

@vertex
fn vs_path_sdf(
    @builtin(vertex_index) vertex_index: u32,
    iin: PathInstance,
) -> PathOutput {
    var out = PathOutput();
    let frame_tf = frame_transform(iin.frame);
    let ps = path_segment(vertex_index, iin, frame_tf);
    if !ps.is_valid {
        return out;
    }

    let h = iin.width / 2;
    let ext = select(h, 0, ps.is_cap);
    let pos = ps.endpoint + ps.dir * (ps.corner.x * ext) + ps.side * (ps.corner.y * h);
    let u = select(ps.len, 0, ps.corner.x < 0) + ps.corner.x * ext;
    let v = ps.corner.y * h;
    out.uv = vec2<f32>(u, v);
    out.lh = vec2<f32>(ps.len, h);

    out.clip_position = to_clip(pos);
    out.color = unpack4x8unorm(ps.color);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}

@fragment
fn fs_path_sdf(in: PathOutput) -> @location(0) vec4<f32> {
    let u = in.uv[0];
    let v = in.uv[1];
    let l = in.lh[0];
    let hw = in.lh[1];
    let q = vec2<f32>(u - clamp(u, 0, l), v);
    if length(q) >= hw {
        discard;
    }
    return in.color;
}

