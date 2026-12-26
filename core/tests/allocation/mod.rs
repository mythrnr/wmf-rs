//! Measures heap use, so that tests can check that crafted input does not make
//! the library allocate out of proportion to its size.

/// What a piece of code allocated, in bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeapUse {
    /// The most that was held at any one time.
    pub peak: usize,
    /// The sum of all allocations, including those that were freed again.
    pub total: usize,
}

/// Counts what each thread holds, because the test harness runs tests in
/// parallel and one test must not see the allocations of another.
struct TrackingAllocator;

// SAFETY: every call is forwarded to the system allocator unchanged.
unsafe impl std::alloc::GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let live = LIVE.get() + layout.size().cast_signed();
        LIVE.set(live);
        PEAK.set(PEAK.get().max(live));
        TOTAL.set(TOTAL.get() + layout.size());

        unsafe { std::alloc::System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        LIVE.set(LIVE.get() - layout.size().cast_signed());

        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

thread_local! {
    // Signed, because a thread can free what another one has allocated.
    static LIVE: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static PEAK: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static TOTAL: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Runs `f` and returns its result with what it allocated.
pub fn measure<T>(f: impl FnOnce() -> T) -> (T, HeapUse) {
    let live = LIVE.get();
    let total = TOTAL.get();
    PEAK.set(live);
    let result = f();
    let peak = usize::try_from(PEAK.get() - live)
        .expect("peak is at least the start value");

    (result, HeapUse { peak, total: TOTAL.get() - total })
}

#[test]
fn measure_reports_peak_and_total() {
    let ((), heap) = measure(|| {
        drop(Vec::<u8>::with_capacity(1000));
        drop(Vec::<u8>::with_capacity(3000));
        drop(Vec::<u8>::with_capacity(2000));
    });

    assert_eq!(heap, HeapUse { peak: 3000, total: 6000 });
}
