use std::task::{Context, Poll, Waker};
use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::{ProcessExit, ProcessHandle, RuntimeFailure};
use swallowtail_testkit::ScriptedProcess;

#[test]
fn natural_exit_stays_latched_after_both_stops() {
    let natural = ProcessExit::new(true, Some(0));
    let process = ScriptedProcess::new()
        .with_exit_on_request_stop(ProcessExit::new(false, Some(15)))
        .with_exit_on_force_stop(ProcessExit::new(false, Some(9)));
    let mut context = Context::from_waker(Waker::noop());
    let mut wait = process.wait();
    assert!(wait.as_mut().poll(&mut context).is_pending());
    process.complete_wait(Ok(natural));
    assert_eq!(wait.as_mut().poll(&mut context), Poll::Ready(Ok(natural)));
    assert_eq!(
        process.request_stop().as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    );
    assert_eq!(
        process.force_stop().as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    );
    assert_eq!(
        process.wait().as_mut().poll(&mut context),
        Poll::Ready(Ok(natural))
    );
}

#[test]
fn graceful_stop_can_escalate_until_force_publishes_exit() {
    let forced = ProcessExit::new(false, Some(9));
    let process = ScriptedProcess::new()
        .with_request_stop_pending()
        .with_exit_on_force_stop(forced);
    let mut context = Context::from_waker(Waker::noop());
    let mut wait = process.wait();
    let mut graceful = process.request_stop();
    assert!(graceful.as_mut().poll(&mut context).is_pending());
    assert!(wait.as_mut().poll(&mut context).is_pending());
    assert_eq!(
        process.force_stop().as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    );
    assert_eq!(wait.as_mut().poll(&mut context), Poll::Ready(Ok(forced)));
    process.complete_wait(Err(RuntimeFailure::new(SafeDiagnostic::new(
        "fixture.late_exit",
        "Late fixture result",
    ))));
    assert_eq!(
        process.wait().as_mut().poll(&mut context),
        Poll::Ready(Ok(forced))
    );
    assert_eq!(process.request_stop_calls(), 1);
    assert_eq!(process.force_stop_calls(), 1);
}

#[test]
fn graceful_exit_wins_over_force_before_the_first_wait_poll() {
    let graceful = ProcessExit::new(true, Some(0));
    let process = ScriptedProcess::new()
        .with_exit_on_request_stop(graceful)
        .with_exit_on_force_stop(ProcessExit::new(false, Some(9)));
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(
        process.request_stop().as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    );
    assert_eq!(
        process.force_stop().as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    );
    assert_eq!(
        process.wait().as_mut().poll(&mut context),
        Poll::Ready(Ok(graceful))
    );
}
