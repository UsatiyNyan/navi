use super::{ext, gpu_buffer::GpuBufferWithBinding};
use crate::visualization::{camera, transform};
use lib::render;

pub struct FrameBindings {
    transform_frames_buffer: GpuBufferWithBinding<transform::GpuTransform>,
    camera_buffer: GpuBufferWithBinding<camera::CameraUniform>,
}

impl FrameBindings {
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
        Self {
            transform_frames_buffer,
            camera_buffer,
        }
    }

    pub fn set_camera(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: camera::CameraUniform,
    ) {
        self.camera_buffer.write(device, queue, &[camera]);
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
}

impl ext::Bindings for FrameBindings {
    fn set_bind_groups(&self, render_pass: &mut wgpu::RenderPass) {
        render_pass.set_bind_group(0, self.transform_frames_buffer.binding().bind_group(), &[]);
        render_pass.set_bind_group(1, self.camera_buffer.binding().bind_group(), &[]);
    }

    fn create_pipeline_layout(&self, device: &wgpu::Device) -> wgpu::PipelineLayout {
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Render Pipeline Layout"),
            bind_group_layouts: &[
                Some(self.transform_frames_buffer.binding().bind_group_layout()),
                Some(self.camera_buffer.binding().bind_group_layout()),
            ],
            immediate_size: 0,
        })
    }
}
