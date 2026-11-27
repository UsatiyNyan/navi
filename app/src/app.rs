use super::{
    platform, synthetic,
    visualization::{data, mesh, transform},
};
use lib::{buffer, tea};

#[derive(Debug)]
pub(crate) struct BufferPayload {
    pub bytes: Box<[u8]>,
}

#[derive(Default)]
pub(crate) struct Resources {
    pub tf_store: buffer::TransformStore<transform::Transform>,
    pub pose_topics: buffer::TopicStore<data::Pose>,
    pub pcl_topics: buffer::TopicStore<data::PointCloud>,
    pub smesh_topics: buffer::TopicStore<data::StaticMesh>,
    pub dmesh_topics: buffer::TopicStore<data::DynamicMesh>,
    pub path_topics: buffer::TopicStore<data::Path>,
    pub mesh_store: mesh::MeshStore,
}

impl Resources {
    fn evict_around(&mut self, ts: buffer::Timestamp, window: buffer::Duration, margin: usize) {
        self.tf_store.evict_around(ts, window, margin);
        self.pose_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_around(ts, window, margin));
        self.pcl_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_around(ts, window, margin));
        self.smesh_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_around(ts, window, margin));
        self.dmesh_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_around(ts, window, margin));
        self.path_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_around(ts, window, margin));
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Message {
    Tick { dt: buffer::Duration },
    Scrub { cursor: buffer::Timestamp },
    SetPlayback(Playback),
    Ingested(Ingested),
}

pub(crate) struct Model {
    pub playback: Playback,
    pub scrubber: Option<buffer::Timestamp>,
    pub scrubber_range: ScrubberRange,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Playback {
    Live,
    Playing { speed: f64 },
    Paused,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Ingested {
    scrubber_range: ScrubberRange,
    // TODO: other metadata
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ScrubberRange {
    pub start: Option<buffer::Timestamp>,
    pub end: Option<buffer::Timestamp>,
}

impl ScrubberRange {
    pub fn accum_ts(&mut self, ts: buffer::Timestamp) {
        self.accum_ts_start(ts);
        self.accum_ts_end(ts);
    }
    pub fn accum_ts_start(&mut self, ts: buffer::Timestamp) {
        self.start = Some(match self.start {
            Some(value) => value.min(ts),
            None => ts,
        });
    }
    pub fn accum_ts_end(&mut self, ts: buffer::Timestamp) {
        self.end = Some(match self.end {
            Some(value) => value.max(ts),
            None => ts,
        });
    }
    pub fn accum_range(&mut self, other: Self) {
        self.start = Self::combine_start(self.start, other.start);
        self.end = Self::combine_end(self.end, other.end);
    }
    pub fn combine_start(
        a: Option<buffer::Timestamp>,
        b: Option<buffer::Timestamp>,
    ) -> Option<buffer::Timestamp> {
        match (a, b) {
            (None, None) => None,
            (None, Some(b)) => Some(b),
            (Some(a), None) => Some(a),
            (Some(a), Some(b)) => Some(a.min(b)),
        }
    }
    pub fn combine_end(
        a: Option<buffer::Timestamp>,
        b: Option<buffer::Timestamp>,
    ) -> Option<buffer::Timestamp> {
        match (a, b) {
            (None, None) => None,
            (None, Some(b)) => Some(b),
            (Some(a), None) => Some(a),
            (Some(a), Some(b)) => Some(a.max(b)),
        }
    }
}

impl tea::Model<Message> for Model {
    type Ext = platform::IngestExt;

    fn init() -> (Self, tea::Effects<Message, Self::Ext>) {
        (
            Self {
                playback: Playback::Live,
                scrubber: None,
                scrubber_range: Default::default(),
            },
            vec![Box::new(|cs: &tea::Capabilities<Message, Self::Ext>| {
                if let Some(ext) = cs.ext().upgrade() {
                    for payload in synthetic::live(buffer::Timestamp::now()) {
                        ext.ingest(payload);
                    }
                }
            })],
        )
    }

    fn update(&mut self, message: Message) -> tea::Effects<Message, Self::Ext> {
        match message {
            Message::Tick { dt } => {
                if let (Some(cursor), Playback::Playing { speed }) = (self.scrubber, self.playback)
                {
                    self.scrubber = Some(cursor + dt.mul_f64(speed));
                }
            }
            Message::Scrub { cursor } => {
                self.scrubber = Some(cursor);
                self.playback = Playback::Paused;
            }
            Message::SetPlayback(playback) => self.playback = playback,
            Message::Ingested(ingested) => {
                self.scrubber_range.accum_range(ingested.scrubber_range);
                if let Playback::Live = self.playback {
                    self.scrubber = self.scrubber_range.end;
                }
            }
        }
        Default::default()
    }
}

pub(crate) fn ingest(
    resources: &mut Resources,
    payload: BufferPayload,
) -> anyhow::Result<Ingested> {
    let fvec3 = |v: &proto::FVec3| glam::Vec3::new(v.x(), v.y(), v.z());
    let fquat = |q: &proto::FQuat| glam::Quat::from_xyzw(q.x(), q.y(), q.z(), q.w());

    let envelope = proto::root_as_envelope(&payload.bytes)?;

    let mut result = Ingested::default();

    if let Some(metadata) = envelope.body_as_metadata() {
        if let Some(log) = metadata.log() {
            if let Some(start) = log.start() {
                match timestamp(start) {
                    Ok(ts) => {
                        result.scrubber_range.accum_ts_start(ts);
                    }
                    Err(e) => {
                        log::error!("log.start {e}");
                    }
                }
            }
            if let Some(end) = log.end() {
                match timestamp(end) {
                    Ok(ts) => {
                        result.scrubber_range.accum_ts_end(ts);
                    }
                    Err(e) => {
                        log::error!("log.end {e}");
                    }
                }
            }
        }
        if let Some(meshes) = metadata.meshes() {
            for mesh in meshes {
                let vertices = mesh.vertices().iter().map(Into::into).collect();
                let indices = mesh.indices().iter().collect();
                let value = mesh::CpuMesh { vertices, indices };
                match resources.mesh_store.entry(mesh.mesh_id()) {
                    mesh::MeshEntry::Occupied(entry) => entry.assign(value),
                    mesh::MeshEntry::Vacant(entry) => {
                        let _ = entry.insert(value);
                    }
                }
            }
        }
    }

    if let Some(update) = envelope.body_as_update() {
        if let Some(transforms) = update.transforms() {
            for transform in transforms {
                let child_id = transform.child_frame_id();
                let parent_id = transform.parent_frame_id();
                let ts = match transform.ts().map(timestamp).transpose() {
                    Ok(ts) => ts,
                    Err(e) => {
                        log::error!("ts for tf {parent_id}<-{child_id}: {e}");
                        continue;
                    }
                };
                if let Some(ts) = ts {
                    result.scrubber_range.accum_ts(ts);
                }
                let child = resources.tf_store.intern(child_id);
                let parent = resources.tf_store.intern(parent_id);
                let tf = (transform.rotation(), transform.translation()).into();
                if resources.tf_store.insert(child, parent, ts, tf).is_some() {
                    log::warn!("tf {parent_id}<-{child_id} switched static/dynamic");
                }
            }
        }

        if let Some(poses) = update.poses() {
            for pose in poses {
                let topic_id = pose.topic_id();
                let Ok(ts) = timestamp(pose.ts())
                    .inspect_err(|e| log::error!("ts for topic={topic_id}: {e}"))
                else {
                    continue;
                };
                result.scrubber_range.accum_ts(ts);
                let frame_id = resources.tf_store.intern(pose.frame_id());
                let tf = (pose.rotation(), pose.translation()).into();
                resources
                    .pose_topics
                    .get_or_emplace(topic_id)
                    .insert(ts, data::Pose { frame_id, tf });
            }
        }

        if let Some(point_clouds) = update.point_clouds() {
            for point_cloud in point_clouds {
                let topic_id = point_cloud.topic_id();
                let Ok(ts) = timestamp(point_cloud.ts())
                    .inspect_err(|e| log::error!("ts for topic={topic_id}: {e}"))
                else {
                    continue;
                };
                result.scrubber_range.accum_ts(ts);
                let update_type = point_cloud.update_type();
                let frame_id = resources.tf_store.intern(point_cloud.frame_id());
                let vertices = point_cloud.vertices().iter().map(Into::into).collect();
                resources.pcl_topics.get_or_emplace(topic_id).insert(
                    ts,
                    data::PointCloud {
                        update_type,
                        frame_id,
                        vertices,
                    },
                );
            }
        }

        if let Some(dynamic_meshes) = update.dynamic_meshes() {
            for dynamic_mesh in dynamic_meshes {
                let topic_id = dynamic_mesh.topic_id();
                let Ok(ts) = timestamp(dynamic_mesh.ts())
                    .inspect_err(|e| log::error!("ts for topic={topic_id}: {e}"))
                else {
                    continue;
                };
                result.scrubber_range.accum_ts(ts);
                let update_type = dynamic_mesh.update_type();
                let frame_id = resources.tf_store.intern(dynamic_mesh.frame_id());
                let vertices = dynamic_mesh.vertices().iter().map(Into::into).collect();
                let indices = dynamic_mesh.indices().iter().collect();
                resources.dmesh_topics.get_or_emplace(topic_id).insert(
                    ts,
                    data::DynamicMesh {
                        update_type,
                        frame_id,
                        mesh: mesh::CpuMesh { vertices, indices },
                    },
                );
            }
        }

        if let Some(static_meshes) = update.static_meshes() {
            for static_mesh in static_meshes {
                let topic_id = static_mesh.topic_id();
                let Ok(ts) = timestamp(static_mesh.ts())
                    .inspect_err(|e| log::error!("ts for topic={topic_id}: {e}"))
                else {
                    continue;
                };
                result.scrubber_range.accum_ts(ts);
                let update_type = static_mesh.update_type();
                let frame_id = resources.tf_store.intern(static_mesh.frame_id());
                let mesh_id = match resources.mesh_store.entry(static_mesh.mesh_id()) {
                    mesh::MeshEntry::Occupied(entry) => entry.id(),
                    mesh::MeshEntry::Vacant(entry) => entry.reserve(),
                };
                resources.smesh_topics.get_or_emplace(topic_id).insert(
                    ts,
                    data::StaticMesh {
                        update_type,
                        frame_id,
                        mesh_id,
                        scale: fvec3(static_mesh.scale()),
                        rotation: fquat(static_mesh.rotation()),
                        translation: fvec3(static_mesh.translation()),
                    },
                );
            }
        }

        if let Some(paths) = update.paths() {
            for path in paths {
                let topic_id = path.topic_id();
                let Ok(ts) = timestamp(path.ts())
                    .inspect_err(|e| log::error!("ts for topic={topic_id}: {e}"))
                else {
                    continue;
                };
                result.scrubber_range.accum_ts(ts);
                let update_type = path.update_type();
                let frame_id = resources.tf_store.intern(path.frame_id());
                let normal = path.normal().map(fvec3).unwrap_or(glam::Vec3::Y); // up is Y
                let width = path.width();
                let vertices = path.vertices().iter().map(Into::into).collect();
                let starts = path.starts().iter().collect();
                resources.path_topics.get_or_emplace(topic_id).insert(
                    ts,
                    data::Path {
                        update_type,
                        frame_id,
                        normal,
                        width,
                        vertices,
                        starts,
                    },
                );
            }
        }
    }

    Ok(result)
}

fn timestamp(ts: &proto::Time) -> anyhow::Result<buffer::Timestamp> {
    let nsec = i32::try_from(ts.nsec())?;
    Ok(buffer::Timestamp::new(ts.sec(), nsec)?)
}
