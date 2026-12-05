pub trait Bindings {
    fn set_bind_groups(&self, render_pass: &mut wgpu::RenderPass);
    fn create_pipeline_layout(&self, device: &wgpu::Device) -> wgpu::PipelineLayout;
}

pub trait UseBindings {
    fn set_bindings<Bs: Bindings>(&mut self, bindings: &Bs);
}

impl<'a> UseBindings for wgpu::RenderPass<'a> {
    fn set_bindings<Bs: Bindings>(&mut self, bindings: &Bs) {
        bindings.set_bind_groups(self);
    }
}

pub trait Shader {
    fn set_pipeline(&self, render_pass: &mut wgpu::RenderPass);
}

pub trait UseShader {
    fn set_shader<S: Shader>(&mut self, shader: &S);
}

impl<'a> UseShader for wgpu::RenderPass<'a> {
    fn set_shader<S: Shader>(&mut self, shader: &S) {
        shader.set_pipeline(self);
    }
}
