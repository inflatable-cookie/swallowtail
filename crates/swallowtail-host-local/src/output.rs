use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{ProcessOutputChunk, RuntimeFailure};

#[derive(Default)]
struct OutputInner {
    chunks: VecDeque<ProcessOutputChunk>,
    failure: Option<RuntimeFailure>,
    closed_readers: u8,
    supervision_complete: bool,
    terminal: bool,
    waiters: Vec<Waker>,
}

#[derive(Default)]
pub(crate) struct OutputState {
    inner: Mutex<OutputInner>,
}

impl OutputState {
    pub(crate) fn push(&self, chunk: ProcessOutputChunk) {
        let mut inner = self.inner.lock_unpoisoned();
        inner.chunks.push_back(chunk);
        wake_waiters(inner);
    }

    pub(crate) fn fail_limit(&self) {
        let mut inner = self.inner.lock_unpoisoned();
        if inner.failure.is_none() {
            inner.failure = Some(failure(
                "swallowtail.local_process.output_limit_exceeded",
                "Local process output exceeded its host-approved limit",
            ));
        }
        wake_waiters(inner);
    }

    pub(crate) fn fail_read(&self) {
        let mut inner = self.inner.lock_unpoisoned();
        if inner.failure.is_none() {
            inner.failure = Some(failure(
                "swallowtail.local_process.output_read_failed",
                "Local process output could not be read",
            ));
        }
        wake_waiters(inner);
    }

    pub(crate) fn close_reader(&self) {
        let mut inner = self.inner.lock_unpoisoned();
        inner.closed_readers = inner.closed_readers.saturating_add(1);
        wake_waiters(inner);
    }

    /// Records a reader-supervision failure and wakes output consumers.
    pub(crate) fn fail_supervision(&self) {
        let mut inner = self.inner.lock_unpoisoned();
        if inner.failure.is_none() {
            inner.failure = Some(failure(
                "swallowtail.local_process.reader_join_failed",
                "Local process output readers could not be joined",
            ));
        }
        inner.closed_readers = 2;
        inner.supervision_complete = true;
        wake_waiters(inner);
    }

    pub(crate) fn complete_supervision(&self) {
        let mut inner = self.inner.lock_unpoisoned();
        inner.supervision_complete = true;
        wake_waiters(inner);
    }

    pub(crate) fn read(self: &Arc<Self>) -> OutputFuture {
        OutputFuture {
            state: Arc::clone(self),
        }
    }
}

pub(crate) struct OutputFuture {
    state: Arc<OutputState>,
}

impl Future for OutputFuture {
    type Output = Result<Option<ProcessOutputChunk>, RuntimeFailure>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut inner = self.state.inner.lock_unpoisoned();
        if inner.terminal {
            Poll::Ready(Ok(None))
        } else if let Some(chunk) = inner.chunks.pop_front() {
            Poll::Ready(Ok(Some(chunk)))
        } else if let Some(failure) = inner.failure.take() {
            Poll::Ready(Err(failure))
        } else if inner.closed_readers >= 2 && inner.supervision_complete {
            // Terminal is latched after both owned reader tasks have closed.
            inner.terminal = true;
            Poll::Ready(Ok(None))
        } else {
            if !inner
                .waiters
                .iter()
                .any(|waiter| waiter.will_wake(context.waker()))
            {
                inner.waiters.push(context.waker().clone());
            }
            Poll::Pending
        }
    }
}

pub(crate) fn failure(code: &'static str, message: &'static str) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}

fn wake_waiters(mut inner: MutexGuard<'_, OutputInner>) {
    let waiters = std::mem::take(&mut inner.waiters);
    // A waker can immediately poll the output state again.
    drop(inner);
    for waiter in waiters {
        waiter.wake();
    }
}
