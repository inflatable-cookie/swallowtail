use super::{AttachmentReadFailure, read_bounded_attachment};

#[cfg(unix)]
#[test]
fn a_read_of_an_unbounded_stream_stops_at_the_size_bound() {
    // `/dev/zero` never ends, so an unbounded read cannot return at all. A
    // bounded read must reject after the extra byte instead of draining an
    // arbitrary stream into memory.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = read_bounded_attachment("/dev/zero", 8);
        let _ = sender.send(outcome);
    });
    let outcome = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a bounded attachment read returns without draining the stream");
    assert_eq!(outcome, Err(AttachmentReadFailure::TooLarge));
}

#[test]
fn a_missing_file_is_reported_as_unreadable() {
    assert_eq!(
        read_bounded_attachment("/nonexistent/swallowtail-attachment", 8),
        Err(AttachmentReadFailure::Unreadable)
    );
}
