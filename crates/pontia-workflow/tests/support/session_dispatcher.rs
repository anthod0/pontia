use pontia_agent_control::AgentControl;
use pontia_core::delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher};

pub struct SessionDispatcher(pub AgentControl);

impl TargetDispatcher for SessionDispatcher {
    async fn dispatch(&self, target: &DeliveryTarget, input: &str) -> DeliveryOutcome {
        let DeliveryTarget::Session { session_id } = target else {
            panic!("expected Session target")
        };
        assert!(
            self.0
                .inbox_commands()
                .enqueue_if_live(session_id, input)
                .await
                .unwrap()
        );
        DeliveryOutcome::Delivered
    }
}
