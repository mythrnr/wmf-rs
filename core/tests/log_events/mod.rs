//! Counts log events, so that tests can check that crafted input does not
//! flood the log.

/// Counts the events of each thread, because the test harness runs tests in
/// parallel and one test must not see the events of another.
struct CountingSubscriber;

impl tracing::Subscriber for CountingSubscriber {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::INFO
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn event(&self, _: &tracing::Event<'_>) {
        EVENTS.set(EVENTS.get() + 1);
    }

    fn exit(&self, _: &tracing::span::Id) {}

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(
        &self,
        _: &tracing::span::Id,
        _: &tracing::span::Id,
    ) {
    }
}

thread_local! {
    static EVENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Runs `f` and returns its result with the number of events that it logged
/// at the info level, which is the default of `wmf-cli`, or above.
pub fn count<T>(f: impl FnOnce() -> T) -> (T, usize) {
    static INSTALL: std::sync::Once = std::sync::Once::new();

    // A subscriber for the current thread only would need the `std` feature of
    // `tracing`, which this crate does not enable.
    INSTALL.call_once(|| {
        tracing::dispatcher::set_global_default(tracing::Dispatch::new(
            CountingSubscriber,
        ))
        .expect("another subscriber is installed");
    });

    let before = EVENTS.get();
    let result = f();

    (result, EVENTS.get() - before)
}

#[test]
fn count_ignores_events_below_info() {
    let ((), events) = count(|| {
        tracing::error!("counted");
        tracing::warn!("counted");
        tracing::info!("counted");
        tracing::debug!("not counted");
    });

    assert_eq!(events, 3);
}
