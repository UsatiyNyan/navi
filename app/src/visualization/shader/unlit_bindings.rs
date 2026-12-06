use super::{ext, gpu_buffer::GpuBufferWithBinding};
use crate::visualization::{camera, transform, vertex};
use lib::render;

pub struct UnlitBindings {
    transform_frames_buffer: GpuBufferWithBinding<transform::GpuTransform>,
    camera_buffer: GpuBufferWithBinding<camera::CameraUniform>,
    point_cloud_buffer: GpuBufferWithBinding<vertex::UnlitVertex>,
    path_vertex_buffer: GpuBufferWithBinding<vertex::UnlitVertex>,
}

impl UnlitBindings {
    pub fn new(handle: &render::Handle) -> Self {
        let device = handle.device();
        let transform_frames_buffer = GpuBufferWithBinding::<transform::GpuTransform>::new(
            device,
            "Tranform Frames",
            wgpu::BufferUsages::STORAGE,
        );
        let camera_buffer = GpuBufferWithBinding::<camera::CameraUniform>::new(
            device,
            "Camera",
            wgpu::BufferUsages::UNIFORM,
        );
        let point_cloud_buffer = GpuBufferWithBinding::<vertex::UnlitVertex>::new(
            device,
            "Point Cloud",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let path_vertex_buffer = GpuBufferWithBinding::<vertex::UnlitVertex>::new(
            device,
            "Path Vertex",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        Self {
            transform_frames_buffer,
            camera_buffer,
            point_cloud_buffer,
            path_vertex_buffer,
        }
    }

    pub fn set_transform_frames_buffer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        transform_frames: &[transform::GpuTransform],
    ) {
        self.transform_frames_buffer
            .write(device, queue, transform_frames);
    }

    pub fn set_camera(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: camera::CameraUniform,
    ) {
        self.camera_buffer.write(device, queue, &[camera]);
    }

    pub fn point_cloud_buffer_mut(&mut self) -> &mut GpuBufferWithBinding<vertex::UnlitVertex> {
        &mut self.point_cloud_buffer
    }

    pub fn path_vertex_buffer_mut(&mut self) -> &mut GpuBufferWithBinding<vertex::UnlitVertex> {
        &mut self.path_vertex_buffer
    }
}

impl ext::Bindings for UnlitBindings {
    fn set_bind_groups(&self, render_pass: &mut wgpu::RenderPass) {
        render_pass.set_bind_group(0, self.transform_frames_buffer.binding().bind_group(), &[]);
        render_pass.set_bind_group(1, self.camera_buffer.binding().bind_group(), &[]);
        render_pass.set_bind_group(2, self.point_cloud_buffer.binding().bind_group(), &[]);
        render_pass.set_bind_group(3, self.path_vertex_buffer.binding().bind_group(), &[]);
    }

    fn create_pipeline_layout(&self, device: &wgpu::Device) -> wgpu::PipelineLayout {
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Render Pipeline Layout"),
            bind_group_layouts: &[
                Some(self.transform_frames_buffer.binding().bind_group_layout()),
                Some(self.camera_buffer.binding().bind_group_layout()),
                Some(self.point_cloud_buffer.binding().bind_group_layout()),
                Some(self.path_vertex_buffer.binding().bind_group_layout()),
            ],
            immediate_size: 0,
        })
    }
}
