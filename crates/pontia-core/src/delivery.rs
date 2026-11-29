use std::future::Future;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryTarget {
    Session {
        session_id: String,
    },
    Application {
        application_id: String,
        target_id: String,
    },
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum DeliveryOutcome {
    Delivered,
    RetryableFailure,
    PermanentFailure,
    Uncertain,
}

pub trait TargetDispatcher: Send + Sync + 'static {
    fn dispatch(
        &self,
        target: &DeliveryTarget,
        input: &str,
    ) -> impl Future<Output = DeliveryOutcome> + Send;
}
