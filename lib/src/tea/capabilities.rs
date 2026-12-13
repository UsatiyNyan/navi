use crate::platform::*;
use std::{
    pin::Pin,
    rc::{self, Rc},
};

pub trait Emitter<Message>: PlatformSendSync {
    fn emit(&self, message: Message);
}
pub type EmitterPtr<Message> = PlatformPtr<dyn Emitter<Message>>;

pub type ExtPtr<Ext> = PlatformPtr<Ext>;

pub type Task = Pin<Box<dyn PlatformFuture<()> + 'static>>;
pub trait Spawner {
    fn spawn(&self, task: Task);
}

pub struct Capabilities<Message, Ext> {
    emitter: EmitterPtr<Message>,
    spawner: Rc<dyn Spawner>,
    ext: ExtPtr<Ext>,
}

impl<Message, Ext> Capabilities<Message, Ext> {
    pub fn new(emitter: EmitterPtr<Message>, spawner: Rc<dyn Spawner>, ext: ExtPtr<Ext>) -> Self {
        Self {
            emitter,
            spawner,
            ext,
        }
    }

    pub fn emitter(&self) -> PlatformWeak<dyn Emitter<Message> + 'static> {
        PlatformPtr::downgrade(&self.emitter)
    }

    pub fn ext(&self) -> PlatformWeak<Ext> {
        PlatformPtr::downgrade(&self.ext)
    }

    pub fn spawner(&self) -> rc::Weak<dyn Spawner + 'static> {
        Rc::downgrade(&self.spawner)
    }

    pub fn emit(&self, message: Message) {
        self.emitter.emit(message)
    }

    pub fn spawn(&self, task: Task) {
        self.spawner.spawn(task)
    }
}
