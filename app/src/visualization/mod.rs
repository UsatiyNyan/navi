mod batch;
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

pub struct Visualization {
    shader: shader::Unlit,
    batch_smesh: batch::StaticMesh,
    batch_dmesh: batch::DynamicMesh,
    depth_texture: texture::Texture,
    camera: camera::Camera,
}

impl Visualization {
    pub fn new(handle: &render::Handle) -> Self {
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
        let shader = shader::Unlit::new(handle, camera.mvp());
        let batch_smesh = batch::StaticMesh::new(handle);
        let batch_dmesh = batch::DynamicMesh::new(handle);
        let depth_texture = texture::Texture::new_depth_texture(device, config, "Depth Texture");

        Self {
            shader,
            batch_smesh,
            batch_dmesh,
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
        let Some(root_frame_id) = resources.tf_store.lookup(&model.root_frame) else {
            anyhow::bail!("root_frame={} not found", &model.root_frame);
        };

        resources.mesh_store.upload(render_handle.device());

        let ts = buffer::Timestamp::now();
        let mut tf_batch = buffer::TransformBatch::new(&resources.tf_store, root_frame_id);

        for (topic_id, tl) in resources.smesh_topics.iter() {
            let topic_metadata = model.topics_metadata.smesh.get(&topic_id);
            let enabled = topic_metadata.map(|x| x.enabled).unwrap_or(true);
            if !enabled {
                continue;
            }
            for (item_ts, item) in tl.query_range_from_end(..ts) {
                if let Ok(tf_id) = tf_batch.request(item.frame_id, ts) {
                    self.batch_smesh.push(
                        tf_id,
                        item.mesh_id,
                        item.scale,
                        item.rotation,
                        item.translation,
                    );
                } else {
                    log::warn!(
                        "tf={} not found for item at {item_ts}",
                        resources.tf_store.name(item.frame_id)
                    );
                };
                if item.update_type == proto::UpdateType::Snapshot {
                    break;
                }
            }
        }

        for (topic_id, tl) in resources.dmesh_topics.iter() {
            let topic_metadata = model.topics_metadata.dmesh.get(&topic_id);
            let enabled = topic_metadata.map(|x| x.enabled).unwrap_or(true);
            if !enabled {
                continue;
            }
            for (item_ts, item) in tl.query_range_from_end(..ts) {
                if let Ok(tf_id) = tf_batch.request(item.frame_id, ts) {
                    self.batch_dmesh.push(topic_id, *item_ts, tf_id, &item.mesh);
                } else {
                    log::warn!(
                        "tf={} not found for item at {item_ts}",
                        resources.tf_store.name(item.frame_id)
                    );
                };
                if item.update_type == proto::UpdateType::Snapshot {
                    break;
                }
            }
        }

        let tf_frames: Box<_> = tf_batch.response().iter().map(|x| x.into()).collect();
        self.shader.set_transform_frames_buffer(
            render_handle.device(),
            render_handle.queue(),
            &tf_frames,
        );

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
            let batch_smesh = self.batch_smesh.finalize(render_handle);
            let batch_dmesh = self
                .batch_dmesh
                .finalize(render_handle, &mut render_frame.encoder);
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

            {
                let (mesh_id_and_range, instance_buffer) = batch_smesh;
                render_pass.set_vertex_buffer(1, instance_buffer.slice(..));

                for (mesh_id, instance_range) in mesh_id_and_range {
                    if let Some(mesh) = resources.mesh_store.get(*mesh_id) {
                        render_pass.draw_mesh_instanced(mesh, instance_range.clone());
                    }
                }
            }

            {
                let batch::DynamicMeshFinalize {
                    instance_buffer,
                    vertex_buffer,
                    index_buffer,
                    draws,
                } = batch_dmesh;
                if !draws.is_empty() {
                    render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                    render_pass.set_vertex_buffer(1, instance_buffer.slice(..));
                    render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    for (i, draw) in draws.iter().enumerate() {
                        let i = i as u32;
                        render_pass.draw_indexed(
                            draw.index_range(),
                            draw.as_base_vertex(),
                            i..(i + 1),
                        );
                    }
                }
            }
        }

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
