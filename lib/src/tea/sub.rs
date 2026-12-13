pub type Subscriptions<Sub> = smallvec::SmallVec<[Sub; 4]>;

pub struct SubscriptionHandle {
    handle: futures_util::future::AbortHandle,
}

pub fn abortable_subscription(
    fut: impl crate::platform::PlatformFuture<()> + 'static,
) -> (super::Task, SubscriptionHandle) {
    let (task, handle) = futures_util::future::abortable(fut);
    (
        Box::pin(async move {
            let _ = task.await;
        }),
        SubscriptionHandle { handle },
    )
}

impl Drop for SubscriptionHandle {
    fn drop(&mut self) {
        self.handle.abort();
    }
}
