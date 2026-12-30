// `in_place` counts a reallocation as the difference in size, which is what dlmalloc, the wasm32
// guest's allocator, does for the newest large block. `copying` counts both blocks, and no
// allocator does worse. Both have to fit the guest's 64 MiB store.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static IN_PLACE_LIVE: Cell<usize> = const { Cell::new(0) };
    static IN_PLACE_PEAK: Cell<usize> = const { Cell::new(0) };
    static COPYING_LIVE: Cell<usize> = const { Cell::new(0) };
    static COPYING_PEAK: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Measurement {
    pub(crate) in_place: usize,
    pub(crate) copying: usize,
}

impl Measurement {
    pub(crate) fn describe(self) -> String {
        format!(
            "{:.1} MiB in place, {:.1} MiB copying",
            self.in_place as f64 / (1024.0 * 1024.0),
            self.copying as f64 / (1024.0 * 1024.0)
        )
    }
}

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: every method forwards to `System`, the platform allocator, with the same pointer and
// layout it was handed, and only updates thread-local counters around the call.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record(layout.size().cast_signed(), layout.size().cast_signed());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        record(-layout.size().cast_signed(), -layout.size().cast_signed());
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(0, new_size.cast_signed());
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        if moved.is_null() {
            record(0, -new_size.cast_signed());
        } else {
            record(
                new_size.cast_signed() - layout.size().cast_signed(),
                -layout.size().cast_signed(),
            );
        }
        moved
    }
}

// `try_with`, because an allocation while the thread's locals are torn down must not panic inside
// the allocator.
fn record(in_place: isize, copying: isize) {
    let _ = ARMED.try_with(|armed| {
        if !armed.get() {
            return;
        }
        accumulate(&IN_PLACE_LIVE, &IN_PLACE_PEAK, in_place);
        accumulate(&COPYING_LIVE, &COPYING_PEAK, copying);
    });
}

fn accumulate(
    live: &'static std::thread::LocalKey<Cell<usize>>,
    peak: &'static std::thread::LocalKey<Cell<usize>>,
    delta: isize,
) {
    let _ = live.try_with(|live| {
        let current = live.get().saturating_add_signed(delta);
        live.set(current);
        let _ = peak.try_with(|peak| {
            if current > peak.get() {
                peak.set(current);
            }
        });
    });
}

pub(crate) fn measure<T>(body: impl FnOnce() -> T) -> (T, Measurement) {
    assert!(
        !ARMED.get(),
        "a measurement is already running on this thread"
    );
    for counter in [&IN_PLACE_LIVE, &IN_PLACE_PEAK, &COPYING_LIVE, &COPYING_PEAK] {
        counter.set(0);
    }
    ARMED.set(true);
    let value = body();
    ARMED.set(false);
    (
        value,
        Measurement {
            in_place: IN_PLACE_PEAK.get(),
            copying: COPYING_PEAK.get(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::measure;

    #[test]
    fn the_counter_tracks_a_peak_and_then_releases_it() {
        let before = vec![0_u8; 4 * 1024 * 1024];
        let (kept, measured) = measure(|| {
            let transient = vec![0_u8; 8 * 1024 * 1024];
            assert_eq!(transient.len(), 8 * 1024 * 1024);
            drop(transient);
            vec![0_u8; 1024 * 1024]
        });
        assert_eq!(kept.len(), 1024 * 1024);
        assert!(measured.in_place >= 8 * 1024 * 1024, "{measured:?}");
        assert!(
            measured.in_place < 12 * 1024 * 1024,
            "the pre-armed allocation was counted: {measured:?}"
        );
        assert_eq!(before.len(), 4 * 1024 * 1024);

        let (_, quiet) = measure(|| ());
        assert_eq!(quiet.in_place, 0);
        assert_eq!(quiet.copying, 0);
    }

    #[test]
    fn a_growing_buffer_separates_the_two_accounting_models() {
        let (length, measured) = measure(|| {
            let mut buffer: Vec<u8> = Vec::with_capacity(1024 * 1024);
            buffer.resize(1024 * 1024, 1);
            buffer.extend_from_slice(&[2; 1024]);
            buffer.len()
        });
        assert_eq!(length, 1024 * 1024 + 1024);
        assert!(measured.copying > measured.in_place, "{measured:?}");
        assert!(measured.in_place >= 2 * 1024 * 1024, "{measured:?}");
    }
}
