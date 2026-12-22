use crate::{app, conductor};
use lib::buffer;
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

    pub fn evict(&self, ts: buffer::Timestamp) {
        let _ = self
            .event_loop_proxy
            .send_event(conductor::ConductorMessage::Evict(ts));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonotonicInstant {
    #[cfg(target_arch = "wasm32")]
    inner: std::time::Duration,
    #[cfg(not(target_arch = "wasm32"))]
    inner: std::time::Instant,
}

impl MonotonicInstant {
    pub fn new() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let performance = window().performance().expect("no performance");
            let ms = performance.now();
            return Self {
                inner: std::time::Duration::from_secs_f64(ms / 1000.0),
            };
        }

        #[cfg(not(target_arch = "wasm32"))]
        return Self {
            inner: std::time::Instant::now(),
        };
    }

    pub fn add(&self, duration: std::time::Duration) -> Self {
        Self {
            inner: self.inner + duration,
        }
    }

    pub fn sub(&self, other: &Self) -> std::time::Duration {
        #[cfg(target_arch = "wasm32")]
        return self.inner.saturating_sub(other.inner);

        #[cfg(not(target_arch = "wasm32"))]
        return self.inner.saturating_duration_since(other.inner);
    }
}

pub struct MonotonicSleep {
    period: std::time::Duration,
    prev: MonotonicInstant,
    sleep_until: MonotonicInstant,
}

impl MonotonicSleep {
    pub fn new(period: std::time::Duration) -> Self {
        let now = MonotonicInstant::new();
        Self {
            period,
            prev: now,
            sleep_until: now.add(period),
        }
    }

    pub async fn sleep(&mut self) -> std::time::Duration {
        let sleep_for = self.sleep_until.sub(&MonotonicInstant::new());
        Self::sleep_impl(sleep_for).await;

        let now = MonotonicInstant::new();
        self.sleep_until = self.sleep_until.add(self.period);
        if self.sleep_until <= now {
            self.sleep_until = now.add(self.period);
        }
        let delta = now.sub(&self.prev);
        self.prev = now;
        delta
    }

    #[cfg(target_arch = "wasm32")]
    async fn sleep_impl(duration: std::time::Duration) {
        let ms = duration.as_millis().min(i32::MAX as u128) as i32;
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
    async fn sleep_impl(duration: std::time::Duration) {
        tokio::time::sleep(duration).await;
    }
}

#[cfg(target_arch = "wasm32")]
fn window() -> web_sys::Window {
    web_sys::window().expect("no window")
}
