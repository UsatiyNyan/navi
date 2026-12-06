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

pub struct DynamicMesh {
    instance_buffer: shader::GpuBuffer<instance::MeshInstance>,
    vertex_buffer: shader::GpuBuffer<vertex::UnlitVertex>,
    index_buffer: shader::GpuBuffer<u32>,
    instances: Vec<instance::MeshInstance>,
    vertices: Vec<vertex::UnlitVertex>,
    indices: Vec<u32>,
    draws: Vec<DynamicMeshDraw>,
    draws_finalized: Vec<DynamicMeshDraw>,
    cached_entries: Vec<(buffer::TopicId<data::DynamicMesh>, buffer::Timestamp)>,
    current_entries: Vec<(buffer::TopicId<data::DynamicMesh>, buffer::Timestamp)>,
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
            cached_entries: Default::default(),
            current_entries: Default::default(),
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

        let base_vertex = self.vertices.len() as u32;
        let first_index = self.indices.len() as u32;

        self.current_entries.push((topic, ts));
        self.instances.push(instance::MeshInstance {
            translation: glam::Vec3::ZERO.to_array(),
            frame,
            rotation: glam::Quat::IDENTITY.to_array(),
            scale: glam::Vec3::ONE.to_array(),
        });
        self.vertices.extend(&mesh.vertices);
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
        let cached_count = self
            .cached_entries
            .iter()
            .zip(&self.current_entries)
            .map_while(|(cached_entry, current_entry)| {
                if cached_entry == current_entry {
                    Some(())
                } else {
                    None
                }
            })
            .count();
        std::mem::swap(&mut self.cached_entries, &mut self.current_entries);
        self.current_entries.clear();

        self.instance_buffer
            .write(handle.device(), handle.queue(), &self.instances);

        if cached_count == self.cached_entries.len() {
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
        self.instances.clear();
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

pub struct PointCloud {
    instance_buffer: shader::GpuBuffer<instance::PointCloudInstance>,
    vertex_buffer: shader::GpuBuffer<vertex::UnlitVertex>,
}
