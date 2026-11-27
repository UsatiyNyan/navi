use super::{
    platform,
    visualization::{data, mesh, transform},
};
use lib::{buffer, tea};

#[derive(Debug, Clone, Copy)]
pub(crate) enum BufferPayload {
    BufferPayload,
    // TODO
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
                playback: Playback::Paused,
                scrubber: None,
                scrubber_range: Default::default(),
            },
            Default::default(),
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

pub(crate) fn ingest(resources: &mut Resources, payload: BufferPayload) -> Message {
    todo!()
}
