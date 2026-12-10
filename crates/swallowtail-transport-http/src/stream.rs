use crate::TransportError;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use swallowtail_core::sync::{CondvarExt as _, MutexExt as _};

/// Poll interval while blocked on a full channel so external cancellation wakes the producer.
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// One buffered streaming item produced by a shared HTTP exchange.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StreamItem<Item> {
    /// Filtered response headers, emitted once before the first body item.
    Headers(BTreeMap<String, String>),
    /// One decoded body item.
    Body(Item),
}

/// Terminal or per-item failure from a streaming exchange.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StreamError<Error> {
    /// The bounded HTTP exchange failed before or during delivery.
    Transport(TransportError),
    /// The peer answered with a non-success status.
    ///
    /// Adapters translate the status, headers and buffered error body into
    /// their own provider failure classification.
    Status {
        /// Final HTTP status code reported by the peer.
        status: u32,
        /// Filtered response headers, keyed by lower-cased name.
        headers: BTreeMap<String, String>,
        /// Bounded error body returned with the rejection.
        body: Vec<u8>,
    },
    /// The adapter's own body decoder rejected the stream.
    Decode(Error),
}

/// One incremental body decoder owned by a concrete adapter.
///
/// Implementations own successful body decoding and its bounds. The shared
/// transport owns the channel, buffered error-body bound, and cancellation.
pub trait BodyDecoder: Send + 'static {
    /// One decoded body item.
    type Item: Send + 'static;
    /// The adapter's decode failure.
    type Error: Send + 'static;

    /// Accepts one transport chunk and returns every complete item.
    ///
    /// # Errors
    ///
    /// Returns the adapter's decode failure when the chunk is inadmissible.
    fn push(&mut self, chunk: &[u8]) -> Result<Vec<Self::Item>, Self::Error>;

    /// Decodes a transport chunk, yielding complete items before a terminal error.
    ///
    /// Override this for decoders that can emit multiple records before they
    /// encounter an error. The default uses [`Self::push`] for batch decoders.
    fn decode_chunk<'a>(
        &'a mut self,
        chunk: &'a [u8],
    ) -> impl Iterator<Item = Result<Self::Item, Self::Error>> + 'a
    where
        Self: Sized,
    {
        let (items, error) = match self.push(chunk) {
            Ok(items) => (items, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        items.into_iter().map(Ok).chain(error.map(Err))
    }

    /// Verifies that the stream ended outside a partial item.
    ///
    /// # Errors
    ///
    /// Returns the adapter's decode failure when the stream ended early.
    fn finish(self) -> Result<(), Self::Error>;
}

struct ChannelState<Item> {
    items: VecDeque<Item>,
    senders: usize,
    closed: bool,
    waker: Option<Waker>,
}

struct ChannelShared<Item> {
    capacity: usize,
    state: Mutex<ChannelState<Item>>,
    available: Condvar,
    cancelled: Option<Arc<AtomicBool>>,
}

pub(crate) struct ChannelSender<Item> {
    shared: Arc<ChannelShared<Item>>,
}

pub(crate) struct ChannelReceiver<Item> {
    shared: Arc<ChannelShared<Item>>,
}

pub(crate) fn channel<Item>(capacity: usize) -> (ChannelSender<Item>, ChannelReceiver<Item>) {
    channel_inner(capacity, None)
}

pub(crate) fn channel_with_cancellation<Item>(
    capacity: usize,
    cancelled: Arc<AtomicBool>,
) -> (ChannelSender<Item>, ChannelReceiver<Item>) {
    channel_inner(capacity, Some(cancelled))
}

fn channel_inner<Item>(
    capacity: usize,
    cancelled: Option<Arc<AtomicBool>>,
) -> (ChannelSender<Item>, ChannelReceiver<Item>) {
    let shared = Arc::new(ChannelShared {
        capacity,
        state: Mutex::new(ChannelState {
            items: VecDeque::new(),
            senders: 1,
            closed: false,
            waker: None,
        }),
        available: Condvar::new(),
        cancelled,
    });
    (
        ChannelSender {
            shared: Arc::clone(&shared),
        },
        ChannelReceiver { shared },
    )
}

impl<Item> ChannelSender<Item> {
    fn is_cancelled(&self) -> bool {
        self.shared
            .cancelled
            .as_ref()
            .is_some_and(|cancelled| cancelled.load(Ordering::SeqCst))
    }

    /// Sends one item, blocking this producer thread while the channel is full.
    ///
    /// Returns `false` when the consumer was dropped or cancellation was
    /// requested, abandoning the provider stream.
    pub(crate) fn send(&self, item: Item) -> bool {
        let waker = {
            let mut state = self.shared.state.lock_unpoisoned();
            while state.items.len() >= self.shared.capacity && !state.closed && !self.is_cancelled()
            {
                state = if self.shared.cancelled.is_some() {
                    self.shared
                        .available
                        .wait_timeout_unpoisoned(state, CANCEL_POLL_INTERVAL)
                        .0
                } else {
                    self.shared.available.wait_unpoisoned(state)
                };
            }
            if state.closed || self.is_cancelled() {
                return false;
            }
            state.items.push_back(item);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        true
    }
}

impl<Item> Drop for ChannelSender<Item> {
    fn drop(&mut self) {
        let waker = {
            let mut state = self.shared.state.lock_unpoisoned();
            state.senders = state.senders.saturating_sub(1);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

pub(crate) fn result_channel<Item>() -> (ChannelSender<Item>, ChannelReceiver<Item>) {
    channel(1)
}

impl<Item> ChannelReceiver<Item> {
    /// Receives the one result sent by a finite blocking job.
    pub(crate) async fn recv(mut self) -> Option<Item> {
        std::future::poll_fn(|context| self.poll_next(context)).await
    }

    pub(crate) fn poll_next(&mut self, context: &mut Context<'_>) -> Poll<Option<Item>> {
        let mut state = self.shared.state.lock_unpoisoned();
        if let Some(item) = state.items.pop_front() {
            self.shared.available.notify_one();
            return Poll::Ready(Some(item));
        }
        if state.senders == 0 {
            return Poll::Ready(None);
        }
        state.waker = Some(context.waker().clone());
        Poll::Pending
    }

    fn try_take(&self) -> Option<Item> {
        let mut state = self.shared.state.lock_unpoisoned();
        state.items.pop_front()
    }

    fn notify_available(&self) {
        let _state = self.shared.state.lock_unpoisoned();
        self.shared.available.notify_all();
    }
}

impl<Item> Drop for ChannelReceiver<Item> {
    fn drop(&mut self) {
        let mut state = self.shared.state.lock_unpoisoned();
        state.closed = true;
        self.shared.available.notify_all();
    }
}

type WorkerFuture =
    std::pin::Pin<Box<dyn Future<Output = Result<(), TransportError>> + Send + 'static>>;

/// Bounded, backpressured subscription to one streamed HTTP exchange.
///
/// The producer blocks when the bounded channel is full instead of aborting the
/// provider stream, and dropping the subscription cancels the worker.
pub struct Subscription<Item, Error> {
    receiver: Option<ChannelReceiver<StreamItem<Item>>>,
    terminal: ChannelReceiver<Result<(), StreamError<Error>>>,
    cancelled: Arc<AtomicBool>,
    work: Option<WorkerFuture>,
    work_failure: Option<TransportError>,
}

impl<Item, Error> Subscription<Item, Error> {
    pub(crate) fn new(
        receiver: ChannelReceiver<StreamItem<Item>>,
        terminal: ChannelReceiver<Result<(), StreamError<Error>>>,
        cancelled: Arc<AtomicBool>,
        work: WorkerFuture,
    ) -> Self {
        Self {
            receiver: Some(receiver),
            terminal,
            cancelled,
            work: Some(work),
            work_failure: None,
        }
    }

    /// Returns the shared cancellation signal for this subscription.
    #[must_use]
    pub fn cancellation(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    /// Cancels the worker and waits for it to stop.
    ///
    /// # Errors
    ///
    /// Returns any terminal streaming failure other than the cancellation
    /// itself, including a host blocking-job failure when no worker result
    /// was published.
    pub async fn close(mut self) -> Result<(), StreamError<Error>> {
        self.cancelled.store(true, Ordering::SeqCst);
        let terminal_pending = self.receiver.take().is_some();
        if let Some(work) = self.work.take()
            && let Err(error) = work.await
        {
            self.work_failure = Some(error);
        }
        match self.terminal.try_take() {
            Some(Err(StreamError::Transport(error))) if error.is_cancelled() => self
                .work_failure
                .map_or(Ok(()), |error| Err(StreamError::Transport(error))),
            Some(Err(error)) => Err(error),
            Some(Ok(())) => self
                .work_failure
                .map_or(Ok(()), |error| Err(StreamError::Transport(error))),
            None => match self.work_failure {
                Some(error) => Err(StreamError::Transport(error)),
                None if terminal_pending => Err(StreamError::Transport(
                    TransportError::BlockingResultMissing,
                )),
                None => Ok(()),
            },
        }
    }

    /// Polls the next buffered item or terminal failure.
    ///
    /// Drain the subscription to receive queued items before its terminal result.
    /// Call [`Self::close`] to join the worker even after the terminal result.
    ///
    /// The subscription is fused: once a terminal outcome has been reported,
    /// every later poll returns [`Poll::Ready`]`(None)`.
    pub fn poll_next(
        &mut self,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<StreamItem<Item>, StreamError<Error>>>> {
        if self.receiver.is_none() {
            return Poll::Ready(None);
        }
        if let Some(work) = self.work.as_mut()
            && let Poll::Ready(result) = work.as_mut().poll(context)
        {
            self.work = None;
            if let Err(error) = result {
                self.work_failure = Some(error);
            }
        }
        let Some(receiver) = self.receiver.as_mut() else {
            return Poll::Ready(None);
        };
        if self.cancelled.load(Ordering::SeqCst) {
            receiver.notify_available();
        }
        match receiver.poll_next(context) {
            Poll::Ready(Some(item)) => Poll::Ready(Some(Ok(item))),
            Poll::Ready(None) => match self.terminal.poll_next(context) {
                Poll::Ready(Some(Ok(()))) => {
                    self.receiver = None;
                    Poll::Ready(None)
                }
                Poll::Ready(Some(Err(error))) => {
                    self.receiver = None;
                    Poll::Ready(Some(Err(error)))
                }
                Poll::Ready(None) => {
                    self.receiver = None;
                    Poll::Ready(Some(Err(StreamError::Transport(
                        self.work_failure
                            .take()
                            .unwrap_or(TransportError::Transport),
                    ))))
                }
                Poll::Pending => Poll::Pending,
            },
            Poll::Pending => Poll::Pending,
        }
    }
}

impl<Item, Error> Drop for Subscription<Item, Error> {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}
