//! Helpers shared by the transport integration tests. One copy keeps every test
//! waiting and failing the same way.

use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::transport::{ConnectionInfo, TaggedEvent, TransportEvent};

/// Upper bound for one awaited transport event.
const EVENT_WAIT_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_SLICE: Duration = Duration::from_millis(200);

/// Waits until an event matches `predicate` (other events are skipped).
pub(crate) async fn wait_for(
    receiver: &mut mpsc::Receiver<TaggedEvent>,
    predicate: impl Fn(&TransportEvent) -> bool,
) -> bool {
    let deadline = tokio::time::Instant::now() + EVENT_WAIT_TIMEOUT;
    while tokio::time::Instant::now() < deadline {
        match timeout(POLL_SLICE, receiver.recv()).await {
            Ok(Some(event)) => {
                if predicate(&event.event) {
                    return true;
                }
            }
            Ok(None) => return false,
            Err(_) => {}
        }
    }
    false
}

/// Waits for the next `ConnectionOpened` and returns its info.
pub(crate) async fn wait_for_connection(
    receiver: &mut mpsc::Receiver<TaggedEvent>,
) -> ConnectionInfo {
    let deadline = tokio::time::Instant::now() + EVENT_WAIT_TIMEOUT;
    while tokio::time::Instant::now() < deadline {
        match timeout(POLL_SLICE, receiver.recv()).await {
            Ok(Some(event)) => {
                if let TransportEvent::ConnectionOpened { info } = event.event {
                    return info;
                }
            }
            Ok(None) => break,
            Err(_) => {}
        }
    }
    panic!("connection opened event not received");
}
