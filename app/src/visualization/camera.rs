use super::{data, transform};
use lib::buffer;

pub const UP: glam::DVec3 = glam::DVec3::Y;
pub const FORWARD: glam::DVec3 = glam::DVec3::NEG_Z;
pub const RIGHT: glam::DVec3 = glam::DVec3::X;

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniform {
    mvp: glam::Mat4,
    viewport: glam::Vec2,
    padding0: [f32; 2],
}

impl CameraUniform {
    pub fn new(mvp: glam::Mat4, viewport: glam::Vec2) -> Self {
        Self {
            mvp,
            viewport,
            padding0: Default::default(),
        }
    }
}

pub struct Camera {
    pub eye: glam::Vec3,
    pub target: glam::Vec3,
    pub up: glam::Vec3,
    pub viewport: glam::Vec2,
    pub fovy: f32, // radians
    pub znear: f32,
    pub zfar: f32,
}

#[derive(Debug, Clone)]
pub enum CameraModel {
    Orbit {
        rotation: glam::DQuat,
        offset: f64,
        topic: Option<buffer::TopicId<data::Pose>>,
    },
    Fly {
        translation: glam::DVec3,
        yaw: f64,
        pitch: f64,
    },
}

impl CameraModel {
    pub fn fly_rotation(yaw: f64, pitch: f64) -> glam::DQuat {
        glam::DQuat::from_rotation_y(yaw) * glam::DQuat::from_rotation_x(pitch)
    }

    pub fn rotation(&self) -> glam::DQuat {
        match self {
            Self::Orbit { rotation, .. } => rotation.clone(),
            Self::Fly { yaw, pitch, .. } => Self::fly_rotation(*yaw, *pitch),
        }
    }
}

impl Camera {
    pub fn mvp(&self) -> glam::Mat4 {
        #[cfg(not(target_arch = "wasm32"))]
        use glam::camera::rh::proj::opengl::perspective;

        // directx and webgpu use the same perspective matrix
        #[cfg(target_arch = "wasm32")]
        use glam::camera::rh::proj::directx::perspective;

        let view = glam::camera::rh::view::look_at_mat4(self.eye, self.target, self.up);
        let proj = perspective(self.fovy, self.aspect(), self.znear, self.zfar);
        proj * view
    }

    pub fn set_orbit(
        &mut self,
        follow_tf: &transform::Transform,
        rotation: &glam::DQuat,
        offset: f64,
    ) {
        self.target = follow_tf.translation.as_vec3();
        self.eye = self.target - (rotation * FORWARD * offset).as_vec3();
    }

    // right-handed view: the camera looks towards -Z
    pub fn set_fly(&mut self, fly_tr: &glam::DVec3, fly_rot: &glam::DQuat) {
        self.eye = fly_tr.as_vec3();
        self.target = ((fly_rot * FORWARD) + fly_tr).as_vec3();
    }

    pub fn aspect(&self) -> f32 {
        self.viewport.x / self.viewport.y
    }

    pub fn uniform(&self) -> CameraUniform {
        CameraUniform::new(self.mvp(), self.viewport)
    }
}
