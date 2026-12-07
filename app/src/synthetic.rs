// Fake "live" publisher until the ws source exists.
// Body is a union, so metadata and update are two envelopes; send metadata first.

use super::app::BufferPayload;
use super::visualization::mesh;
use flatbuffers::{FlatBufferBuilder, UnionWIPOffset, WIPOffset};
use lib::buffer;

const R: [u8; 4] = [255, 0, 0, 255];
const G: [u8; 4] = [0, 255, 0, 255];
const B: [u8; 4] = [0, 0, 255, 255];

// 4 vertices per face, so each face has its own colors
const CUBE_VERTICES: &[([f32; 3], [u8; 4])] = &[
    // front face
    ([0.5, 0.5, 0.5], R),   // top right
    ([0.5, -0.5, 0.5], G),  // bottom right
    ([-0.5, -0.5, 0.5], R), // bottom left
    ([-0.5, 0.5, 0.5], B),  // top left
    // right face
    ([0.5, 0.5, 0.5], G),
    ([0.5, -0.5, 0.5], R),
    ([0.5, -0.5, -0.5], G),
    ([0.5, 0.5, -0.5], B),
    // back face
    ([0.5, 0.5, -0.5], B),
    ([0.5, -0.5, -0.5], G),
    ([-0.5, -0.5, -0.5], B),
    ([-0.5, 0.5, -0.5], R),
    // left face
    ([-0.5, 0.5, -0.5], R),
    ([-0.5, -0.5, -0.5], G),
    ([-0.5, -0.5, 0.5], R),
    ([-0.5, 0.5, 0.5], B),
    // top face
    ([0.5, 0.5, 0.5], G),
    ([0.5, 0.5, -0.5], R),
    ([-0.5, 0.5, -0.5], G),
    ([-0.5, 0.5, 0.5], B),
    // bottom face
    ([0.5, -0.5, 0.5], B),
    ([0.5, -0.5, -0.5], G),
    ([-0.5, -0.5, -0.5], B),
    ([-0.5, -0.5, 0.5], R),
];

const CUBE_INDICES: &[u32] = &[
    3, 1, 0, 3, 2, 1, // front face
    4, 5, 7, 5, 6, 7, // right face
    8, 9, 11, 9, 10, 11, // back face
    12, 13, 15, 13, 14, 15, // left face
    16, 17, 19, 17, 18, 19, // top face
    23, 21, 20, 23, 22, 21, // bottom face
];

// update_type test topics, one new message per topic every STEP. Stamped ahead of time:
// render reads `..now`, so each step shows up when the wall clock reaches it.
// `.../snapshot` topics replace their data every step (one item visible at a time).
// `.../incremental` topics send a Snapshot on a cycle's first step, then append.
// Layout: a wall in the z = 0 plane, left of the cubes, one row per type
// (from the top: smesh, dmesh, pcl, path), the snapshot column left of the incremental one.
const STEP: buffer::Duration = buffer::Duration::from_secs(5);
const CYCLE_STEPS: usize = 4;
const CYCLES: usize = 15;
const SNAPSHOT_X: f32 = -2.6;
const INCREMENTAL_X: f32 = -1.8;
const SPACING: f32 = 0.2;
const ROW_SMESH: f32 = 1.0;
const ROW_DMESH: f32 = 0.4;
const ROW_PCL: f32 = -0.2;
const ROW_PATH: f32 = -0.8;
const PHASE_COLORS: [[u8; 4]; CYCLE_STEPS] = [R, G, B, [255, 255, 0, 255]];

// Path join test topics, sent once (Snapshot) in `update`: two rows under the wall, one cell
// per case, left to right. `best` should look alike with SDF and miter joins, `worst` holds
// the cases where they differ or break (see "Planned: paths" in docs/TODO.md).
const JOINS_CELL: f32 = 0.6;
const ROW_JOINS_BEST: f32 = -1.4;
const ROW_JOINS_WORST: f32 = -2.0;
const JOINS_WIDTH: f32 = 0.05;

type Polyline = Vec<(glam::Vec3, [u8; 4])>;

pub(crate) fn live(now: buffer::Timestamp) -> Vec<BufferPayload> {
    let mut payloads = vec![metadata(now), update(now)];
    payloads.extend(steps(now));
    payloads
}

fn metadata(now: buffer::Timestamp) -> BufferPayload {
    let mut fbb = FlatBufferBuilder::new();

    let start = time(now);
    // live: end is absent, still recording
    let log = proto::LogMetadata::create(
        &mut fbb,
        &proto::LogMetadataArgs {
            start: Some(&start),
            end: None,
        },
    );

    let mesh_id = fbb.create_string("cube");
    let vertices = fbb.create_vector(&cube_vertices(glam::Vec3::ZERO, 1.0));
    let indices = fbb.create_vector(CUBE_INDICES);
    let cube = proto::StaticMesh::create(
        &mut fbb,
        &proto::StaticMeshArgs {
            mesh_id: Some(mesh_id),
            vertices: Some(vertices),
            indices: Some(indices),
        },
    );
    let meshes = fbb.create_vector(&[cube]);

    let metadata = proto::Metadata::create(
        &mut fbb,
        &proto::MetadataArgs {
            log: Some(log),
            meshes: Some(meshes),
        },
    );
    finish(fbb, proto::Body::Metadata, metadata.as_union_value())
}

fn update(now: buffer::Timestamp) -> BufferPayload {
    let mut fbb = FlatBufferBuilder::new();

    let ts = time(now);
    let identity_d = proto::DQuat::new(0.0, 0.0, 0.0, 1.0);
    let identity_f = proto::FQuat::new(0.0, 0.0, 0.0, 1.0);
    let origin_d = proto::DVec3::new(0.0, 0.0, 0.0);

    let parent_frame_id = fbb.create_string("/map");
    let child_frame_id = fbb.create_string("/base_link");
    let transform = proto::Transform::create(
        &mut fbb,
        &proto::TransformArgs {
            ts: Some(&ts),
            parent_frame_id: Some(parent_frame_id),
            child_frame_id: Some(child_frame_id),
            rotation: Some(&identity_d),
            translation: Some(&origin_d),
        },
    );
    let transforms = fbb.create_vector(&[transform]);

    let topic_id = fbb.create_string("/pose");
    let frame_id = fbb.create_string("/base_link");
    let translation = proto::DVec3::new(0.0, 1.0, 0.0);
    let pose = proto::Pose::create(
        &mut fbb,
        &proto::PoseArgs {
            ts: Some(&ts),
            topic_id: Some(topic_id),
            frame_id: Some(frame_id),
            rotation: Some(&identity_d),
            translation: Some(&translation),
        },
    );
    let poses = fbb.create_vector(&[pose]);

    // same topic as the dynamic mesh below: each type has its own store
    let topic_id = fbb.create_string("/viz");
    let frame_id = fbb.create_string("/base_link");
    let mesh_id = fbb.create_string("cube");
    let scale = proto::FVec3::new(1.0, 1.0, 1.0);
    let translation = proto::FVec3::new(0.0, 0.0, 0.0);
    let static_mesh = proto::StaticMeshInstance::create(
        &mut fbb,
        &proto::StaticMeshInstanceArgs {
            ts: Some(&ts),
            topic_id: Some(topic_id),
            update_type: proto::UpdateType::Snapshot,
            frame_id: Some(frame_id),
            mesh_id: Some(mesh_id),
            scale: Some(&scale),
            rotation: Some(&identity_f),
            translation: Some(&translation),
        },
    );
    let static_meshes = fbb.create_vector(&[static_mesh]);

    // vertices carry the placement (no transform fields), beside the static cube
    let topic_id = fbb.create_string("/viz");
    let frame_id = fbb.create_string("/base_link");
    let vertices = fbb.create_vector(&cube_vertices(glam::vec3(1.5, 0.0, 0.0), 1.0));
    let indices = fbb.create_vector(CUBE_INDICES);
    let dynamic_mesh = proto::DynamicMesh::create(
        &mut fbb,
        &proto::DynamicMeshArgs {
            ts: Some(&ts),
            topic_id: Some(topic_id),
            update_type: proto::UpdateType::Snapshot,
            frame_id: Some(frame_id),
            vertices: Some(vertices),
            indices: Some(indices),
        },
    );
    let dynamic_meshes = fbb.create_vector(&[dynamic_mesh]);

    let paths = [
        ("/test/path/best", ROW_JOINS_BEST, best_joins()),
        ("/test/path/worst", ROW_JOINS_WORST, worst_joins()),
    ]
    .map(|(topic, row, cells)| {
        let (points, starts) = pack_joins(row, cells);
        let topic_id = fbb.create_string(topic);
        let frame_id = fbb.create_string("/base_link");
        let vertices = fbb.create_vector(&points);
        let starts = fbb.create_vector(&starts);
        let normal = proto::FVec3::new(0.0, 0.0, 1.0);
        proto::Path::create(
            &mut fbb,
            &proto::PathArgs {
                ts: Some(&ts),
                topic_id: Some(topic_id),
                update_type: proto::UpdateType::Snapshot,
                frame_id: Some(frame_id),
                normal: Some(&normal),
                width: JOINS_WIDTH,
                vertices: Some(vertices),
                starts: Some(starts),
            },
        )
    });
    let paths = fbb.create_vector(&paths);

    let update = proto::Update::create(
        &mut fbb,
        &proto::UpdateArgs {
            transforms: Some(transforms),
            poses: Some(poses),
            static_meshes: Some(static_meshes),
            dynamic_meshes: Some(dynamic_meshes),
            paths: Some(paths),
            ..Default::default()
        },
    );
    finish(fbb, proto::Body::Update, update.as_union_value())
}

fn steps(start: buffer::Timestamp) -> Vec<BufferPayload> {
    (0..CYCLES * CYCLE_STEPS)
        .map(|k| step(start + STEP * k as i32, k % CYCLE_STEPS))
        .collect()
}

fn step(now: buffer::Timestamp, phase: usize) -> BufferPayload {
    let snapshot = proto::UpdateType::Snapshot;

    let mut fbb = FlatBufferBuilder::new();

    let ts = time(now);
    let identity_f = proto::FQuat::new(0.0, 0.0, 0.0, 1.0);
    let color = PHASE_COLORS[phase];
    let appended = if phase == 0 {
        snapshot
    } else {
        proto::UpdateType::Incremental
    };
    let offset = SPACING * phase as f32;

    // snapshot: the cube moves right; incremental: a row of cubes grows
    let static_meshes = [
        (
            "/test/smesh/snapshot",
            snapshot,
            glam::vec3(SNAPSHOT_X + offset, ROW_SMESH, 0.0),
        ),
        (
            "/test/smesh/incremental",
            appended,
            glam::vec3(INCREMENTAL_X + offset, ROW_SMESH, 0.0),
        ),
    ]
    .map(|(topic, update_type, position)| {
        let topic_id = fbb.create_string(topic);
        let frame_id = fbb.create_string("/base_link");
        let mesh_id = fbb.create_string("cube");
        let scale = proto::FVec3::new(0.15, 0.15, 0.15);
        let translation = proto::FVec3::new(position.x, position.y, position.z);
        proto::StaticMeshInstance::create(
            &mut fbb,
            &proto::StaticMeshInstanceArgs {
                ts: Some(&ts),
                topic_id: Some(topic_id),
                update_type,
                frame_id: Some(frame_id),
                mesh_id: Some(mesh_id),
                scale: Some(&scale),
                rotation: Some(&identity_f),
                translation: Some(&translation),
            },
        )
    });
    let static_meshes = fbb.create_vector(&static_meshes);

    // snapshot: one cube that grows in place; incremental: a row of cubes grows
    let dynamic_meshes = [
        (
            "/test/dmesh/snapshot",
            snapshot,
            glam::vec3(SNAPSHOT_X + 0.3, ROW_DMESH, 0.0),
            0.05 + 0.05 * phase as f32,
        ),
        (
            "/test/dmesh/incremental",
            appended,
            glam::vec3(INCREMENTAL_X + offset, ROW_DMESH, 0.0),
            0.15,
        ),
    ]
    .map(|(topic, update_type, position, size)| {
        let topic_id = fbb.create_string(topic);
        let frame_id = fbb.create_string("/base_link");
        let vertices = fbb.create_vector(&cube_vertices(position, size));
        let indices = fbb.create_vector(CUBE_INDICES);
        proto::DynamicMesh::create(
            &mut fbb,
            &proto::DynamicMeshArgs {
                ts: Some(&ts),
                topic_id: Some(topic_id),
                update_type,
                frame_id: Some(frame_id),
                vertices: Some(vertices),
                indices: Some(indices),
            },
        )
    });
    let dynamic_meshes = fbb.create_vector(&dynamic_meshes);

    // snapshot: one ring whose radius and color change; incremental: columns of points
    let ring_center = glam::vec3(SNAPSHOT_X + 0.3, ROW_PCL, 0.0);
    let ring_radius = 0.08 + 0.04 * phase as f32;
    let ring: Vec<_> = (0..16)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / 16.0;
            let p = ring_center + ring_radius * glam::vec3(angle.cos(), angle.sin(), 0.0);
            vertex(p, color)
        })
        .collect();
    let column: Vec<_> = (0..5)
        .map(|i| {
            let y = ROW_PCL - 0.1 + 0.05 * i as f32;
            vertex(glam::vec3(INCREMENTAL_X + offset, y, 0.0), color)
        })
        .collect();
    let point_clouds = [
        ("/test/pcl/snapshot", snapshot, ring),
        ("/test/pcl/incremental", appended, column),
    ]
    .map(|(topic, update_type, points)| {
        let topic_id = fbb.create_string(topic);
        let frame_id = fbb.create_string("/base_link");
        let vertices = fbb.create_vector(&points);
        proto::PointCloud::create(
            &mut fbb,
            &proto::PointCloudArgs {
                ts: Some(&ts),
                topic_id: Some(topic_id),
                update_type,
                frame_id: Some(frame_id),
                size_px: 2.0,
                vertices: Some(vertices),
            },
        )
    });
    let point_clouds = fbb.create_vector(&point_clouds);

    // snapshot: two zigzag polylines (`starts` = [0, 5]) whose amplitude changes;
    // incremental: one segment per step, continuing the previous one
    let amplitude = 0.03 * (phase + 1) as f32;
    let zigzag = |y: f32| {
        (0..5usize).map(move |i| {
            let sign = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
            glam::vec3(SNAPSHOT_X + 0.15 * i as f32, y + sign * amplitude, 0.0)
        })
    };
    let zigzags: Vec<_> = zigzag(ROW_PATH + 0.1)
        .chain(zigzag(ROW_PATH - 0.1))
        .map(|p| vertex(p, color))
        .collect();
    let segment_point = |k: usize| {
        let sign = if k.is_multiple_of(2) { 1.0 } else { -1.0 };
        glam::vec3(
            INCREMENTAL_X + SPACING * k as f32,
            ROW_PATH + sign * 0.05,
            0.0,
        )
    };
    let segment = vec![
        vertex(segment_point(phase), color),
        vertex(segment_point(phase + 1), color),
    ];
    let paths = [
        ("/test/path/snapshot", snapshot, zigzags, vec![0u32, 5]),
        ("/test/path/incremental", appended, segment, vec![0]),
    ]
    .map(|(topic, update_type, points, starts)| {
        let topic_id = fbb.create_string(topic);
        let frame_id = fbb.create_string("/base_link");
        let vertices = fbb.create_vector(&points);
        let starts = fbb.create_vector(&starts);
        // the wall faces +z, so the ribbon lies in it
        let normal = proto::FVec3::new(0.0, 0.0, 1.0);
        proto::Path::create(
            &mut fbb,
            &proto::PathArgs {
                ts: Some(&ts),
                topic_id: Some(topic_id),
                update_type,
                frame_id: Some(frame_id),
                normal: Some(&normal),
                width: 0.03,
                vertices: Some(vertices),
                starts: Some(starts),
            },
        )
    });
    let paths = fbb.create_vector(&paths);

    let update = proto::Update::create(
        &mut fbb,
        &proto::UpdateArgs {
            static_meshes: Some(static_meshes),
            dynamic_meshes: Some(dynamic_meshes),
            point_clouds: Some(point_clouds),
            paths: Some(paths),
            ..Default::default()
        },
    );
    finish(fbb, proto::Body::Update, update.as_union_value())
}

// Cells in local coordinates: x in 0..0.4, y around 0, the ribbon plane is z = 0 (normal +z).
// Segments are long against JOINS_WIDTH and the ribbon stays in its plane.
fn best_joins() -> Vec<Vec<Polyline>> {
    vec![
        // collinear: joins with no bend at all
        vec![solid(
            R,
            (0..5).map(|i| glam::vec3(0.1 * i as f32, 0.0, 0.0)),
        )],
        // gentle arc: ~4° per joint
        vec![solid(
            G,
            arc(
                glam::vec3(0.2, -0.48, 0.0),
                0.5,
                std::f32::consts::FRAC_PI_2 + 0.4,
                std::f32::consts::FRAC_PI_2 - 0.4,
                12,
            ),
        )],
        // one moderate bend (~43°)
        vec![solid(
            B,
            [
                glam::vec3(0.0, -0.04, 0.0),
                glam::vec3(0.2, 0.04, 0.0),
                glam::vec3(0.4, -0.04, 0.0),
            ],
        )],
        // right angles: sharp miter vs round SDF, both well inside the miter limit
        vec![solid(
            R,
            [
                glam::vec3(0.0, -0.1, 0.0),
                glam::vec3(0.0, 0.1, 0.0),
                glam::vec3(0.4, 0.1, 0.0),
                glam::vec3(0.4, -0.1, 0.0),
            ],
        )],
    ]
}

fn worst_joins() -> Vec<Vec<Polyline>> {
    vec![
        // hairpins (~163°) past the miter limit, and an exact reversal (k = 0)
        vec![
            solid(
                R,
                [
                    glam::vec3(0.0, -0.09, 0.0),
                    glam::vec3(0.4, -0.03, 0.0),
                    glam::vec3(0.0, 0.03, 0.0),
                ],
            ),
            solid(
                G,
                [
                    glam::vec3(0.0, 0.1, 0.0),
                    glam::vec3(0.4, 0.1, 0.0),
                    glam::vec3(0.15, 0.1, 0.0),
                ],
            ),
        ],
        // segments shorter than the width (~0.042): miter folds over
        vec![solid(
            B,
            arc(
                glam::vec3(0.2, 0.0, 0.0),
                0.08,
                0.0,
                1.5 * std::f32::consts::PI,
                10,
            ),
        )],
        // duplicate points at a bend and at the end (zero-length segments and neighbours)
        vec![solid(
            G,
            [
                glam::vec3(0.0, 0.0, 0.0),
                glam::vec3(0.2, 0.0, 0.0),
                glam::vec3(0.2, 0.0, 0.0),
                glam::vec3(0.3, 0.1, 0.0),
                glam::vec3(0.4, 0.0, 0.0),
                glam::vec3(0.4, 0.0, 0.0),
            ],
        )],
        // middle segment parallel to the normal: side fallback axis, sides may flip
        vec![solid(
            R,
            [
                glam::vec3(0.0, 0.0, 0.0),
                glam::vec3(0.15, 0.0, 0.0),
                glam::vec3(0.15, 0.0, 0.2),
                glam::vec3(0.4, 0.0, 0.2),
            ],
        )],
        // helix around x, 2 turns: bends out of the ribbon plane
        vec![solid(
            B,
            (0..=16).map(|i| {
                let a = 2.0 * std::f32::consts::TAU * i as f32 / 16.0;
                glam::vec3(0.4 * i as f32 / 16.0, 0.06 * a.cos(), 0.06 * a.sin())
            }),
        )],
        // color gradient across a 90° bend: SDF overlap seam vs shared miter vertices
        vec![vec![
            (glam::vec3(0.0, 0.1, 0.0), R),
            (glam::vec3(0.2, -0.1, 0.0), G),
            (glam::vec3(0.4, 0.1, 0.0), B),
        ]],
        // a single point (skipped by the batch) and a single segment (two caps, no join)
        vec![
            solid(G, [glam::vec3(0.0, 0.0, 0.0)]),
            solid(G, [glam::vec3(0.2, -0.05, 0.0), glam::vec3(0.4, 0.05, 0.0)]),
        ],
    ]
}

// one cell per JOINS_CELL from SNAPSHOT_X on `row`, one start per polyline
fn pack_joins(row: f32, cells: Vec<Vec<Polyline>>) -> (Vec<proto::UnlitVertex>, Vec<u32>) {
    let mut points = Vec::new();
    let mut starts = Vec::new();
    for (i, cell) in cells.into_iter().enumerate() {
        let origin = glam::vec3(SNAPSHOT_X + JOINS_CELL * i as f32, row, 0.0);
        for polyline in cell {
            starts.push(points.len() as u32);
            points.extend(
                polyline
                    .into_iter()
                    .map(|(p, color)| vertex(origin + p, color)),
            );
        }
    }
    (points, starts)
}

fn solid(color: [u8; 4], points: impl IntoIterator<Item = glam::Vec3>) -> Polyline {
    points.into_iter().map(|p| (p, color)).collect()
}

// `n` points from angle `from` to `to` (radians, counterclockwise from +x) in the z = 0 plane
fn arc(
    center: glam::Vec3,
    radius: f32,
    from: f32,
    to: f32,
    n: usize,
) -> impl Iterator<Item = glam::Vec3> {
    (0..n).map(move |i| {
        let a = from + (to - from) * i as f32 / (n - 1) as f32;
        center + radius * glam::vec3(a.cos(), a.sin(), 0.0)
    })
}

fn finish(
    mut fbb: FlatBufferBuilder,
    body_type: proto::Body,
    body: WIPOffset<UnionWIPOffset>,
) -> BufferPayload {
    let envelope = proto::Envelope::create(
        &mut fbb,
        &proto::EnvelopeArgs {
            body_type,
            body: Some(body),
        },
    );
    proto::finish_envelope_buffer(&mut fbb, envelope);
    BufferPayload {
        bytes: fbb.finished_data().into(),
    }
}

fn time(ts: buffer::Timestamp) -> proto::Time {
    let nsec = ts
        .subsec_nanosecond()
        .try_into()
        .expect("now is after the epoch");
    proto::Time::new(ts.as_second(), nsec)
}

fn cube_vertices(offset: glam::Vec3, size: f32) -> Vec<proto::UnlitVertex> {
    CUBE_VERTICES
        .iter()
        .map(|&(p, color)| vertex(glam::Vec3::from_array(p) * size + offset, color))
        .collect()
}

// axes gizmo: X red, Y green, Z blue, each a box `length` long and `thickness` thick.
// The X box covers the origin and Y, Z start at its faces, so no faces overlap (no z-fighting).
// Boxes are the cube scaled per axis (positive scale keeps CUBE_INDICES' outward winding).
pub(crate) fn gizmo_mesh(length: f32, thickness: f32) -> mesh::CpuMesh {
    let half = thickness / 2.0;
    let axes = [
        (glam::Vec3::X, R, -half),
        (glam::Vec3::Y, G, half),
        (glam::Vec3::Z, B, half),
    ];
    let mut vertices = Vec::with_capacity(axes.len() * CUBE_VERTICES.len());
    let mut indices = Vec::with_capacity(axes.len() * CUBE_INDICES.len());
    for (axis, color, start) in axes {
        let size = axis * (length - start) + (glam::Vec3::ONE - axis) * thickness;
        let center = axis * (start + length) / 2.0;
        let base = vertices.len() as u32;
        vertices.extend(
            CUBE_VERTICES
                .iter()
                .map(|&(p, _)| vertex(glam::Vec3::from_array(p) * size + center, color)),
        );
        indices.extend(CUBE_INDICES.iter().map(|i| base + i));
    }
    mesh::CpuMesh {
        vertices: vertices.iter().map(Into::into).collect(),
        indices: indices.into(),
    }
}

fn vertex(p: glam::Vec3, [r, g, b, a]: [u8; 4]) -> proto::UnlitVertex {
    proto::UnlitVertex::new(
        &proto::FVec3::new(p.x, p.y, p.z),
        &proto::Color::new(r, g, b, a),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app;

    #[test]
    fn live_payloads_ingest_into_every_store() {
        let mut resources = app::Resources::default();
        for payload in live(buffer::Timestamp::now()) {
            app::ingest(&mut resources, payload).unwrap();
        }

        assert!(resources.tf_store.lookup("/map").is_some());
        assert!(resources.tf_store.lookup("/base_link").is_some());
        assert!(resources.mesh_store.lookup("cube").is_some());
        assert!(resources.pose_topics.lookup("/pose").is_some());
        let s = resources.smesh_topics.lookup("/viz").unwrap();
        let d = resources.dmesh_topics.lookup("/viz").unwrap();
        assert_eq!(
            resources
                .smesh_topics
                .get(s)
                .query_range_from_end(..)
                .count(),
            1
        );
        assert_eq!(
            resources
                .dmesh_topics
                .get(d)
                .query_range_from_end(..)
                .count(),
            1
        );
    }

    // what render draws at the end: newest-first, back to (and including) the last Snapshot
    fn drawn<D>(
        store: &buffer::TopicStore<D>,
        topic: &str,
        update_type: impl Fn(&D) -> proto::UpdateType,
    ) -> usize {
        let tl = store.get(store.lookup(topic).unwrap());
        let mut count = 0;
        for (_, item) in tl.query_range_from_end(..) {
            count += 1;
            if update_type(item) == proto::UpdateType::Snapshot {
                break;
            }
        }
        count
    }

    #[test]
    fn steps_snapshot_replaces_incremental_appends() {
        let mut resources = app::Resources::default();
        for payload in live(buffer::Timestamp::now()) {
            app::ingest(&mut resources, payload).unwrap();
        }

        let r = &resources;
        let s = &r.smesh_topics;
        let d = &r.dmesh_topics;
        let p = &r.pcl_topics;
        let l = &r.path_topics;
        let every_step = s.get(s.lookup("/test/smesh/snapshot").unwrap());
        assert_eq!(
            every_step.query_range_from_end(..).count(),
            CYCLES * CYCLE_STEPS
        );

        assert_eq!(drawn(s, "/test/smesh/snapshot", |x| x.update_type), 1);
        assert_eq!(drawn(d, "/test/dmesh/snapshot", |x| x.update_type), 1);
        assert_eq!(drawn(p, "/test/pcl/snapshot", |x| x.update_type), 1);
        assert_eq!(drawn(l, "/test/path/snapshot", |x| x.update_type), 1);

        let n = CYCLE_STEPS;
        assert_eq!(drawn(s, "/test/smesh/incremental", |x| x.update_type), n);
        assert_eq!(drawn(d, "/test/dmesh/incremental", |x| x.update_type), n);
        assert_eq!(drawn(p, "/test/pcl/incremental", |x| x.update_type), n);
        assert_eq!(drawn(l, "/test/path/incremental", |x| x.update_type), n);
    }

    #[test]
    fn join_paths_have_one_start_per_polyline() {
        let mut resources = app::Resources::default();
        for payload in live(buffer::Timestamp::now()) {
            app::ingest(&mut resources, payload).unwrap();
        }

        let l = &resources.path_topics;
        for (topic, cells) in [
            ("/test/path/best", best_joins()),
            ("/test/path/worst", worst_joins()),
        ] {
            let tl = l.get(l.lookup(topic).unwrap());
            let (_, path) = tl.query_range_from_end(..).next().unwrap();
            let polylines: Vec<usize> = cells.iter().flatten().map(Vec::len).collect();
            assert_eq!(path.starts.len(), polylines.len(), "{topic}");
            assert_eq!(
                path.vertices.len(),
                polylines.iter().sum::<usize>(),
                "{topic}"
            );
            assert_eq!(path.starts[0], 0, "{topic}");
            assert!(path.starts.windows(2).all(|w| w[0] < w[1]), "{topic}");
        }
    }

    #[test]
    fn gizmo_boxes_span_their_axes() {
        let (length, thickness) = (1.0, 0.1);
        let mesh::CpuMesh { vertices, indices } = gizmo_mesh(length, thickness);
        assert_eq!(vertices.len(), 3 * CUBE_VERTICES.len());
        assert_eq!(indices.len(), 3 * CUBE_INDICES.len());
        assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));

        let half = thickness / 2.0;
        let starts = [-half, half, half]; // X covers the origin, Y and Z start at its faces
        for (axis, chunk) in vertices.chunks(CUBE_VERTICES.len()).enumerate() {
            let positions: Vec<glam::Vec3> = chunk
                .iter()
                .map(|v| glam::Vec3::from_array(v.position))
                .collect();
            let min = positions
                .iter()
                .fold(glam::Vec3::INFINITY, |a, &p| a.min(p));
            let max = positions
                .iter()
                .fold(glam::Vec3::NEG_INFINITY, |a, &p| a.max(p));
            for other in 0..3 {
                let (lo, hi) = if other == axis {
                    (starts[axis], length)
                } else {
                    (-half, half)
                };
                assert!((min[other] - lo).abs() < 1e-6, "axis {axis} min[{other}]");
                assert!((max[other] - hi).abs() < 1e-6, "axis {axis} max[{other}]");
            }
        }
    }
}
