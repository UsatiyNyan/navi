pub trait Vertex: bytemuck::Pod + bytemuck::Zeroable {
    fn desc() -> wgpu::VertexBufferLayout<'static>;
}

// @location(0) position: vec3<f32>,
// @location(1) color: u32,
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UnlitVertex {
    pub position: [f32; 3],
    pub color: u32,
}

impl From<&proto::UnlitVertex> for UnlitVertex {
    fn from(v: &proto::UnlitVertex) -> Self {
        let p = v.position();
        let c = v.color();
        Self {
            position: [p.x(), p.y(), p.z()],
            color: u32::from_le_bytes([c.r(), c.g(), c.b(), c.a()]),
        }
    }
}

impl Vertex for UnlitVertex {
    fn desc() -> wgpu::VertexBufferLayout<'static> {
        use std::mem::size_of;
        wgpu::VertexBufferLayout {
            array_stride: size_of::<UnlitVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Uint32,
                    offset: size_of::<[f32; 3]>() as wgpu::BufferAddress,
                    shader_location: 1,
                },
            ],
        }
    }
}
