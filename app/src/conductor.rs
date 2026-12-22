use super::{app, platform, visualization};
use lib::{render, tea, buffer};
use std::rc::Rc;
use winit::{application as wa, event as we, event_loop as wel, window as ww};

#[derive(Debug)]
pub(crate) enum ConductorMessage {
    RenderInitialized(anyhow::Result<render::Handle>),
    Message(app::Message),
    Ingest(app::BufferPayload),
    Evict(buffer::Timestamp),
}

pub(crate) struct Conductor {
    tea: tea::App<app::Model, app::Message>,
    render: render::Lifecycle,
    spawner: Rc<dyn tea::Spawner>,
    event_loop_proxy: wel::EventLoopProxy<ConductorMessage>,
    visualization: Option<visualization::Visualization>,
    resources: app::Resources,
}

pub(crate) struct ConductorSettings {
    pub app: tea::AppSettings<app::Message, platform::IngestExt>,
    pub event_loop_proxy: wel::EventLoopProxy<ConductorMessage>,
    pub window_attributes: ww::WindowAttributes,
}

impl Conductor {
    pub(crate) fn new(settings: ConductorSettings) -> Self {
        let spawner = settings.app.spawner.clone();
        let tea = tea::App::new(settings.app);
        let render = render::Lifecycle::new(settings.window_attributes);
        Self {
            tea,
            render,
            spawner,
            event_loop_proxy: settings.event_loop_proxy,
            visualization: None,
            resources: Default::default(),
        }
    }
}

impl wa::ApplicationHandler<ConductorMessage> for Conductor {
    fn resumed(&mut self, event_loop: &wel::ActiveEventLoop) {
        log::debug!("Conductor::resumed");

        let lifecycle_action = self.render.resume(event_loop);
        match lifecycle_action {
            Some(render::LifecycleEffect::Initialize(future)) => {
                let event_loop_proxy = self.event_loop_proxy.clone();
                self.spawner.spawn(Box::pin(async move {
                    let _ = event_loop_proxy
                        .send_event(ConductorMessage::RenderInitialized(future.await));
                }));
            }
            None => {}
        }
    }

    fn suspended(&mut self, event_loop: &wel::ActiveEventLoop) {
        self.render.suspend(event_loop);
    }

    fn user_event(&mut self, _event_loop: &wel::ActiveEventLoop, event: ConductorMessage) {
        log::debug!("Conductor::user_event {:?}", event);

        match event {
            ConductorMessage::RenderInitialized(handle) => {
                self.render.initialize(handle);
                if let Some(gpu_handle) = self.render.gpu_handle() {
                    self.visualization = Some(visualization::Visualization::new(
                        gpu_handle,
                        &mut self.resources,
                    ));
                }
                self.render.request_redraw();
            }
            ConductorMessage::Message(message) => self.tea.enqueue(message),
            ConductorMessage::Ingest(payload) => match app::ingest(&mut self.resources, payload) {
                Ok(ingested) => {
                    self.tea.enqueue(app::Message::Ingested(ingested));
                }
                Err(e) => {
                    log::error!("ingest failed, skipping: {e} TODO: enqueue message for tea");
                }
            },
            ConductorMessage::Evict(ts) => {
                let model = self.tea.model();
                self.resources.evict_around(ts, model.eviction_window);
            },
        }
    }

    fn window_event(
        &mut self,
        event_loop: &wel::ActiveEventLoop,
        _window_id: ww::WindowId,
        event: we::WindowEvent,
    ) {
        log::debug!("Conductor::window_event {:?}", event);

        match event {
            we::WindowEvent::CloseRequested => event_loop.exit(),
            we::WindowEvent::Resized(size) if self.render.resize(size) => {
                // TODO: this smells
                if let Some(visualization) = &mut self.visualization {
                    visualization.resize(self.render.gpu_handle().unwrap());
                    self.render.request_redraw();
                }
            }
            we::WindowEvent::RedrawRequested => {
                if let (Some(gpu_handle), Some(visualization)) =
                    (self.render.gpu_handle(), &mut self.visualization)
                {
                    if let Err(err) =
                        visualization.render(self.tea.model(), gpu_handle, &mut self.resources)
                    {
                        log::error!("{err}");
                    }
                } else {
                    log::info!(
                        "Redraw requested when not ready: gpu_handle={} visualization={}",
                        self.render.gpu_handle().is_none(),
                        self.visualization.is_none(),
                    );
                }
            }
            we::WindowEvent::Touch(touch) => {
                self.tea
                    .enqueue(app::Message::UserInput(app::UserInputMessage::Touch {
                        id: touch.id,
                        phase: touch.phase,
                        position: glam::dvec2(touch.location.x, touch.location.y),
                    }));
            }
            we::WindowEvent::CursorMoved { position, .. } => {
                self.tea.enqueue(app::Message::UserInput(
                    app::UserInputMessage::CursorMoved {
                        position: glam::dvec2(position.x, position.y),
                    },
                ));
            }
            we::WindowEvent::MouseInput { state, button, .. } => {
                self.tea
                    .enqueue(app::Message::UserInput(app::UserInputMessage::MouseInput {
                        button,
                        is_pressed: state.is_pressed(),
                    }));
            }
            we::WindowEvent::MouseWheel { delta, .. } => {
                let message = match delta {
                    we::MouseScrollDelta::LineDelta(x, y) => app::UserInputMessage::MouseWheel {
                        delta: glam::dvec2(x as f64, y as f64),
                        is_virtual: true,
                    },
                    we::MouseScrollDelta::PixelDelta(delta) => app::UserInputMessage::MouseWheel {
                        delta: glam::dvec2(delta.x, delta.y),
                        is_virtual: false,
                    },
                };
                self.tea.enqueue(app::Message::UserInput(message));
            }
            we::WindowEvent::KeyboardInput { event, .. } => {
                if let winit::keyboard::PhysicalKey::Code(key) = event.physical_key {
                    self.tea
                        .enqueue(app::Message::UserInput(app::UserInputMessage::Keyboard {
                            key,
                            is_pressed: event.state.is_pressed(),
                        }));
                }
            }
            we::WindowEvent::Focused(focused) => {
                self.tea
                    .enqueue(app::Message::UserInput(app::UserInputMessage::Focused(
                        focused,
                    )));
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &wel::ActiveEventLoop) {
        if self.tea.run_once().is_some() {
            self.render.request_redraw();
        }
    }
}
