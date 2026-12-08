use super::transform;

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

    // right-handed view: the camera looks towards -Z
    pub fn set_transform(&mut self, tf: transform::Transform) {
        self.eye = tf.translation.as_vec3();
        self.target = tf.apply_to_dvec3(glam::DVec3::NEG_Z).as_vec3();
    }

    pub fn aspect(&self) -> f32 {
        self.viewport.x / self.viewport.y
    }

    pub fn uniform(&self) -> CameraUniform {
        CameraUniform::new(self.mvp(), self.viewport)
    }
}
