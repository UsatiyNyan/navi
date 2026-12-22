use super::capabilities::Capabilities;
use crate::buffer;
use std::future::Future;

pub type Effects<Message, Ext> = Vec<Effect<Message, Ext>>;
pub type Effect<Message, Ext> = Box<dyn FnOnce(&Capabilities<Message, Ext>)>; // FOR LATER: don't like Box<dyn> here

#[cfg(target_arch = "wasm32")]
pub fn from_future<Message, Ext, F>(future: F) -> Effect<Message, Ext>
where
    Message: 'static,
    F: Future<Output = Message> + 'static,
{
    Box::new(move |capabilities| {
        let capability_emit = capabilities.emitter();
        capabilities.spawn(Box::pin(async move {
            let message = future.await;
            if let Some(emitter) = capability_emit.upgrade() {
                emitter.emit(message);
            }
        }));
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn from_future<Message, Ext, F>(future: F) -> Effect<Message, Ext>
where
    Message: Send + 'static,
    F: Future<Output = Message> + Send + 'static,
{
    Box::new(move |capabilities| {
        let capability_emit = capabilities.emitter();
        capabilities.spawn(Box::pin(async move {
            let message = future.await;
            if let Some(emitter) = capability_emit.upgrade() {
                emitter.emit(message);
            }
        }));
    })
}

// not the effect in itself, but helps with throttling effects from update
#[derive(Debug, Clone, Copy)]
pub struct Throttle {
    now: buffer::Duration,
    prev: buffer::Duration,
    period: buffer::Duration,
}

impl Throttle {
    pub fn new(period: buffer::Duration) -> Self {
        Self {
            now: Default::default(),
            prev: Default::default(),
            period,
        }
    }

    pub fn tick(&mut self, dt: buffer::Duration) -> bool {
        self.now += dt;

        let is_period_passed = self.is_period_passed();
        if is_period_passed {
            self.prev += self.period;
            // clamp lower bound if dt too big
            if self.is_period_passed() {
                self.prev = self.now;
            }
        }

        is_period_passed
    }

    pub fn is_period_passed(&self) -> bool {
        self.now > (self.prev + self.period)
    }
}
