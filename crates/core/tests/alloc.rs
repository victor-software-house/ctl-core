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

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    env,
    hint::black_box,
    process::ExitCode,
};

use ctl_text::{Context, Overflow, Text, prefix_len, text_width};

struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

#[expect(
    unsafe_code,
    reason = "delegates GlobalAlloc straight to std::alloc::System while counting on the current thread"
)]
// Safety: forwards each call straight to `System` with no change to layout or
// memory rules.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.get() {
            ALLOCATIONS.set(ALLOCATIONS.get().saturating_add(1));
        }
        // SAFETY: forwards unchanged layout directly to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwards unchanged pointer and layout directly to System.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.get() {
            ALLOCATIONS.set(ALLOCATIONS.get().saturating_add(1));
        }
        // SAFETY: forwards unchanged pointer, layout, and new_size directly to
        // System.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count_allocs<T>(f: impl FnOnce() -> T) -> (usize, T) {
    ALLOCATIONS.set(0);
    COUNTING.set(true);
    let out = f();
    COUNTING.set(false);
    let n = ALLOCATIONS.get();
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
            .map(|&s| usize::from(black_box(text_width(s))) + black_box(prefix_len(s, 12)))
            .sum::<usize>()
    });
    match (total, allocs) {
        (0, _) => Err("expected non-zero width sum".to_owned()),
        (_, 0) => Ok(()),
        (_, count) => Err(format!(
            "ctl-text width/prefix_len allocated {count} times (expected 0)"
        )),
    }
}

fn check_wrap_profile_allocates_nothing() -> Result<(), String> {
    let ctx = Context::new(80);
    let profiles: Vec<_> = [
        ("[json|terminal|markdown|github|ai|sarif]", Overflow::Fold),
        (
            "Pretty-output colour policy. JSON never contains ANSI [default: auto]",
            Overflow::Fold,
        ),
        (
            "https://example.test/releases/0.9.0-rc.30/assets/sha256-9af3f74055616afb",
            Overflow::Fold,
        ),
        (
            "日本語テスト mixed ASCII + emoji ✔ width balancing",
            Overflow::Fold,
        ),
        (
            "crates/layout/src/table/widths/compact.rs",
            Overflow::Ellipsis,
        ),
    ]
    .into_iter()
    .map(|(text, overflow)| Text::plain(text).wrap_profile(&ctx, overflow))
    .collect();

    let (allocs, total) = count_allocs(|| {
        let mut sum: u64 = 0;
        for width in 4_u16..=80 {
            for profile in &profiles {
                let (metrics, folds) = black_box(profile.metrics_with_folds(black_box(width)));
                sum = sum
                    .saturating_add(u64::from(metrics.lines))
                    .saturating_add(u64::from(folds));
            }
        }
        sum
    });
    match (total, allocs) {
        (0, _) => Err("expected non-zero wrap profile metric sum".to_owned()),
        (_, 0) => Ok(()),
        (_, count) => Err(format!(
            "WrapProfile::metrics_with_folds allocated {count} times (expected 0)"
        )),
    }
}

type AllocCheck = (&'static str, fn() -> Result<(), String>);

fn run_harness(checks: &[AllocCheck]) -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let list = args.iter().any(|arg| arg == "--list");
    let ignored = args.iter().any(|arg| arg == "--ignored");
    let exact = args.iter().any(|arg| arg == "--exact");
    let mut filters: Vec<&str> = Vec::new();
    let mut skip_next = false;
    for arg in &args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(
            arg.as_str(),
            "--format" | "--color" | "--test-threads" | "--logfile" | "--skip"
        ) {
            skip_next = true;
            continue;
        }
        if !arg.starts_with('-') {
            filters.push(arg.as_str());
        }
    }
    let selected = |name: &str| {
        filters.is_empty()
            || filters
                .iter()
                .any(|f| if exact { name == *f } else { name.contains(f) })
    };
    match (list, ignored) {
        (true, false) => {
            for (name, _) in checks {
                if selected(name) {
                    println!("{name}: test");
                }
            }
            ExitCode::SUCCESS
        }
        (true | false, true) => ExitCode::SUCCESS,
        (false, false) => {
            let mut failed = false;
            for &(name, check) in checks {
                if !selected(name) {
                    continue;
                }
                match check() {
                    Ok(()) => println!("ok {name}"),
                    Err(msg) => {
                        eprintln!("FAIL {name}: {msg}");
                        failed = true;
                    }
                }
            }
            if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
    }
}

fn main() -> ExitCode {
    let checks: [AllocCheck; 2] = [
        ("text_width_zero_alloc", check_text_width_allocates_nothing),
        (
            "wrap_profile_metrics_zero_alloc",
            check_wrap_profile_allocates_nothing,
        ),
    ];
    run_harness(&checks)
}
