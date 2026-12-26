//! Measures heap use, so that tests can check that crafted input does not make
//! the library allocate out of proportion to its size.

/// Counts what each thread holds, because the test harness runs tests in
/// parallel and one test must not see the allocations of another.
struct TrackingAllocator;

// SAFETY: every call is forwarded to the system allocator unchanged.
unsafe impl std::alloc::GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        track(layout.size().cast_signed());
        unsafe { std::alloc::System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        track(-layout.size().cast_signed());
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

thread_local! {
    static LIVE: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static PEAK: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// Runs `f` and returns its result with the largest number of bytes that it
/// held on the heap at any one time.
pub fn peak_allocation<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.get();
    PEAK.set(before);
    let result = f();
    let peak = PEAK.get() - before;

    (result, usize::try_from(peak).expect("peak is at least the start value"))
}

fn track(bytes: isize) {
    let live = LIVE.get() + bytes;
    LIVE.set(live);
    PEAK.set(PEAK.get().max(live));
}

#[test]
fn peak_allocation_reports_the_largest_live_size() {
    let ((), peak) = peak_allocation(|| {
        drop(Vec::<u8>::with_capacity(1000));
        drop(Vec::<u8>::with_capacity(3000));
        drop(Vec::<u8>::with_capacity(2000));
    });

    assert_eq!(peak, 3000);
}
