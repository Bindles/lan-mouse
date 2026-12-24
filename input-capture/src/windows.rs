use async_trait::async_trait;
use core::task::{Context, Poll};
use event_thread::EventThread;
use futures::Stream;
use std::pin::Pin;

use std::task::ready;
use tokio::sync::mpsc::{Receiver, UnboundedReceiver, channel, unbounded_channel};

use super::{Capture, CaptureError, CaptureEvent, Position};

mod display_util;
mod event_thread;

/// Install or clear a listener for physical F1 key down/up events. While a
/// listener is set, Windows F1 events pass to it and are not sent to apps or
/// to the other PC.
pub(crate) fn set_f1_listener(listener: Option<Box<dyn Fn(bool) + Send + Sync>>) {
    event_thread::set_f1_listener(listener);
}

pub(crate) fn set_switch_listener(listener: Option<Box<dyn Fn(&'static str) + Send + Sync>>) {
    event_thread::set_switch_listener(listener);
}

pub struct WindowsInputCapture {
    event_rx: Receiver<(Position, CaptureEvent)>,
    release_rx: UnboundedReceiver<Position>,
    event_thread: EventThread,
}

#[async_trait(?Send)]
impl Capture for WindowsInputCapture {
    async fn create(&mut self, pos: Position) -> Result<(), CaptureError> {
        self.event_thread.create(pos);
        Ok(())
    }

    async fn destroy(&mut self, pos: Position) -> Result<(), CaptureError> {
        self.event_thread.destroy(pos);
        Ok(())
    }

    async fn release(&mut self) -> Result<(), CaptureError> {
        self.event_thread.release_capture();
        Ok(())
    }

    async fn terminate(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    async fn start(&mut self, pos: Position) -> Result<bool, CaptureError> {
        self.event_thread.start_capture(pos);
        Ok(true)
    }
}

impl WindowsInputCapture {
    pub(crate) fn new() -> Self {
        // A large buffer keeps fast mouse motion from being dropped while
        // the event is on its way to the daemon.
        let (event_tx, event_rx) = channel(512);
        let (release_tx, release_rx) = unbounded_channel();
        let event_thread = EventThread::new(event_tx, release_tx);
        Self {
            event_thread,
            event_rx,
            release_rx,
        }
    }
}

impl Stream for WindowsInputCapture {
    type Item = Result<(Position, CaptureEvent), CaptureError>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Poll::Ready(Some(pos)) = self.release_rx.poll_recv(cx) {
            return Poll::Ready(Some(Ok((pos, CaptureEvent::Release))));
        }
        match ready!(self.event_rx.poll_recv(cx)) {
            None => Poll::Ready(None),
            Some(e) => Poll::Ready(Some(Ok(e))),
        }
    }
}
