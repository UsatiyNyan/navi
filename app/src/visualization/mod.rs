mod camera;
pub(crate) mod data;
mod instance;
pub(crate) mod mesh;
mod shader;
mod texture;
pub(crate) mod transform;
mod vertex;

use super::app;
use lib::{buffer, render};
use mesh::DrawMesh;
use shader::UseShader;
use wgpu::{self, util::DeviceExt};

struct Scene {
    mesh_id: mesh::MeshId,
    instance_buffer: wgpu::Buffer,
}

pub struct Visualization {
    shader: shader::Unlit,
    scene: Scene,

    depth_texture: texture::Texture,

    camera: camera::Camera,
}

impl Visualization {
    pub fn new(handle: &render::Handle, resources: &mut app::Resources) -> Self {
        let device = handle.device();
        let config = handle.config();

        let camera = camera::Camera {
            eye: (1.0, 1.0, 2.0).into(),
            target: (0.0, 0.0, 0.0).into(),
            up: glam::Vec3::Y,
            aspect: aspect_from_config(config),
            fovy: 45.0,
            znear: 0.1,
            zfar: 100.0,
        };

        let shader = shader::Unlit::new(device, handle, camera.mvp());

        const INSTANCES: &[instance::Instance] = &[instance::Instance {
            translation: [0.0, 0.0, 0.0],
            frame: 0,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }];

        let instance_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Instance Buffer"),
            contents: bytemuck::cast_slice(INSTANCES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let mesh_id = match resources.mesh_store.entry("cube") {
            mesh::MeshEntry::Occupied(entry) => entry.id(),
            mesh::MeshEntry::Vacant(entry) => entry.reserve(),
        };

        let scene = Scene {
            mesh_id,
            instance_buffer,
        };

        let depth_texture = texture::Texture::new_depth_texture(device, config, "Depth Texture");

        Self {
            shader,
            scene,
            depth_texture,
            camera,
        }
    }

    pub fn render(
        &mut self,
        model: &app::Model,
        render_handle: &mut render::Handle,
        resources: &mut app::Resources,
    ) -> anyhow::Result<()> {
        resources.mesh_store.upload(render_handle.device());

        let Some(root_frame_id) = resources.tf_store.lookup(&model.root_frame) else {
            anyhow::bail!("root_frame={} not found", &model.root_frame);
        };

        let mut tf_batch = buffer::TransformBatch::new(&resources.tf_store, root_frame_id);

        // TODO: remove
        let tf_id = tf_batch
            .request(root_frame_id, buffer::Timestamp::now())
            .map_err(|e| anyhow::format_err!("{e:?}"))?;
        assert!(tf_id == 0);

        let mut render_frame = match render_handle.begin_frame() {
            Ok(frame) => frame,
            Err(error) => match error {
                render::BeginFrameError::Skip => {
                    return Ok(());
                }
                render::BeginFrameError::Retry => {
                    render_handle.request_redraw();
                    return Ok(());
                }
                render::BeginFrameError::Lost => anyhow::bail!("Lost render handle"),
            },
        };

        {
            let mut render_pass =
                render_frame
                    .encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Render Pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &render_frame.view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &self.depth_texture.view,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.0),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });
            render_pass.set_shader(&self.shader);
            render_pass.set_vertex_buffer(1, self.scene.instance_buffer.slice(..));

            if let Some(mesh) = resources.mesh_store.get(self.scene.mesh_id) {
                render_pass.draw_mesh_instanced(mesh, 0..1);
            }
        }

        let tf_frames: Box<_> = tf_batch.response().iter().map(|x| x.into()).collect();
        self.shader.set_transform_frames_buffer(
            render_handle.device(),
            render_handle.queue(),
            &tf_frames,
        );

        render_handle.end_frame(render_frame.surface, render_frame.encoder);
        Ok(())
    }

    // TODO: this smells
    pub fn resize(&mut self, handle: &render::Handle) {
        self.depth_texture =
            texture::Texture::new_depth_texture(handle.device(), handle.config(), "Depth Texture");
        self.camera.aspect = aspect_from_config(handle.config());
        self.shader.set_mvp(handle.queue(), self.camera.mvp());
    }
}

fn aspect_from_config(config: &wgpu::SurfaceConfiguration) -> f32 {
    config.width as f32 / config.height as f32
}
