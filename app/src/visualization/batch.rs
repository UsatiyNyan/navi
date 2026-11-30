use super::{instance, mesh, shader};
use lib::render;
use std::ops::Range;

pub struct StaticMesh {
    instance_buffer: shader::GpuBuffer<instance::Instance>,
    pending: Vec<(mesh::MeshId, instance::Instance)>,
    staging: Vec<instance::Instance>,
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
            instance::Instance {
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
