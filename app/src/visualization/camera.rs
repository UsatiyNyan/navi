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
    pub viewport: glam::Vec2,
    pub znear: f32,
    pub zfar: f32,
    pub mvp: glam::Mat4,
}

#[derive(Debug, Clone)]
pub struct CameraModel {
    pub yaw: f64,
    pub pitch: f64,
    pub fovy: f64, // radians
    pub mode: CameraMode,
}

#[derive(Debug, Clone)]
pub enum CameraMode {
    Orbit {
        offset: f64,
        topic: Option<buffer::TopicId<data::Pose>>,
    },
    Fly {
        eye: glam::DVec3,
    },
}

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, Default)]
    pub struct MovementInput: u8 {
        const ZERO = 0;
        const DOWN = 1;
        const UP = 1 << 1;
        const LEFT = 1 << 2;
        const RIGHT = 1 << 3;
        const BACK = 1 << 4;
        const FORWARD = 1 << 5;
    }
}

impl CameraModel {
    pub fn rotation(&self) -> glam::DQuat {
        Self::rotation_from_yaw_pitch(self.yaw, self.pitch)
    }

    fn rotation_from_yaw_pitch(yaw: f64, pitch: f64) -> glam::DQuat {
        glam::DQuat::from_rotation_y(yaw) * glam::DQuat::from_rotation_x(pitch)
    }

    pub fn follow_topic(&self) -> Option<buffer::TopicId<data::Pose>> {
        match &self.mode {
            CameraMode::Orbit { topic, .. } => *topic,
            CameraMode::Fly { .. } => None,
        }
    }

    pub fn calc_mvp(&self, camera: &Camera, orbit_tf: transform::Transform) -> glam::Mat4 {
        let rotation = self.rotation();
        let eye = match &self.mode {
            CameraMode::Orbit { offset, .. } => {
                orbit_tf.translation - (rotation * FORWARD * offset)
            }
            CameraMode::Fly { eye, .. } => *eye,
        };
        let view = glam::DMat4::from_rotation_translation(rotation, eye)
            .inverse()
            .as_mat4();
        let proj = camera.perspective(self.fovy as f32);
        proj * view
    }

    pub fn update_fovy(&mut self, delta: f64) {
        const MIN_FOVY: f64 = 15.0f64.to_radians();
        const MAX_FOVY: f64 = 120.0f64.to_radians();
        const SENSITIVITY: f64 = 10.0f64.to_radians();
        self.fovy = (self.fovy + delta * SENSITIVITY).clamp(MIN_FOVY, MAX_FOVY);
    }

    pub fn update_euler(&mut self, delta: glam::DVec2) {
        const SENSITIVITY: f64 = 0.1f64.to_radians();

        const PITCH_LIMIT: f64 = std::f64::consts::FRAC_PI_2;
        self.yaw -= delta.x * SENSITIVITY;
        self.pitch = (self.pitch - delta.y * SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    // TODO: store movement, apply on tick via velocity
    pub fn update_movement(&mut self, movement: MovementInput) {
        let eye = match &mut self.mode {
            CameraMode::Orbit { .. } => return,
            CameraMode::Fly { eye } => eye,
        };

        let rotation = Self::rotation_from_yaw_pitch(self.yaw, self.pitch);

        let mut delta = glam::DVec3::ZERO;
        if movement.intersects(MovementInput::DOWN) {
            delta -= UP;
        }
        if movement.intersects(MovementInput::UP) {
            delta += UP;
        }
        if movement.intersects(MovementInput::LEFT) {
            delta -= rotation * RIGHT;
        }
        if movement.intersects(MovementInput::RIGHT) {
            delta += rotation * RIGHT;
        }
        if movement.intersects(MovementInput::BACK) {
            delta -= rotation * FORWARD;
        }
        if movement.intersects(MovementInput::FORWARD) {
            delta += rotation * FORWARD;
        }

        const SENSITIVITY: f64 = 0.05;
        *eye += delta * SENSITIVITY;
    }
}

impl Camera {
    pub fn aspect(&self) -> f32 {
        self.viewport.x / self.viewport.y
    }

    pub fn perspective(&self, fovy: f32) -> glam::Mat4 {
        #[cfg(not(target_arch = "wasm32"))]
        use glam::camera::rh::proj::opengl::perspective;

        // directx and webgpu use the same perspective matrix
        #[cfg(target_arch = "wasm32")]
        use glam::camera::rh::proj::directx::perspective;

        perspective(fovy, self.aspect(), self.znear, self.zfar)
    }

    pub fn uniform(&self) -> CameraUniform {
        CameraUniform::new(self.mvp, self.viewport)
    }
}
