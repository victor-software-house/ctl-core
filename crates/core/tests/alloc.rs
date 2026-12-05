//! Always-on deterministic allocation gate for `ctl-core` hot paths.
//!
//! Runs inside `verify:test` on every pull request (macOS and Linux, no
//! Valgrind required) using a per-thread counting allocator wrapping
//! [`System`].

#![allow(
    missing_docs,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "harness = false allocation gate prints concise pass/fail diagnostics"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::process::ExitCode;

use ctl_text::{prefix_len, text_width};

struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

#[expect(
    unsafe_code,
    reason = "delegates GlobalAlloc straight to std::alloc::System while counting on the current thread"
)]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNTING.with(|active| {
            if active.get() {
                ALLOCATIONS.with(|count| count.set(count.get().saturating_add(1)));
            }
        });
        // SAFETY: forwards unchanged layout directly to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwards unchanged pointer and layout directly to System.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        COUNTING.with(|active| {
            if active.get() {
                ALLOCATIONS.with(|count| count.set(count.get().saturating_add(1)));
            }
        });
        // SAFETY: forwards unchanged pointer, layout, and new_size directly to
        // System.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count_allocs<T>(f: impl FnOnce() -> T) -> (usize, T) {
    ALLOCATIONS.with(|count| count.set(0));
    COUNTING.with(|active| active.set(true));
    let out = f();
    COUNTING.with(|active| active.set(false));
    let n = ALLOCATIONS.with(Cell::get);
    (n, out)
}

fn check_text_width_allocates_nothing() -> Result<(), String> {
    let samples = [
        "ctl-core 0.8.0 plain ascii line",
        "日本語のターミナル幅チェック",
        "mixed ascii + emoji ✔ and symbols →",
    ];
    let (allocs, total) = count_allocs(|| {
        samples
            .iter()
            .map(|&s| black_box(text_width(s)) + black_box(prefix_len(s, 12)))
            .sum::<usize>()
    });
    if total == 0 {
        return Err("expected non-zero width sum".to_owned());
    }
    if allocs != 0 {
        return Err(format!(
            "ctl-text width/prefix_len allocated {allocs} times (expected 0)"
        ));
    }
    Ok(())
}

fn main() -> ExitCode {
    match check_text_width_allocates_nothing() {
        Ok(()) => {
            println!("ok text_width_zero_alloc");
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("FAIL text_width_zero_alloc: {msg}");
            ExitCode::FAILURE
        }
    }
}
