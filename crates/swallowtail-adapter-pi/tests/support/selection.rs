use swallowtail_runtime::{Deadline, OperationContent, RuntimeTurnId, TurnRequest};

pub(crate) fn turn_request(id: &str, deadline: Deadline) -> TurnRequest {
    TurnRequest::new(
        RuntimeTurnId::new(id).expect("valid turn"),
        OperationContent::new("fixture private prompt").expect("valid prompt"),
    )
    .with_deadline(deadline)
}
