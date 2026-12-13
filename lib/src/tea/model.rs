use super::{Capabilities, Effects, Subscriptions};
use crate::platform;

pub trait Model<Message>: Sized {
    type Ext;
    type Sub: Eq + std::hash::Hash + Clone;

    fn init() -> (Self, Effects<Message, Self::Ext>);
    fn update(&mut self, message: Message) -> Effects<Message, Self::Ext>;
    fn subscriptions(&self) -> Subscriptions<Self::Sub>;

    fn subscribe(
        sub: &Self::Sub,
        cs: &Capabilities<Message, Self::Ext>,
    ) -> impl platform::PlatformFuture<()> + 'static;
}
