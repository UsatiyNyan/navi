use crate::{app, conductor};
use winit::event_loop as wel;

pub(crate) struct WinitEmitter {
    event_loop_proxy: wel::EventLoopProxy<conductor::ConductorMessage>,
}

impl WinitEmitter {
    pub(crate) fn new_ptr(
        event_loop_proxy: wel::EventLoopProxy<conductor::ConductorMessage>,
    ) -> lib::tea::EmitterPtr<app::Message> {
        #[cfg(target_arch = "wasm32")]
        return std::rc::Rc::new(WinitEmitter { event_loop_proxy });

        #[cfg(not(target_arch = "wasm32"))]
        return std::sync::Arc::new(WinitEmitter { event_loop_proxy });
    }
}

impl lib::tea::Emitter<app::Message> for WinitEmitter {
    fn emit(&self, message: app::Message) {
        let _ = self
            .event_loop_proxy
            .send_event(conductor::ConductorMessage::Message(message));
    }
}

pub(crate) struct IngestExt {
    event_loop_proxy: wel::EventLoopProxy<conductor::ConductorMessage>,
}

impl IngestExt {
    pub(crate) fn new_ptr(
        event_loop_proxy: wel::EventLoopProxy<conductor::ConductorMessage>,
    ) -> lib::tea::ExtPtr<Self> {
        lib::tea::ExtPtr::new(IngestExt { event_loop_proxy })
    }

    pub fn ingest(&self, payload: app::BufferPayload) {
        let _ = self
            .event_loop_proxy
            .send_event(conductor::ConductorMessage::Ingest(payload));
    }
}

#[cfg(target_arch = "wasm32")]
pub fn window() -> web_sys::Window {
    web_sys::window().expect("no window")
}

#[cfg(target_arch = "wasm32")]
pub async fn sleep(ending: std::time::Duration, starting: std::time::Duration) {
    let d = ending.saturating_sub(starting);
    let ms = d.as_millis().min(i32::MAX as u128) as i32;
    let promise = web_sys::js_sys::Promise::new(&mut |resolve, _reject| {
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .expect("setTimeout failed");
    });
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .expect("timeout promise rejected");
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn sleep(ending: std::time::Instant, starting: std::time::Instant) {
    let d = ending.saturating_duration_since(starting);
    tokio::time::sleep(d).await;
}

#[cfg(target_arch = "wasm32")]
pub fn now() -> std::time::Duration {
    let ms = window().performance().expect("no performance").now();
    std::time::Duration::from_secs_f64(ms / 1000.0)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn now() -> std::time::Instant {
    std::time::Instant::now()
}
