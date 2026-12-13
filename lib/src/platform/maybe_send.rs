#[cfg(target_arch = "wasm32")]
use std::rc;

#[cfg(not(target_arch = "wasm32"))]
use std::sync;

#[cfg(target_arch = "wasm32")]
pub trait PlatformSend {}

#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> PlatformSend for T {}

#[cfg(not(target_arch = "wasm32"))]
pub trait PlatformSend: Send {}

#[cfg(not(target_arch = "wasm32"))]
impl<T: ?Sized + Send> PlatformSend for T {}

#[cfg(target_arch = "wasm32")]
pub trait PlatformSendSync {}

#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> PlatformSendSync for T {}

#[cfg(not(target_arch = "wasm32"))]
pub trait PlatformSendSync: Send + Sync {}

#[cfg(not(target_arch = "wasm32"))]
impl<T: ?Sized + Send + Sync> PlatformSendSync for T {}

pub trait PlatformFuture<O>: Future<Output = O> + PlatformSend {}
impl<O, F: Future<Output = O> + PlatformSend + ?Sized> PlatformFuture<O> for F {}

#[cfg(target_arch = "wasm32")]
pub type PlatformPtr<T> = rc::Rc<T>;

#[cfg(not(target_arch = "wasm32"))]
pub type PlatformPtr<T> = sync::Arc<T>;

#[cfg(target_arch = "wasm32")]
pub type PlatformWeak<T> = rc::Weak<T>;

#[cfg(not(target_arch = "wasm32"))]
pub type PlatformWeak<T> = sync::Weak<T>;
