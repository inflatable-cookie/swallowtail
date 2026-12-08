mod budget;
mod evidence;
mod gateway;
mod launch;

pub(crate) use budget::PromptBudget;
pub(crate) use evidence::RetryEvidence;
pub(crate) use launch::ControlEndpoint;
#[cfg(test)]
pub(crate) use launch::prove_gateway_egress;

mod prepared;

use launch::OwnedServer;
use std::num::NonZeroU32;
use std::sync::Arc;
use swallowtail_runtime::{Deadline, RuntimeFailure, TimeService};

pub use prepared::{OpenCodeOwnedPreparedSession, OpenCodeOwnedTarget, prepare_opencode_owned};

pub(crate) struct ManagedSession {
    server: OwnedServer,
    maximum: NonZeroU32,
    clock: Arc<dyn TimeService>,
}

impl ManagedSession {
    pub(crate) fn new_budget(&self, deadline: Option<Deadline>) -> Arc<PromptBudget> {
        Arc::new(PromptBudget::new(
            self.maximum,
            deadline,
            Arc::clone(&self.clock),
        ))
    }

    pub(crate) fn arm(&self, budget: Arc<PromptBudget>) {
        self.server.gateway.arm(budget);
    }

    pub(crate) async fn close(&mut self) -> Result<(), RuntimeFailure> {
        self.server.close().await
    }
}
