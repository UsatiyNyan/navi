#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuTransform {
    pub rotation: [f32; 4],
    pub translation: [f32; 3],
    pub padding0: u32,
}

impl From<&Transform> for GpuTransform {
    fn from(value: &Transform) -> Self {
        Self {
            rotation: value.rotation.to_array().map(|x| x as f32),
            translation: value.translation.to_array().map(|x| x as f32),
            padding0: 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Transform {
    pub rotation: glam::DQuat,
    pub translation: glam::DVec3,
}

impl Transform {
    pub fn apply_to_dvec3(&self, dvec3: glam::DVec3) -> glam::DVec3 {
        (self.rotation * dvec3) + self.translation
    }
}

impl From<(&proto::DQuat, &proto::DVec3)> for Transform {
    fn from(value: (&proto::DQuat, &proto::DVec3)) -> Self {
        let (rot, tr) = value;
        Self {
            rotation: glam::DQuat {
                x: rot.x(),
                y: rot.y(),
                z: rot.z(),
                w: rot.w(),
            },
            translation: glam::DVec3 {
                x: tr.x(),
                y: tr.y(),
                z: tr.z(),
            },
        }
    }
}

impl lib::buffer::Transform for Transform {
    fn identity() -> Self {
        Self {
            rotation: glam::DQuat::IDENTITY,
            translation: glam::DVec3::ZERO,
        }
    }
    // parent <- child * child <- x = parent <- x
    fn compose(parent: Self, child: Self) -> Self {
        Self {
            rotation: (parent.rotation * child.rotation).normalize(),
            translation: parent.apply_to_dvec3(child.translation),
        }
    }
    fn inverse(self) -> Self {
        // conjugate same as inverse for unit quats, which they are, see normalize
        Self {
            rotation: self.rotation.conjugate(),
            translation: -(self.rotation.conjugate() * self.translation),
        }
    }
    // t in [0, 1]; t = 0 -> a, t = 1 -> b
    fn interpolate(a: Self, b: Self, t: f64) -> Self {
        Self {
            rotation: a.rotation.lerp(b.rotation, t),
            translation: a.translation.lerp(b.translation, t),
        }
    }
}
