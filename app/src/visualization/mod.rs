mod batch;
pub(crate) mod camera;
pub(crate) mod data;
mod instance;
pub(crate) mod mesh;
mod shader;
mod texture;
pub(crate) mod transform;
mod vertex;

use crate::synthetic;

use super::app;
use lib::{buffer, render};
use mesh::DrawMesh;
use shader::UseBindings;
use std::collections::HashSet;

pub struct Visualization {
    shader: shader::UnlitShader,
    bindings: shader::UnlitBindings,
    batch_smesh: batch::StaticMesh,
    batch_dmesh: batch::DynamicMesh,
    batch_pcl: batch::PointCloud,
    batch_path: batch::Path,
    depth_texture: texture::Texture,
    camera: camera::Camera,
    helper: RenderHelper,
    gizmo_mesh_id: mesh::MeshId,
}

impl Visualization {
    pub fn new(handle: &render::Handle, resources: &mut app::Resources) -> Self {
        let device = handle.device();
        let config = handle.config();

        let camera = camera::Camera {
            eye: glam::Vec3::ZERO,
            target: glam::Vec3::Z,
            up: glam::Vec3::Y,
            viewport: viewport_from_config(config),
            fovy: 90.0f32.to_radians(),
            znear: 0.1,
            zfar: 100.0,
        };
        let bindings = shader::UnlitBindings::new(handle);
        let shader = shader::UnlitShader::new(handle, &bindings);
        let batch_smesh = batch::StaticMesh::new(handle);
        let batch_dmesh = batch::DynamicMesh::new(handle);
        let batch_pcl = batch::PointCloud::new(handle);
        let batch_path = batch::Path::new(handle);
        let depth_texture = texture::Texture::new_depth_texture(device, config, "Depth Texture");

        let gizmo_mesh_id = match resources.mesh_store.entry("navi_internal/gizmo") {
            mesh::MeshEntry::Occupied(entry) => entry.id(),
            mesh::MeshEntry::Vacant(entry) => entry.insert(synthetic::gizmo_mesh(0.5, 0.05)),
        };

        Self {
            shader,
            bindings,
            batch_smesh,
            batch_dmesh,
            batch_pcl,
            batch_path,
            depth_texture,
            camera,
            helper: Default::default(),
            gizmo_mesh_id,
        }
    }

    pub fn render(
        &mut self,
        model: &app::Model,
        render_handle: &mut render::Handle,
        resources: &mut app::Resources,
    ) -> anyhow::Result<()> {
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
        let result = self.render_inner(model, render_handle, resources, &mut render_frame);
        render_handle.end_frame(render_frame.surface, render_frame.encoder);

        result
    }

    fn render_inner(
        &mut self,
        model: &app::Model,
        render_handle: &mut render::Handle,
        resources: &mut app::Resources,
        render_frame: &mut render::BeginFrame,
    ) -> anyhow::Result<()> {
        let Some(root_frame_id) = resources.tf_store.lookup(&model.root_frame) else {
            anyhow::bail!("root_frame={} not found", &model.root_frame);
        };
        let Some(ts) = model.scrubber else {
            anyhow::bail!("no timestamp");
        };

        resources.mesh_store.upload(render_handle.device());

        let mut tf_batch = buffer::TransformBatch::new(&resources.tf_store, root_frame_id);

        let orbit = match &model.camera {
            camera::CameraModel::Orbit { topic, .. } => topic.clone(),
            camera::CameraModel::Fly { .. } => None,
        }
        // TODO: extrapolate and interpolate pose
        .and_then(|orbit_topic| resources.pose_topics.get(orbit_topic).query_last(ts))
        .and_then(|(_, pose)| {
            self.helper
                .request_tf(&resources.tf_store, &mut tf_batch, pose.frame_id, ts)
                .map(|tf_id| (tf_id, pose.tf))
        });

        for (topic_id, tl) in resources.pose_topics.iter() {
            let topic_metadata = model.topics_metadata.pose.get(&topic_id);
            let enabled = topic_metadata.map(|x| x.enabled).unwrap_or(true);
            if !enabled {
                continue;
            }
            if let Some((_item_ts, item)) = tl.query_last(ts)
                && let Some(tf_id) =
                    self.helper
                        .request_tf(&resources.tf_store, &mut tf_batch, item.frame_id, ts)
            {
                self.batch_smesh.push(
                    tf_id,
                    self.gizmo_mesh_id,
                    glam::Vec3::ONE,
                    item.tf.rotation.as_quat(),
                    item.tf.translation.as_vec3(),
                );
            }
        }

        for (topic_id, tl) in resources.smesh_topics.iter() {
            let topic_metadata = model.topics_metadata.smesh.get(&topic_id);
            let enabled = topic_metadata.map(|x| x.enabled).unwrap_or(true);
            if !enabled {
                continue;
            }
            for (_item_ts, item) in range_from_snapshot(tl, ts, |x| x.update_type) {
                // TODO: use item_ts, but it might create huge tf buffers
                if let Some(tf_id) =
                    self.helper
                        .request_tf(&resources.tf_store, &mut tf_batch, item.frame_id, ts)
                {
                    self.batch_smesh.push(
                        tf_id,
                        item.mesh_id,
                        item.scale,
                        item.rotation,
                        item.translation,
                    );
                }
            }
        }

        for (topic_id, tl) in resources.dmesh_topics.iter() {
            let topic_metadata = model.topics_metadata.dmesh.get(&topic_id);
            let enabled = topic_metadata.map(|x| x.enabled).unwrap_or(true);
            if !enabled {
                continue;
            }
            for (item_ts, item) in range_from_snapshot(tl, ts, |x| x.update_type) {
                if let Some(tf_id) =
                    self.helper
                        .request_tf(&resources.tf_store, &mut tf_batch, item.frame_id, ts)
                {
                    self.batch_dmesh.push(topic_id, *item_ts, tf_id, &item.mesh);
                };
            }
        }

        for (topic_id, tl) in resources.pcl_topics.iter() {
            let topic_metadata = model.topics_metadata.pcl.get(&topic_id);
            let enabled = topic_metadata.map(|x| x.enabled).unwrap_or(true);
            if !enabled {
                continue;
            }
            for (item_ts, item) in range_from_snapshot(tl, ts, |x| x.update_type) {
                if let Some(tf_id) =
                    self.helper
                        .request_tf(&resources.tf_store, &mut tf_batch, item.frame_id, ts)
                {
                    self.batch_pcl
                        .push(topic_id, *item_ts, tf_id, item.size_px, &item.vertices);
                };
            }
        }

        for (topic_id, tl) in resources.path_topics.iter() {
            let topic_metadata = model.topics_metadata.path.get(&topic_id);
            let enabled = topic_metadata.map(|x| x.enabled).unwrap_or(true);
            if !enabled {
                continue;
            }
            for (item_ts, item) in range_from_snapshot(tl, ts, |x| x.update_type) {
                if let Some(tf_id) =
                    self.helper
                        .request_tf(&resources.tf_store, &mut tf_batch, item.frame_id, ts)
                {
                    self.batch_path.push(
                        topic_id,
                        *item_ts,
                        tf_id,
                        item.normal.unwrap_or(camera::UP.as_vec3()),
                        item.width,
                        &item.vertices,
                        &item.starts,
                    );
                };
            }
        }

        let tf_frames = tf_batch.response();

        {
            match &model.camera {
                camera::CameraModel::Orbit {
                    rotation, offset, ..
                } => {
                    let orbit_tf = orbit
                        .map(|(tf_id, pose_tf)| {
                            buffer::Transform::compose(tf_frames[tf_id as usize], pose_tf)
                        })
                        .unwrap_or(buffer::Transform::identity());
                    self.camera.set_orbit(&orbit_tf, rotation, *offset);
                }
                camera::CameraModel::Fly {
                    translation,
                    yaw,
                    pitch,
                } => {
                    self.camera.set_fly(
                        translation,
                        &camera::CameraModel::fly_rotation(*yaw, *pitch),
                    );
                }
            }
            self.bindings.set_camera(
                render_handle.device(),
                render_handle.queue(),
                self.camera.uniform(),
            );
        }

        let gpu_tf_frames: Box<_> = tf_frames.iter().map(|x| x.into()).collect();
        self.bindings.set_transform_frames_buffer(
            render_handle.device(),
            render_handle.queue(),
            &gpu_tf_frames,
        );

        {
            let batch_smesh = self.batch_smesh.finalize(render_handle);
            let batch_dmesh = self
                .batch_dmesh
                .finalize(render_handle, &mut render_frame.encoder);
            let batch_pcl = self.batch_pcl.finalize(
                render_handle,
                &mut render_frame.encoder,
                self.bindings.point_cloud_buffer_mut(),
            );
            let batch_path = self.batch_path.finalize(
                render_handle,
                &mut render_frame.encoder,
                self.bindings.path_vertex_buffer_mut(),
            );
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
            render_pass.set_bindings(&self.bindings);
            render_pass.set_pipeline(self.shader.mesh_render_pipeline());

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

            render_pass.set_pipeline(self.shader.point_cloud_render_pipeline());
            {
                let batch::PointCloudFinalize {
                    instance_buffer,
                    draws,
                } = batch_pcl;
                if !draws.is_empty() {
                    render_pass.set_vertex_buffer(0, instance_buffer.slice(..));
                    for (i, draw) in draws.iter().enumerate() {
                        let i = i as u32;
                        render_pass.draw(draw.range(), i..(i + 1));
                    }
                }
            }

            let path_render_pipeline = match model.path_mode {
                app::PathMode::SDF => self.shader.path_sdf_render_pipeline(),
                app::PathMode::MITER => self.shader.path_miter_render_pipeline(),
            };
            render_pass.set_pipeline(path_render_pipeline);
            {
                let batch::PathFinalize {
                    instance_buffer,
                    draws,
                } = batch_path;
                if !draws.is_empty() {
                    render_pass.set_vertex_buffer(0, instance_buffer.slice(..));
                    for (i, draw) in draws.iter().enumerate() {
                        let i = i as u32;
                        render_pass.draw(draw.range(), i..(i + 1));
                    }
                }
            }
        }

        Ok(())
    }

    // TODO: this smells
    pub fn resize(&mut self, handle: &render::Handle) {
        self.depth_texture =
            texture::Texture::new_depth_texture(handle.device(), handle.config(), "Depth Texture");
        self.camera.viewport = viewport_from_config(handle.config());
        self.bindings
            .set_camera(handle.device(), handle.queue(), self.camera.uniform());
    }
}

fn viewport_from_config(config: &wgpu::SurfaceConfiguration) -> glam::Vec2 {
    glam::Vec2::new(config.width as f32, config.height as f32)
}

#[derive(Default)]
struct RenderHelper {
    missing_transform_frames: HashSet<buffer::FrameId>,
}

impl RenderHelper {
    fn request_tf<'a>(
        &mut self,
        tf_store: &buffer::TransformStore<transform::Transform>,
        tf_batch: &mut buffer::TransformBatch<'a, transform::Transform>,
        frame_id: buffer::FrameId,
        ts: buffer::Timestamp,
    ) -> Option<u32> {
        if let Ok(tf_id) = tf_batch.request(frame_id, ts) {
            self.missing_transform_frames.remove(&frame_id);
            Some(tf_id)
        } else {
            if self.missing_transform_frames.insert(frame_id) {
                let frame_name = tf_store.name(frame_id);
                log::warn!("tf={frame_name} not found for item at {ts}",);
            }
            None
        }
    }
}

fn range_from_snapshot<D, G: Fn(&D) -> proto::UpdateType>(
    tl: &buffer::Timeline<D>,
    ts: buffer::Timestamp,
    getter: G,
) -> impl Iterator<Item = (&buffer::Timestamp, &D)> {
    let mut start_ts = ts;
    for (item_ts, item) in tl.query_range_from_end(..=ts) {
        start_ts = *item_ts;
        if getter(item) == proto::UpdateType::Snapshot {
            break;
        }
    }
    tl.query_range(start_ts..=ts)
}
