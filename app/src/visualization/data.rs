use super::{mesh, transform, vertex};
use lib::buffer;

pub struct Pose {
    pub frame_id: buffer::FrameId,
    pub tf: transform::Transform,
}

pub struct PointCloud {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
    pub size_px: f32,
    pub vertices: Box<[vertex::UnlitVertex]>,
}

pub struct StaticMesh {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
    pub mesh_id: mesh::MeshId,
    pub scale: glam::Vec3,
    pub rotation: glam::Quat,
    pub translation: glam::Vec3,
}

pub struct DynamicMesh {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
    pub mesh: mesh::CpuMesh,
}

pub struct Path {
    pub update_type: proto::UpdateType,
    pub frame_id: buffer::FrameId,
    pub normal: Option<glam::Vec3>,
    pub width: f32,
    pub vertices: Box<[vertex::UnlitVertex]>,
    pub starts: Box<[u32]>,
}
