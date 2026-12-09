//! The read loop every child-process protocol pump shares.
//!
//! A pump drains one child's output: stdout carries the protocol, stderr is
//! kept only as a bounded host-owned tail, and the child is force-stopped when
//! the protocol fails. The adapter supplies what differs, namely how stdout
//! bytes are decoded and dispatched, through a [`PumpSink`].

#![deny(missing_docs)]

use crate::{BoxFuture, ProcessExit, ProcessHandle, ProcessOutputStream, RuntimeFailure};

/// Bytes of child stderr a pump keeps for one terminal diagnostic.
pub const STDERR_TAIL_LIMIT: usize = 2048;

/// The last [`STDERR_TAIL_LIMIT`] bytes of a child's stderr.
///
/// The tail is raw provider output. It belongs to the host and is sanitized by
/// whoever surfaces it; nothing here is safe to publish as it stands.
#[derive(Debug, Default)]
pub struct StderrTail {
    bytes: Vec<u8>,
    truncated: bool,
}

impl StderrTail {
    /// Appends stderr bytes, discarding the oldest once the limit is passed.
    pub fn append(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        if self.bytes.len() > STDERR_TAIL_LIMIT {
            let overflow = self.bytes.len() - STDERR_TAIL_LIMIT;
            self.bytes.drain(..overflow);
            self.truncated = true;
        }
    }

    /// Returns the retained bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Reports whether older bytes were discarded to stay within the limit.
    #[must_use]
    pub const fn was_truncated(&self) -> bool {
        self.truncated
    }

    /// Takes the retained bytes, leaving the tail empty.
    pub fn take(&mut self) -> Vec<u8> {
        self.truncated = false;
        std::mem::take(&mut self.bytes)
    }
}

/// What one adapter does with the bytes a pump reads.
pub trait PumpSink: Send {
    /// Decodes and dispatches one stdout chunk. An error is a protocol failure
    /// and ends the pump.
    fn stdout<'a>(&'a mut self, bytes: &'a [u8]) -> BoxFuture<'a, Result<(), RuntimeFailure>>;

    /// Records one stderr chunk.
    fn stderr(&mut self, bytes: &[u8]);

    /// Observes a failed read of the child's output. The pump ends after it.
    fn read_failed(&mut self, _error: &RuntimeFailure) {}

    /// Completes the stream once stdout ended cleanly, such as by flushing a
    /// held partial line. An error is a protocol failure.
    fn finish(&mut self) -> BoxFuture<'_, Result<(), RuntimeFailure>>;
}

/// How a pump's child ended.
#[derive(Debug)]
pub struct PumpEnd {
    /// The protocol or read failure that ended the pump, if there was one.
    pub failure: Option<RuntimeFailure>,
    /// The child's reaped exit, observed after any force-stop.
    pub exit: Result<ProcessExit, RuntimeFailure>,
}

/// Drains `process` into `sink`, then stops and reaps it.
///
/// `before_stop` runs once the stream ended and before the child is stopped or
/// waited on, so a caller can close command admission and settle its waiters
/// before a stop or a wait can suspend. A child is force-stopped only when the
/// pump failed; a child whose stdout simply ended is only waited on.
pub async fn run_line_pump<S: PumpSink + ?Sized>(
    process: &dyn ProcessHandle,
    sink: &mut S,
    before_stop: impl FnOnce(Option<&RuntimeFailure>),
) -> PumpEnd {
    let mut failure = None;
    loop {
        match process.read_output().await {
            Ok(Some(chunk)) if chunk.stream() == ProcessOutputStream::Stdout => {
                if let Err(error) = sink.stdout(chunk.bytes()).await {
                    failure = Some(error);
                    break;
                }
            }
            Ok(Some(chunk)) => sink.stderr(chunk.bytes()),
            Ok(None) => break,
            Err(error) => {
                sink.read_failed(&error);
                failure = Some(error);
                break;
            }
        }
    }
    if failure.is_none()
        && let Err(error) = sink.finish().await
    {
        failure = Some(error);
    }
    before_stop(failure.as_ref());
    if failure.is_some() {
        let _ = process.force_stop().await;
    }
    let exit = process.wait().await;
    PumpEnd { failure, exit }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProcessInputChunk, ProcessOutputChunk};
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use swallowtail_core::SafeDiagnostic;

    fn failure(code: &'static str) -> RuntimeFailure {
        RuntimeFailure::new(SafeDiagnostic::new(code, "failure"))
    }

    struct ScriptedProcess {
        output: Mutex<VecDeque<Result<Option<ProcessOutputChunk>, RuntimeFailure>>>,
        force_stops: AtomicUsize,
        waits: AtomicUsize,
    }

    impl ScriptedProcess {
        fn new(output: Vec<Result<Option<ProcessOutputChunk>, RuntimeFailure>>) -> Self {
            Self {
                output: Mutex::new(output.into()),
                force_stops: AtomicUsize::new(0),
                waits: AtomicUsize::new(0),
            }
        }
    }

    impl ProcessHandle for ScriptedProcess {
        fn write_stdin(&self, _: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
            let next = self
                .output
                .lock()
                .expect("output lock")
                .pop_front()
                .unwrap_or(Ok(None));
            Box::pin(async move { next })
        }

        fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            self.force_stops.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }

        fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
            self.waits.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(ProcessExit::new(true, Some(0))) })
        }
    }

    #[derive(Default)]
    struct RecordingSink {
        stdout: Vec<Vec<u8>>,
        stderr: StderrTail,
        reject: Option<&'static str>,
        finish_failure: Option<&'static str>,
        read_failures: usize,
    }

    impl PumpSink for RecordingSink {
        fn stdout<'a>(&'a mut self, bytes: &'a [u8]) -> BoxFuture<'a, Result<(), RuntimeFailure>> {
            self.stdout.push(bytes.to_vec());
            let result = self.reject.map_or(Ok(()), |code| Err(failure(code)));
            Box::pin(async move { result })
        }

        fn stderr(&mut self, bytes: &[u8]) {
            self.stderr.append(bytes);
        }

        fn read_failed(&mut self, _: &RuntimeFailure) {
            self.read_failures += 1;
        }

        fn finish(&mut self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            let result = self
                .finish_failure
                .map_or(Ok(()), |code| Err(failure(code)));
            Box::pin(async move { result })
        }
    }

    fn stdout(bytes: &[u8]) -> Result<Option<ProcessOutputChunk>, RuntimeFailure> {
        Ok(Some(ProcessOutputChunk::new(
            ProcessOutputStream::Stdout,
            bytes.to_vec(),
        )))
    }

    fn stderr(bytes: &[u8]) -> Result<Option<ProcessOutputChunk>, RuntimeFailure> {
        Ok(Some(ProcessOutputChunk::new(
            ProcessOutputStream::Stderr,
            bytes.to_vec(),
        )))
    }

    fn run(process: &ScriptedProcess, sink: &mut RecordingSink) -> (PumpEnd, usize) {
        let mut hooked = 0;
        let end = futures_lite_block_on(run_line_pump(process, sink, |_| hooked += 1));
        (end, hooked)
    }

    fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        for _ in 0..64 {
            if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
        panic!("fixture pump did not settle within bounded polls");
    }

    #[test]
    fn a_clean_stream_is_waited_on_and_never_force_stopped() {
        let process = ScriptedProcess::new(vec![stdout(b"a"), stderr(b"warn"), stdout(b"b")]);
        let mut sink = RecordingSink::default();
        let (end, hooked) = run(&process, &mut sink);
        assert!(end.failure.is_none());
        assert_eq!(sink.stdout, vec![b"a".to_vec(), b"b".to_vec()]);
        assert_eq!(sink.stderr.bytes(), b"warn");
        assert_eq!(hooked, 1);
        assert_eq!(process.force_stops.load(Ordering::SeqCst), 0);
        assert_eq!(process.waits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_protocol_failure_stops_reading_and_force_stops_the_child() {
        let process = ScriptedProcess::new(vec![stdout(b"bad"), stdout(b"never read")]);
        let mut sink = RecordingSink {
            reject: Some("test.protocol"),
            ..RecordingSink::default()
        };
        let (end, _) = run(&process, &mut sink);
        assert_eq!(
            end.failure.expect("protocol failure").diagnostic().code(),
            "test.protocol"
        );
        assert_eq!(sink.stdout.len(), 1);
        assert_eq!(process.force_stops.load(Ordering::SeqCst), 1);
        assert_eq!(process.waits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_read_failure_is_observed_then_force_stops_the_child() {
        let process = ScriptedProcess::new(vec![Err(failure("test.read"))]);
        let mut sink = RecordingSink::default();
        let (end, _) = run(&process, &mut sink);
        assert_eq!(sink.read_failures, 1);
        assert_eq!(
            end.failure.expect("read failure").diagnostic().code(),
            "test.read"
        );
        assert_eq!(process.force_stops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_failed_finish_counts_as_a_protocol_failure() {
        let process = ScriptedProcess::new(vec![stdout(b"half")]);
        let mut sink = RecordingSink {
            finish_failure: Some("test.finish"),
            ..RecordingSink::default()
        };
        let (end, _) = run(&process, &mut sink);
        assert_eq!(
            end.failure.expect("finish failure").diagnostic().code(),
            "test.finish"
        );
        assert_eq!(process.force_stops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_failed_stream_does_not_run_finish() {
        let process = ScriptedProcess::new(vec![stdout(b"bad")]);
        let mut sink = RecordingSink {
            reject: Some("test.protocol"),
            finish_failure: Some("test.finish"),
            ..RecordingSink::default()
        };
        let (end, _) = run(&process, &mut sink);
        assert_eq!(
            end.failure.expect("protocol failure").diagnostic().code(),
            "test.protocol"
        );
    }

    #[test]
    fn the_stderr_tail_keeps_only_the_newest_bytes() {
        let mut tail = StderrTail::default();
        tail.append(&vec![b'a'; STDERR_TAIL_LIMIT]);
        assert!(!tail.was_truncated());
        tail.append(b"tail");
        assert!(tail.was_truncated());
        assert_eq!(tail.bytes().len(), STDERR_TAIL_LIMIT);
        assert!(tail.bytes().ends_with(b"tail"));
        let taken = tail.take();
        assert_eq!(taken.len(), STDERR_TAIL_LIMIT);
        assert!(tail.bytes().is_empty());
        assert!(!tail.was_truncated());
    }
}
