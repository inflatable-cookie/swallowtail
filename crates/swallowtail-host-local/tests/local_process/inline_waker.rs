use super::support::{block_on, executable_ref, start, temporary_resource};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    BoxFuture, ProcessHandle, ProcessInputChunk, ProcessRequest, WorkingResourceRef,
};

struct InlinePoll<T> {
    future: Mutex<Option<BoxFuture<'static, T>>>,
    ready: mpsc::Sender<T>,
}

impl<T: Send + 'static> InlinePoll<T> {
    fn poll(self: &Arc<Self>) -> bool {
        let mut slot = self.future.lock().expect("inline executor lock");
        let Some(future) = slot.as_mut() else {
            return true;
        };
        let waker = Waker::from(Arc::clone(self));
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Pending => false,
            Poll::Ready(result) => {
                *slot = None;
                let _ = self.ready.send(result);
                true
            }
        }
    }
}

impl<T: Send + 'static> Wake for InlinePoll<T> {
    fn wake(self: Arc<Self>) {
        self.poll();
    }
}

fn poll_on_wake<T: Send + 'static>(future: BoxFuture<'static, T>) -> mpsc::Receiver<T> {
    let (ready, receiver) = mpsc::channel();
    let task = Arc::new(InlinePoll {
        future: Mutex::new(Some(future)),
        ready,
    });
    assert!(!task.poll(), "the child is still gated on stdin");
    receiver
}

fn gated_process(
    command: &str,
    stdout_limit: usize,
    directory: &std::path::Path,
) -> Arc<dyn ProcessHandle> {
    let resource = WorkingResourceRef::new("inline-wake-fixture").expect("valid resource");
    let executable = executable_ref();
    let host = LocalProcessHost::builder(LocalProcessLimits::new(3, 128, 16, stdout_limit, 16))
        .approve_executable(executable.clone(), "/bin/sh")
        .approve_working_resource(resource.clone(), directory)
        .build();
    start(
        &host,
        ProcessRequest::new(executable)
            .with_arguments(["-c".to_owned(), format!("read -r gate; {command}")])
            .with_working_resource(resource),
    )
    .expect("gated shell starts")
    .into()
}

fn release(process: &dyn ProcessHandle) {
    block_on(process.write_stdin(ProcessInputChunk::new(b"go\n".to_vec())))
        .expect("release the shell");
}

#[test]
fn wait_repolls_inline_from_its_waker() {
    let directory = temporary_resource();
    let process = gated_process("exit 7", 0, directory.path());
    let waiting = Arc::clone(&process);
    let observed = poll_on_wake(Box::pin(async move { waiting.wait().await }));
    release(&*process);
    let exit = observed
        .recv_timeout(Duration::from_secs(3))
        .expect("wait notification must allow an inline poll")
        .expect("the shell joins");
    assert_eq!(exit.code(), Some(7));
}

#[test]
fn output_chunk_failure_and_eof_repoll_inline_from_their_waker() {
    for (command, limit) in [("printf x", 1), ("printf x", 0), ("exit 0", 0)] {
        let directory = temporary_resource();
        let process = gated_process(command, limit, directory.path());
        let reading = Arc::clone(&process);
        let observed = poll_on_wake(Box::pin(async move { reading.read_output().await }));
        release(&*process);
        let output = observed
            .recv_timeout(Duration::from_secs(3))
            .expect("output notification must allow an inline poll");
        match (command, limit) {
            ("printf x", 1) => assert_eq!(
                output.expect("output succeeds").expect("chunk").bytes(),
                b"x"
            ),
            ("printf x", 0) => assert_eq!(
                output.expect_err("output is bounded").diagnostic().code(),
                "swallowtail.local_process.output_limit_exceeded"
            ),
            _ => assert!(output.expect("EOF succeeds").is_none()),
        }
        assert!(block_on(process.wait()).expect("the shell joins").success());
    }
}
