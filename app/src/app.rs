use super::{
    platform, synthetic,
    visualization::{camera, data, mesh, transform},
};
use bitflags::Flags;
use lib::{buffer, tea};
use std::collections::HashMap;
use winit::{event as we, keyboard as wk};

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
    pub fn evict_around(&mut self, ts: buffer::Timestamp, window: buffer::Duration) {
        let pred = |ut| ut == proto::UpdateType::Snapshot;

        const DEFAULT_MARGIN: usize = 1;
        self.tf_store.evict_around(ts, window, DEFAULT_MARGIN);
        self.pose_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_around(ts, window, DEFAULT_MARGIN));
        self.pcl_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_preserve_by(ts, window, |v| pred(v.update_type)));
        self.smesh_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_preserve_by(ts, window, |v| pred(v.update_type)));
        self.dmesh_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_preserve_by(ts, window, |v| pred(v.update_type)));
        self.path_topics
            .iter_mut()
            .for_each(|(_, tl)| tl.evict_preserve_by(ts, window, |v| pred(v.update_type)));
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Tick { dt: buffer::Duration },

    SetPlaybackState(PlaybackState),
    SetPlaybackSpeed(f64),
    Scrub { scrubber: buffer::Duration },

    UserInput(UserInputMessage),

    Ingested(Ingested),
}

#[derive(Debug, Clone)]
pub(crate) enum UserInputMessage {
    Touch {
        id: u64,
        phase: we::TouchPhase,
        position: glam::DVec2,
    },
    CursorMoved {
        position: glam::DVec2,
    },
    MouseInput {
        button: we::MouseButton,
        is_pressed: bool,
    },
    MouseWheel {
        delta: glam::DVec2,
        is_virtual: bool,
    },
    Keyboard {
        key: wk::KeyCode,
        is_pressed: bool,
    },
    Focused(bool),
}

#[derive(Debug, Clone)]
pub(crate) struct Model {
    pub source_mode: SourceMode,

    pub playback_state: PlaybackState,
    pub playback_speed: f64,

    pub scrubber: buffer::Duration,
    pub scrubber_range: Option<ScrubberRange>,
    pub update_period: buffer::Duration,

    pub topics_metadata: TopicsMetadata,
    pub root_frame: String,
    pub user_input: UserInputModel,
    pub camera: camera::CameraModel,
    pub path_mode: PathMode,
    pub eviction_window: buffer::Duration,
    pub eviction_throttle: tea::Throttle,
}
impl Model {
    pub(crate) fn scrubber_ts(&self) -> Option<buffer::Timestamp> {
        self.scrubber_range.map(|r| r.start + self.scrubber)
    }
}

#[derive(Debug, Clone, Default)]
pub struct UserInputModel {
    button: Option<we::MouseButton>,
    cursor_position: Option<glam::DVec2>,
    movement: camera::MovementInput,
}
impl UserInputModel {
    fn is_active(&self) -> bool {
        !self.movement.is_empty()
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug)]
pub enum PathMode {
    SDF = 0,
    MITER = 1,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum SourceMode {
    Live,
    Log,
}
impl SourceMode {
    pub fn is_live(&self) -> bool {
        matches!(self, SourceMode::Live)
    }
    pub fn is_log(&self) -> bool {
        matches!(self, SourceMode::Log)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum PlaybackState {
    Playing,
    Paused,
}
impl PlaybackState {
    pub fn is_playing(&self) -> bool {
        matches!(self, PlaybackState::Playing)
    }
    pub fn is_paused(&self) -> bool {
        matches!(self, PlaybackState::Paused)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Ingested {
    update_range: Option<ScrubberRange>,
    metadata_range: Option<ScrubberRange>,
    new_topics: TopicsMetadata,
}

impl Ingested {
    fn accum_update_ts(&mut self, ts: buffer::Timestamp) {
        match &mut self.update_range {
            Some(range) => {
                range.start = range.start.min(ts);
                range.end = range.end.max(ts);
            }
            None => {
                self.update_range = Some(ScrubberRange { start: ts, end: ts });
            }
        }
    }

    fn set_metadata(&mut self, start: buffer::Timestamp, end: buffer::Timestamp) {
        self.metadata_range = Some(ScrubberRange { start, end });
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ScrubberRange {
    pub start: buffer::Timestamp,
    pub end: buffer::Timestamp,
}
impl ScrubberRange {
    pub fn duration(&self) -> buffer::Duration {
        self.end.duration_since(self.start)
    }
}

#[derive(Debug, Clone, Default)]
pub struct TopicsMetadata {
    pub pose: HashMap<buffer::TopicId<data::Pose>, TopicMetadata>,
    pub pcl: HashMap<buffer::TopicId<data::PointCloud>, TopicMetadata>,
    pub smesh: HashMap<buffer::TopicId<data::StaticMesh>, TopicMetadata>,
    pub dmesh: HashMap<buffer::TopicId<data::DynamicMesh>, TopicMetadata>,
    pub path: HashMap<buffer::TopicId<data::Path>, TopicMetadata>,
}

impl TopicsMetadata {
    fn update_from(&mut self, new_topics: TopicsMetadata) {
        TopicsMetadata::update_one_from(&mut self.pose, new_topics.pose);
        TopicsMetadata::update_one_from(&mut self.pcl, new_topics.pcl);
        TopicsMetadata::update_one_from(&mut self.smesh, new_topics.smesh);
        TopicsMetadata::update_one_from(&mut self.dmesh, new_topics.dmesh);
        TopicsMetadata::update_one_from(&mut self.path, new_topics.path);
    }
    fn update_one_from<D>(
        a: &mut HashMap<buffer::TopicId<D>, TopicMetadata>,
        mut b: HashMap<buffer::TopicId<D>, TopicMetadata>,
    ) {
        for (k, v) in b.drain() {
            a.entry(k).or_insert(v);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TopicMetadata {
    pub enabled: bool,
}

impl tea::Model<Message> for Model {
    type Ext = platform::IngestExt;
    type Sub = Subscription;

    fn init() -> (Self, tea::Effects<Message, Self::Ext>) {
        let ts = buffer::Timestamp::now();
        let ingest_effect = Box::new(move |cs: &tea::Capabilities<Message, Self::Ext>| {
            if let Some(ext) = cs.ext().upgrade() {
                for payload in synthetic::live(ts) {
                    ext.ingest(payload);
                }
            }
        });
        (
            Self {
                playback_state: PlaybackState::Paused,
                source_mode: SourceMode::Live,
                playback_speed: 1.0,

                scrubber: Default::default(),
                scrubber_range: Default::default(),
                update_period: buffer::Duration::from_millis(33),

                topics_metadata: Default::default(),
                root_frame: "/base_link".into(),
                user_input: Default::default(),
                camera: camera::CameraModel {
                    yaw: 0.0,
                    pitch: 0.0,
                    fovy: 90.0f64.to_radians(),
                    eye: Default::default(),
                    mode: camera::CameraMode::Fly,
                },
                path_mode: PathMode::MITER,
                eviction_window: buffer::Duration::from_secs(180),
                eviction_throttle: tea::Throttle::new(buffer::Duration::from_secs(1)),
            },
            vec![ingest_effect],
        )
    }

    fn update(&mut self, message: Message) -> tea::Effects<Message, Self::Ext> {
        #[allow(unused_mut)]
        let mut effects = tea::Effects::default();

        match message {
            Message::Tick { dt } => {
                if self.playback_state.is_playing()
                    && let Some(scrubber_range) = self.scrubber_range
                {
                    let scrubber = self.scrubber + dt.mul_f64(self.playback_speed);
                    self.scrubber = match self.source_mode {
                        SourceMode::Live => scrubber,
                        SourceMode::Log => scrubber.min(scrubber_range.duration()),
                    }
                    .max(Default::default());

                    if self.source_mode.is_live() && self.scrubber >= scrubber_range.duration() {
                        self.playback_speed = 1.0;
                    }

                    if self.eviction_throttle.tick(dt) {
                        let ts = match self.source_mode {
                            SourceMode::Live => self.scrubber_range.map(|r| r.end),
                            SourceMode::Log => self.scrubber_ts(),
                        };
                        if let Some(ts) = ts {
                            effects.push(Box::new(
                                move |cs: &tea::Capabilities<Message, Self::Ext>| {
                                    if let Some(ext) = cs.ext().upgrade() {
                                        ext.evict(ts);
                                    }
                                },
                            ));
                        }
                    }
                }
                if self.user_input.is_active() {
                    self.camera.update_movement(self.user_input.movement, dt);
                }
            }
            Message::Scrub { scrubber } => {
                if let Some(scrubber_range) = self.scrubber_range {
                    self.scrubber = scrubber.clamp(Default::default(), scrubber_range.duration());
                }
            }
            Message::SetPlaybackState(playback_state) => self.playback_state = playback_state,
            Message::SetPlaybackSpeed(playback_speed) => {
                const MIN_SPEED: f64 = 0.0;
                const MAX_SPEED: f64 = 64.0;
                self.playback_speed = if playback_speed.is_nan() {
                    1.0
                } else {
                    playback_speed.clamp(MIN_SPEED, MAX_SPEED)
                };
            }
            Message::Ingested(ingested) => {
                self.topics_metadata.update_from(ingested.new_topics);

                let prev_scrubber_range = self.scrubber_range;
                match self.source_mode {
                    SourceMode::Live => {
                        // In Live mode the only persistent storage is the local cache.
                        // That means only data within `eviction_window` is preserved.
                        // View shall present from Model a scrubber within `eviction_window`.

                        // metadata_range is ignored
                        let ingested_range = ingested.update_range;

                        // assert(eviction_window >= ingested_range)
                        if let Some(ingested_range) = ingested_range
                            && ingested_range.duration() > self.eviction_window
                        {
                            log::error!(
                                "trying to ingest longer duration of data={} than eviction_window={} allows, data will be lost in Live mode",
                                ingested_range.duration(),
                                self.eviction_window
                            );
                        }

                        let ingested_range = match (prev_scrubber_range, ingested_range) {
                            (None, None) => None,
                            (None, Some(y)) => Some(y),
                            (Some(x), None) => Some(x),
                            (Some(x), Some(y)) => Some(ScrubberRange {
                                start: x.start.min(y.start),
                                end: x.end.max(y.end),
                            }),
                        };
                        let scrubber_range = ingested_range.map(|r| ScrubberRange {
                            start: r.start.max(r.end - self.eviction_window),
                            end: r.end,
                        });

                        let scrubber_compensation = prev_scrubber_range
                            .zip(scrubber_range)
                            .map(|(x, y)| x.start.duration_until(y.start))
                            .unwrap_or_default();

                        self.scrubber = self
                            .scrubber
                            .saturating_sub(scrubber_compensation)
                            .max(Default::default());
                        self.scrubber_range = scrubber_range;
                    }
                    SourceMode::Log => {
                        // In Log mode metadata is known.
                        // On new metadata range - all data has been reset in ingest.

                        // update_range is ignored
                        let ingested_range = ingested.metadata_range;
                        match (&mut self.scrubber_range, ingested_range) {
                            (None, Some(ingested)) => {
                                self.scrubber_range = Some(ingested);
                            }
                            (Some(_), Some(other)) => {
                                self.scrubber_range = Some(other);
                                self.scrubber = Default::default();
                            }
                            _ => (),
                        }
                    }
                }
            }
            Message::UserInput(input) => match input {
                UserInputMessage::Touch {
                    id,
                    phase,
                    position,
                } => {
                    let _ = (id, phase, position);
                    // TODO
                }
                UserInputMessage::CursorMoved { position } => {
                    if let Some(prev_position) = self.user_input.cursor_position.replace(position)
                        && self.user_input.button.is_some()
                    {
                        let delta = position - prev_position;
                        self.camera.update_euler(delta);
                    }
                }
                UserInputMessage::MouseInput { button, is_pressed } => {
                    if is_pressed && self.user_input.button.is_none() {
                        self.user_input.button = Some(button);
                    }
                    if !is_pressed && self.user_input.button == Some(button) {
                        let _ = self.user_input.button.take();
                    }
                }
                UserInputMessage::MouseWheel { delta, is_virtual } => {
                    const UNITS_PER_LINE: f64 = 0.1;
                    const UNITS_PER_PIXEL: f64 = UNITS_PER_LINE / 40.0;
                    let delta = delta
                        * if is_virtual {
                            UNITS_PER_LINE
                        } else {
                            UNITS_PER_PIXEL
                        };
                    self.camera.update_fovy(delta.y);
                }
                UserInputMessage::Keyboard { key, is_pressed } => {
                    let movement = match key {
                        wk::KeyCode::KeyQ => camera::MovementInput::DOWN,
                        wk::KeyCode::KeyE => camera::MovementInput::UP,
                        wk::KeyCode::KeyA => camera::MovementInput::LEFT,
                        wk::KeyCode::KeyD => camera::MovementInput::RIGHT,
                        wk::KeyCode::KeyS => camera::MovementInput::BACK,
                        wk::KeyCode::KeyW => camera::MovementInput::FORWARD,
                        _ => camera::MovementInput::ZERO,
                    };
                    self.user_input.movement = if is_pressed {
                        self.user_input.movement.union(movement)
                    } else {
                        self.user_input.movement.difference(movement)
                    };
                }
                UserInputMessage::Focused(focused) => {
                    if focused {
                        // pass
                    } else {
                        self.user_input.movement.clear();
                    }
                }
            },
        }
        effects
    }

    fn subscriptions(&self) -> tea::Subscriptions<Self::Sub> {
        let mut subscriptions = tea::Subscriptions::default();

        if self.user_input.is_active() || self.playback_state.is_playing() {
            subscriptions.push(Subscription::Tick {
                dt: std::time::Duration::from_nanos_u128(self.update_period.as_nanos() as u128),
            });
        }

        subscriptions
    }

    fn subscribe(
        sub: &Self::Sub,
        cs: &tea::Capabilities<Message, Self::Ext>,
    ) -> impl lib::platform::PlatformFuture<()> + 'static {
        let sub = *sub;
        let emit = cs.emitter();

        async move {
            match sub {
                Subscription::Tick { dt } => {
                    let mut sleep = platform::MonotonicSleep::new(dt);
                    loop {
                        let delta = sleep.sleep().await;
                        let Some(emitter) = emit.upgrade() else {
                            break;
                        };
                        emitter.emit(Message::Tick {
                            dt: buffer::Duration::from_nanos_i128(delta.as_nanos() as i128),
                        });
                    }
                }
            }
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Hash)]
pub enum Subscription {
    Tick { dt: std::time::Duration },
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
            let start = timestamp(log.start()).inspect_err(|e| {
                log::error!("log.start {e}");
            });
            let end = timestamp(log.end()).inspect_err(|e| {
                log::error!("log.end {e}");
            });
            if let Ok(start) = start
                && let Ok(end) = end
            {
                if end >= start {
                    result.set_metadata(start, end);
                } else {
                    log::error!("log.end is before log.start");
                }
                // TODO: clear resources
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
                    result.accum_update_ts(ts);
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
                let Ok((ts, topic_id, tl, metadata)) =
                    parse_data_for_topic(pose.topic_id(), pose.ts(), &mut resources.pose_topics)
                else {
                    continue;
                };
                result.accum_update_ts(ts);
                if let Some(metadata) = metadata {
                    result.new_topics.pose.insert(topic_id, metadata);
                }
                tl.insert(
                    ts,
                    data::Pose {
                        frame_id: resources.tf_store.intern(pose.frame_id()),
                        tf: (pose.rotation(), pose.translation()).into(),
                    },
                );
            }
        }

        if let Some(point_clouds) = update.point_clouds() {
            for point_cloud in point_clouds {
                let Ok((ts, topic_id, tl, metadata)) = parse_data_for_topic(
                    point_cloud.topic_id(),
                    point_cloud.ts(),
                    &mut resources.pcl_topics,
                ) else {
                    continue;
                };
                result.accum_update_ts(ts);
                if let Some(metadata) = metadata {
                    result.new_topics.pcl.insert(topic_id, metadata);
                }
                tl.insert(
                    ts,
                    data::PointCloud {
                        update_type: point_cloud.update_type(),
                        frame_id: resources.tf_store.intern(point_cloud.frame_id()),
                        size_px: f32::max(point_cloud.size_px(), 1.0),
                        vertices: point_cloud.vertices().iter().map(Into::into).collect(),
                    },
                );
            }
        }

        if let Some(dynamic_meshes) = update.dynamic_meshes() {
            for dynamic_mesh in dynamic_meshes {
                let Ok((ts, topic_id, tl, metadata)) = parse_data_for_topic(
                    dynamic_mesh.topic_id(),
                    dynamic_mesh.ts(),
                    &mut resources.dmesh_topics,
                ) else {
                    continue;
                };
                result.accum_update_ts(ts);
                if let Some(metadata) = metadata {
                    result.new_topics.dmesh.insert(topic_id, metadata);
                }
                tl.insert(
                    ts,
                    data::DynamicMesh {
                        update_type: dynamic_mesh.update_type(),
                        frame_id: resources.tf_store.intern(dynamic_mesh.frame_id()),
                        mesh: mesh::CpuMesh {
                            vertices: dynamic_mesh.vertices().iter().map(Into::into).collect(),
                            indices: dynamic_mesh.indices().iter().collect(),
                        },
                    },
                );
            }
        }

        if let Some(static_meshes) = update.static_meshes() {
            for static_mesh in static_meshes {
                let Ok((ts, topic_id, tl, metadata)) = parse_data_for_topic(
                    static_mesh.topic_id(),
                    static_mesh.ts(),
                    &mut resources.smesh_topics,
                ) else {
                    continue;
                };
                result.accum_update_ts(ts);
                if let Some(metadata) = metadata {
                    result.new_topics.smesh.insert(topic_id, metadata);
                }
                let mesh_id = match resources.mesh_store.entry(static_mesh.mesh_id()) {
                    mesh::MeshEntry::Occupied(entry) => entry.id(),
                    mesh::MeshEntry::Vacant(entry) => entry.reserve(),
                };
                tl.insert(
                    ts,
                    data::StaticMesh {
                        update_type: static_mesh.update_type(),
                        frame_id: resources.tf_store.intern(static_mesh.frame_id()),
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
                let Ok((ts, topic_id, tl, metadata)) =
                    parse_data_for_topic(path.topic_id(), path.ts(), &mut resources.path_topics)
                else {
                    continue;
                };
                result.accum_update_ts(ts);
                if let Some(metadata) = metadata {
                    result.new_topics.path.insert(topic_id, metadata);
                }
                tl.insert(
                    ts,
                    data::Path {
                        update_type: path.update_type(),
                        frame_id: resources.tf_store.intern(path.frame_id()),
                        normal: path.normal().map(fvec3).and_then(|v| v.try_normalize()),
                        width: path.width(),
                        vertices: path.vertices().iter().map(Into::into).collect(),
                        starts: path.starts().iter().collect(),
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

#[allow(clippy::type_complexity)]
fn parse_data_for_topic<'a, D>(
    topic_id: &'a str,
    ts: &proto::Time,
    topic_store: &'a mut buffer::TopicStore<D>,
) -> anyhow::Result<(
    buffer::Timestamp,
    buffer::TopicId<D>,
    &'a mut buffer::Timeline<D>,
    Option<TopicMetadata>,
)> {
    let ts = timestamp(ts).inspect_err(|e| log::error!("ts for topic={topic_id}: {e}"))?;
    let (tid, tl, md) = match topic_store.entry(topic_id) {
        buffer::TopicEntry::Occupied(tid, tl) => (tid, tl, None),
        buffer::TopicEntry::Vacant(entry) => {
            let (tid, tl) = entry.emplace();
            (tid, tl, Some(TopicMetadata { enabled: true }))
        }
    };
    Ok((ts, tid, tl, md))
}
