use super::{mesh, transform};
use lib::buffer;

pub struct Pose {
    pub frame_id: buffer::FrameId,
    pub tf: transform::Transform,
}

pub struct PointCloud {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
    pub points: Box<[glam::Vec3]>,
    pub colors: Box<[glam::Vec4]>,
}

pub struct StaticMesh {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
    pub mesh: mesh::MeshId,
}

pub struct DynamicMesh {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
    pub mesh: mesh::CpuMesh,
}

pub struct Path {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
}
