use super::{mesh, transform};
use lib::buffer;

pub enum Topic {
    Pose(buffer::Timeline<Pose>),
    PointCloud(buffer::Timeline<PointCloud>),
    StaticMesh(buffer::Timeline<StaticMesh>),
    DynamicMesh(buffer::Timeline<DynamicMesh>),
    Path(buffer::Timeline<Path>),
}

impl buffer::TopicInterface for Topic {
    fn evict_around(&mut self, ts: buffer::Timestamp, window: buffer::Duration, margin: usize) {
        match self {
            Topic::Pose(timeline) => timeline.evict_around(ts, window, margin),
            Topic::PointCloud(timeline) => timeline.evict_around(ts, window, margin),
            Topic::StaticMesh(timeline) => timeline.evict_around(ts, window, margin),
            Topic::DynamicMesh(timeline) => timeline.evict_around(ts, window, margin),
            Topic::Path(timeline) => timeline.evict_around(ts, window, margin),
        }
    }
}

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
