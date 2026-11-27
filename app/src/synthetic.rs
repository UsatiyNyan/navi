// Fake "live" publisher until the ws source exists.
// Body is a union, so metadata and update are two envelopes; send metadata first.

use super::app::BufferPayload;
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

pub(crate) fn live(now: buffer::Timestamp) -> [BufferPayload; 2] {
    [metadata(now), update(now)]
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
    let vertices = fbb.create_vector(&cube_vertices(glam::Vec3::ZERO));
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
    let vertices = fbb.create_vector(&cube_vertices(glam::vec3(1.5, 0.0, 0.0)));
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

    let update = proto::Update::create(
        &mut fbb,
        &proto::UpdateArgs {
            transforms: Some(transforms),
            poses: Some(poses),
            static_meshes: Some(static_meshes),
            dynamic_meshes: Some(dynamic_meshes),
            ..Default::default()
        },
    );
    finish(fbb, proto::Body::Update, update.as_union_value())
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

fn cube_vertices(offset: glam::Vec3) -> Vec<proto::UnlitVertex> {
    CUBE_VERTICES
        .iter()
        .map(|&(p, [r, g, b, a])| {
            let p = glam::Vec3::from_array(p) + offset;
            proto::UnlitVertex::new(
                &proto::FVec3::new(p.x, p.y, p.z),
                &proto::Color::new(r, g, b, a),
            )
        })
        .collect()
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
}
