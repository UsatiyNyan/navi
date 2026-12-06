// TODO if needs optimizations:
//
// VB/IB Arenas for DynamicMesh:
// - use base_vertex and first_index for offsets
// - could be a RingBuffer (to evict oldest uploads), or LRU (but then we have fragmentation)
// - would need FreeList
// > Looks like reimpl of a typical allocator.
//
// DynamicMesh::push can avoid copying mesh if cached:
// - compare with input cached[current.len()]

use super::{data, instance, mesh, shader, vertex};
use lib::{buffer, render};
use std::ops::Range;

pub struct StaticMesh {
    instance_buffer: shader::GpuBuffer<instance::MeshInstance>,
    pending: Vec<(mesh::MeshId, instance::MeshInstance)>,
    staging: Vec<instance::MeshInstance>,
    ranges: Vec<(mesh::MeshId, Range<u32>)>,
}

impl StaticMesh {
    pub fn new(handle: &render::Handle) -> Self {
        Self {
            instance_buffer: shader::GpuBuffer::new(
                handle.device(),
                "Static Instance Buffer",
                wgpu::BufferUsages::VERTEX,
            ),
            pending: Default::default(),
            staging: Default::default(),
            ranges: Default::default(),
        }
    }

    pub fn push(
        &mut self,
        frame: u32,
        mesh_id: mesh::MeshId,
        scale: glam::Vec3,
        rotation: glam::Quat,
        translation: glam::Vec3,
    ) {
        self.pending.push((
            mesh_id,
            instance::MeshInstance {
                translation: translation.to_array(),
                frame,
                rotation: rotation.to_array(),
                scale: scale.to_array(),
            },
        ));
    }

    pub fn finalize(
        &mut self,
        handle: &render::Handle,
    ) -> (&[(mesh::MeshId, Range<u32>)], &wgpu::Buffer) {
        self.pending.sort_unstable_by_key(|(mesh_id, _)| *mesh_id);
        self.staging.clear();
        self.ranges.clear();
        for chunk in self
            .pending
            .chunk_by(|(mesh_id_a, _), (mesh_id_b, _)| mesh_id_a == mesh_id_b)
        {
            let start = self.staging.len() as u32;
            self.staging
                .extend(chunk.iter().map(|(_, instance)| *instance));
            let (mesh_id, _) = chunk[0];
            self.ranges
                .push((mesh_id, start..self.staging.len() as u32));
        }
        self.pending.clear();
        self.instance_buffer
            .write(handle.device(), handle.queue(), &self.staging);
        (&self.ranges, self.instance_buffer.buffer())
    }
}

// TODO: batch for dmesh and pcl should be per-topic
pub struct DynamicMesh {
    instance_buffer: shader::GpuBuffer<instance::MeshInstance>,
    vertex_buffer: shader::GpuBuffer<vertex::UnlitVertex>,
    index_buffer: shader::GpuBuffer<u32>,
    instances: Vec<instance::MeshInstance>,
    vertices: Vec<vertex::UnlitVertex>,
    indices: Vec<u32>,
    draws: Vec<DynamicMeshDraw>,
    draws_finalized: Vec<DynamicMeshDraw>,
    entries: EntriesBookkeeping<data::DynamicMesh>,
}

#[derive(Default, Clone, Copy)]
pub struct DynamicMeshDraw {
    pub first_index: u32,
    pub last_index: u32,
    pub base_vertex: u32,
}

impl DynamicMeshDraw {
    pub fn index_range(&self) -> Range<u32> {
        self.first_index..self.last_index
    }
    pub fn as_base_vertex(&self) -> i32 {
        self.base_vertex as i32
    }
}

pub struct DynamicMeshFinalize<'a> {
    pub instance_buffer: &'a wgpu::Buffer,
    pub vertex_buffer: &'a wgpu::Buffer,
    pub index_buffer: &'a wgpu::Buffer,
    pub draws: &'a [DynamicMeshDraw],
}

impl DynamicMesh {
    pub fn new(handle: &render::Handle) -> Self {
        let device = handle.device();
        Self {
            instance_buffer: shader::GpuBuffer::new(
                device,
                "Dynamic Instance Buffer",
                wgpu::BufferUsages::VERTEX,
            ),
            vertex_buffer: shader::GpuBuffer::new(
                device,
                "Dynamic VB",
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
            ),
            index_buffer: shader::GpuBuffer::new(
                device,
                "Dynamic IB",
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_SRC,
            ),
            instances: Default::default(),
            vertices: Default::default(),
            indices: Default::default(),
            draws: Default::default(),
            draws_finalized: Default::default(),
            entries: Default::default(),
        }
    }

    pub fn push(
        &mut self,
        topic: buffer::TopicId<data::DynamicMesh>,
        ts: buffer::Timestamp,
        frame: u32,
        mesh: &mesh::CpuMesh,
    ) {
        if mesh.indices.is_empty() {
            return;
        }

        self.entries.push(topic, ts);
        self.instances.push(instance::MeshInstance {
            translation: glam::Vec3::ZERO.to_array(),
            frame,
            rotation: glam::Quat::IDENTITY.to_array(),
            scale: glam::Vec3::ONE.to_array(),
        });

        let base_vertex = self.vertices.len() as u32;
        self.vertices.extend(&mesh.vertices);

        let first_index = self.indices.len() as u32;
        self.indices.extend(&mesh.indices);
        let last_index = self.indices.len() as u32;

        self.draws.push(DynamicMeshDraw {
            first_index,
            last_index,
            base_vertex,
        });
    }

    pub fn finalize<'a>(
        &'a mut self,
        handle: &render::Handle,
        encoder: &mut wgpu::CommandEncoder,
    ) -> DynamicMeshFinalize<'a> {
        self.instance_buffer
            .write(handle.device(), handle.queue(), &self.instances);
        self.instances.clear();

        let (cached_count, current_count) = self.entries.finalize();
        if cached_count == current_count {
            // pass
        } else if cached_count > 0 {
            let draw = self.draws[cached_count];
            let base_vertex = draw.base_vertex as usize;
            self.vertex_buffer.extend(
                handle.device(),
                handle.queue(),
                encoder,
                Some(base_vertex as u64),
                &self.vertices[base_vertex..],
            );
            let first_index = draw.first_index as usize;
            self.index_buffer.extend(
                handle.device(),
                handle.queue(),
                encoder,
                Some(first_index as u64),
                &self.indices[first_index..],
            );
        } else {
            self.vertex_buffer
                .write(handle.device(), handle.queue(), &self.vertices);
            self.index_buffer
                .write(handle.device(), handle.queue(), &self.indices);
        }
        self.vertices.clear();
        self.indices.clear();

        std::mem::swap(&mut self.draws_finalized, &mut self.draws);
        self.draws.clear();

        DynamicMeshFinalize {
            instance_buffer: self.instance_buffer.buffer(),
            vertex_buffer: self.vertex_buffer.buffer(),
            index_buffer: self.index_buffer.buffer(),
            draws: &self.draws_finalized,
        }
    }
}

// TODO: batch for dmesh and pcl should be per-topic
pub struct PointCloud {
    instance_buffer: shader::GpuBuffer<instance::PointCloudInstance>,
    instances: Vec<instance::PointCloudInstance>,
    vertices: Vec<vertex::UnlitVertex>,
    draws: Vec<PointCloudDraw>,
    draws_finalized: Vec<PointCloudDraw>,
    entries: EntriesBookkeeping<data::PointCloud>,
}

#[derive(Default, Clone, Copy)]
pub struct PointCloudDraw {
    pub first_vertex: u32,
    pub last_vertex: u32,
}

impl PointCloudDraw {
    pub fn range(&self) -> Range<u32> {
        (6 * self.first_vertex)..(6 * self.last_vertex)
    }
}

pub struct PointCloudFinalize<'a> {
    pub instance_buffer: &'a wgpu::Buffer,
    pub draws: &'a [PointCloudDraw],
}

impl PointCloud {
    pub fn new(handle: &render::Handle) -> Self {
        let device = handle.device();
        Self {
            instance_buffer: shader::GpuBuffer::new(
                device,
                "Point Cloud Instance Buffer",
                wgpu::BufferUsages::VERTEX,
            ),
            instances: Default::default(),
            vertices: Default::default(),
            draws: Default::default(),
            draws_finalized: Default::default(),
            entries: Default::default(),
        }
    }

    pub fn push(
        &mut self,
        topic: buffer::TopicId<data::PointCloud>,
        ts: buffer::Timestamp,
        frame: u32,
        size_px: f32,
        vertices: &[vertex::UnlitVertex],
    ) {
        if vertices.is_empty() {
            return;
        }

        self.entries.push(topic, ts);
        self.instances
            .push(instance::PointCloudInstance { frame, size_px });

        let first_vertex = self.vertices.len() as u32;
        self.vertices.extend(vertices);
        let last_vertex = self.vertices.len() as u32;

        self.draws.push(PointCloudDraw {
            first_vertex,
            last_vertex,
        });
    }

    pub fn finalize<'a>(
        &'a mut self,
        handle: &render::Handle,
        encoder: &mut wgpu::CommandEncoder,
        vertex_buffer: &mut shader::GpuBufferWithBinding<vertex::UnlitVertex>,
    ) -> PointCloudFinalize<'a> {
        self.instance_buffer
            .write(handle.device(), handle.queue(), &self.instances);

        let (cached_count, current_count) = self.entries.finalize();
        if cached_count == current_count {
            // pass
        } else if cached_count > 0 {
            let draw = self.draws[cached_count];
            let first_vertex = draw.first_vertex as usize;
            vertex_buffer.extend(
                handle.device(),
                handle.queue(),
                encoder,
                Some(first_vertex as u64),
                &self.vertices[first_vertex..],
            );
        } else {
            vertex_buffer.write(handle.device(), handle.queue(), &self.vertices);
        }
        self.instances.clear();
        self.vertices.clear();

        std::mem::swap(&mut self.draws_finalized, &mut self.draws);
        self.draws.clear();

        PointCloudFinalize {
            instance_buffer: self.instance_buffer.buffer(),
            draws: &self.draws_finalized,
        }
    }
}

// TODO: batch should be per-topic
pub struct Path {
    instance_buffer: shader::GpuBuffer<instance::PathInstance>,
    instances: Vec<instance::PathInstance>,
    vertices: Vec<vertex::UnlitVertex>,
    draws: Vec<PathDraw>,
    draws_finalized: Vec<PathDraw>,
    entries: EntriesBookkeeping<data::Path>,
}

#[derive(Default, Clone, Copy)]
pub struct PathDraw {
    pub base_vertex: u32,
    pub first_vertex: u32,
    pub last_vertex: u32,
}

impl PathDraw {
    pub fn range(&self) -> Range<u32> {
        (6 * self.first_vertex)..(6 * self.last_vertex)
    }
}

pub struct PathFinalize<'a> {
    pub instance_buffer: &'a wgpu::Buffer,
    pub draws: &'a [PathDraw],
}

impl Path {
    pub fn new(handle: &render::Handle) -> Self {
        let device = handle.device();
        Self {
            instance_buffer: shader::GpuBuffer::new(
                device,
                "Path Instance Buffer",
                wgpu::BufferUsages::VERTEX,
            ),
            instances: Default::default(),
            vertices: Default::default(),
            draws: Default::default(),
            draws_finalized: Default::default(),
            entries: Default::default(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        topic: buffer::TopicId<data::Path>,
        ts: buffer::Timestamp,
        frame: u32,
        normal: glam::Vec3,
        width: f32,
        vertices: &[vertex::UnlitVertex],
        starts: &[u32],
    ) {
        if vertices.is_empty() || starts.is_empty() {
            return;
        }

        let base_vertex = self.vertices.len() as u32;
        let additional_vertex_count = vertices.len() as u32;
        let old_instance_count = self.instances.len();

        // spread entries, instances and draws per polyline
        self.entries.reserve(starts.len());
        self.instances.reserve(starts.len());
        self.draws.reserve(starts.len());
        for i in 0..starts.len() {
            let first_starts = starts[i];
            let last_starts = starts
                .get(i + 1)
                .cloned()
                .unwrap_or(additional_vertex_count);
            if first_starts.saturating_add(1) >= last_starts
                || first_starts > additional_vertex_count
                || last_starts > additional_vertex_count
            {
                continue;
            }

            let first_vertex = base_vertex + first_starts;
            let last_vertex = base_vertex + last_starts - 1;

            self.entries.push(topic, ts);
            self.instances.push(instance::PathInstance {
                frame,
                width,
                first_vertex,
                last_vertex,
                normal: normal.to_array(),
            });
            self.draws.push(PathDraw {
                base_vertex,
                first_vertex,
                last_vertex,
            });
        }

        if old_instance_count < self.instances.len() {
            self.vertices.extend(vertices);
        }
    }

    pub fn finalize<'a>(
        &'a mut self,
        handle: &mut render::Handle,
        encoder: &mut wgpu::CommandEncoder,
        vertex_buffer: &mut shader::GpuBufferWithBinding<vertex::UnlitVertex>,
    ) -> PathFinalize<'a> {
        self.instance_buffer
            .write(handle.device(), handle.queue(), &self.instances);
        self.instances.clear();

        let (cached_count, current_count) = self.entries.finalize();
        if cached_count == current_count {
            // pass
        } else if cached_count > 0 {
            let draw = self.draws[cached_count];
            let base_vertex = draw.base_vertex as usize;
            vertex_buffer.extend(
                handle.device(),
                handle.queue(),
                encoder,
                Some(base_vertex as u64),
                &self.vertices[base_vertex..],
            );
        } else {
            vertex_buffer.write(handle.device(), handle.queue(), &self.vertices);
        }
        self.vertices.clear();

        std::mem::swap(&mut self.draws_finalized, &mut self.draws);
        self.draws.clear();

        PathFinalize {
            instance_buffer: self.instance_buffer.buffer(),
            draws: &self.draws_finalized,
        }
    }
}

struct EntriesBookkeeping<D> {
    cached: Vec<(buffer::TopicId<D>, buffer::Timestamp)>,
    current: Vec<(buffer::TopicId<D>, buffer::Timestamp)>,
}

impl<D> Default for EntriesBookkeeping<D> {
    fn default() -> Self {
        Self {
            cached: Default::default(),
            current: Default::default(),
        }
    }
}

impl<D> EntriesBookkeeping<D> {
    pub fn reserve(&mut self, additional: usize) {
        self.current.reserve(additional);
    }

    pub fn push(&mut self, topic: buffer::TopicId<D>, ts: buffer::Timestamp) {
        self.current.push((topic, ts));
    }

    pub fn finalize(&mut self) -> (usize, usize) {
        let cached_count = self
            .cached
            .iter()
            .zip(&self.current)
            .map_while(
                |(cached, current)| {
                    if cached == current { Some(()) } else { None }
                },
            )
            .count();
        let current_count = self.current.len();
        std::mem::swap(&mut self.cached, &mut self.current);
        self.current.clear();
        (cached_count, current_count)
    }
}
