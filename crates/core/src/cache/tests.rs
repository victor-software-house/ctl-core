use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rstest::rstest;

use super::{Cache, CachePolicy, Clock, Lifetime};

struct ManualClock {
    current: Mutex<Instant>,
}

impl ManualClock {
    fn new() -> Self {
        Self {
            current: Mutex::new(Instant::now()),
        }
    }

    fn advance(&self, delta: Duration) {
        let mut guard = self.current.lock().expect("manual clock lock");
        *guard += delta;
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        *self.current.lock().expect("manual clock lock")
    }
}

#[rstest]
#[case::off("off", Lifetime::Bypass)]
#[case::zero("0", Lifetime::Bypass)]
#[case::zero_seconds("0s", Lifetime::Bypass)]
#[case::zero_minutes("0m", Lifetime::Bypass)]
#[case::none_upper("NONE", Lifetime::Bypass)]
#[case::bypass("bypass", Lifetime::Bypass)]
#[case::false_kw("false", Lifetime::Bypass)]
#[case::process("process", Lifetime::Process)]
#[case::forever("FOREVER", Lifetime::Process)]
#[case::infinite("infinite", Lifetime::Process)]
#[case::bare_seconds("300", Lifetime::Ttl(Duration::from_secs(300)))]
#[case::explicit_seconds("45s", Lifetime::Ttl(Duration::from_secs(45)))]
#[case::millis("250ms", Lifetime::Ttl(Duration::from_millis(250)))]
#[case::minutes("5m", Lifetime::Ttl(Duration::from_secs(300)))]
#[case::hours("2h", Lifetime::Ttl(Duration::from_secs(7200)))]
#[case::trimmed("  10m  ", Lifetime::Ttl(Duration::from_secs(600)))]
fn lifetime_parse_accepts_valid_inputs(#[case] raw: &str, #[case] expected: Lifetime) {
    assert_eq!(Lifetime::parse(raw).expect("valid lifetime"), expected);
}

#[rstest]
#[case::empty("")]
#[case::blank("   ")]
#[case::negative("-5s")]
#[case::unknown_unit("10d")]
#[case::word("banana")]
#[case::overflow_hours("18446744073709551615h")]
fn lifetime_parse_rejects_invalid_inputs(#[case] raw: &str) {
    let err = Lifetime::parse(raw).expect_err("invalid lifetime");
    assert_eq!(err.input(), raw);
    assert_eq!(
        err.to_string(),
        format!(
            "invalid cache lifetime `{raw}`: expected `off`, `process`, or a duration such as `300`, `5m`, `30s`, `500ms`, or `1h`"
        )
    );
}

#[test]
fn lifetime_parse_error_display_snapshot() {
    let err = Lifetime::parse("banana").expect_err("invalid lifetime");
    insta::assert_snapshot!(
        err.to_string(),
        @"invalid cache lifetime `banana`: expected `off`, `process`, or a duration such as `300`, `5m`, `30s`, `500ms`, or `1h`"
    );
}

#[test]
fn ttl_hits_until_exact_boundary_and_reloads_after_expiry() {
    let clock = ManualClock::new();
    let cache = Cache::with_clock(CachePolicy::ttl(Duration::from_secs(60)), clock);
    let calls = AtomicUsize::new(0);

    let first = cache
        .get_or_try_insert_with::<&str, _>("cmd".to_owned(), || {
            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(format!("tok-{n}"))
        })
        .expect("first load");
    assert_eq!(first, "tok-1");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    cache.clock.advance(Duration::from_secs(59));
    let meta = cache.freshness("cmd").expect("entry still fresh at 59s");
    assert_eq!(meta.age, Duration::from_secs(59));
    assert_eq!(meta.remaining_ttl, Some(Duration::from_secs(1)));
    assert_eq!(meta.remaining_tti, None);

    let second = cache
        .get_or_try_insert_with::<&str, _>("cmd".to_owned(), || {
            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(format!("tok-{n}"))
        })
        .expect("cached hit");
    assert_eq!(second, "tok-1");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    cache.clock.advance(Duration::from_secs(1));
    assert_eq!(cache.freshness("cmd"), None);
    assert!(cache.is_empty());

    let third = cache
        .get_or_try_insert_with::<&str, _>("cmd".to_owned(), || {
            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(format!("tok-{n}"))
        })
        .expect("reloaded after expiry");
    assert_eq!(third, "tok-2");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn time_to_idle_slides_on_read_and_expires_when_unread() {
    let clock = ManualClock::new();
    let policy = CachePolicy::process_lifetime().with_time_to_idle(Duration::from_secs(30));
    let cache = Cache::with_clock(policy, clock);

    cache.insert("k".to_owned(), "v".to_owned());
    cache.clock.advance(Duration::from_secs(20));
    assert_eq!(cache.get("k").as_deref(), Some("v"));

    cache.clock.advance(Duration::from_secs(20));
    let meta = cache.freshness("k").expect("fresh after sliding access");
    assert_eq!(meta.age, Duration::from_secs(40));
    assert_eq!(meta.idle, Duration::from_secs(20));
    assert_eq!(meta.remaining_ttl, None);
    assert_eq!(meta.remaining_tti, Some(Duration::from_secs(10)));

    cache.clock.advance(Duration::from_secs(10));
    assert_eq!(cache.get("k"), None);
}

#[test]
fn bypass_never_stores_and_errors_are_never_cached() {
    let bypass = Cache::new(CachePolicy::bypass());
    let calls = AtomicUsize::new(0);
    let a = bypass.get_or_insert_with("k".to_owned(), || calls.fetch_add(1, Ordering::SeqCst));
    let b = bypass.get_or_insert_with("k".to_owned(), || calls.fetch_add(1, Ordering::SeqCst));
    assert_eq!((a, b), (0, 1));
    assert!(bypass.is_empty());

    let cache = Cache::new(CachePolicy::default());
    let err = cache
        .get_or_try_insert_with("k".to_owned(), || Err::<String, &str>("boom"))
        .expect_err("loader error must propagate");
    assert_eq!(err, "boom");
    assert!(cache.is_empty());

    let ok = cache
        .get_or_try_insert_with::<&str, _>("k".to_owned(), || Ok("recovered".to_owned()))
        .expect("subsequent load succeeds");
    assert_eq!(ok, "recovered");
}

#[test]
fn lru_eviction_and_explicit_invalidation_work_deterministically() {
    let cache = Cache::with_clock(
        CachePolicy::process_lifetime().with_max_entries(2),
        ManualClock::new(),
    );
    cache.insert("a".to_owned(), "1".to_owned());
    cache.insert("b".to_owned(), "2".to_owned());
    // Touch `a` so `b` becomes least-recently-used.
    assert_eq!(cache.get("a").as_deref(), Some("1"));
    cache.insert("c".to_owned(), "3".to_owned());

    assert_eq!(cache.get("b"), None);
    assert_eq!(cache.get("a").as_deref(), Some("1"));
    assert_eq!(cache.get("c").as_deref(), Some("3"));

    assert_eq!(cache.invalidate_if(|k, _| k == "a"), 1);
    assert!(!cache.invalidate("a"));
    assert!(cache.invalidate("c"));
    assert!(cache.is_empty());
}

#[test]
fn debug_redacts_stored_values_and_purge_expired_sweeps() {
    let cache = Cache::with_clock(
        CachePolicy::ttl(Duration::from_secs(10)),
        ManualClock::new(),
    );
    cache.insert("tok_cmd".to_owned(), "ghp_super_secret_token".to_owned());

    let debug_text = format!("{cache:?}");
    insta::assert_snapshot!(
        debug_text,
        @"Cache { policy: CachePolicy { lifetime: Ttl(10s), time_to_idle: None, max_entries: Some(64) }, entries: 1, .. }"
    );

    cache.clock.advance(Duration::from_secs(10));
    assert_eq!(cache.purge_expired(), 1);
    assert_eq!(cache.purge_expired(), 0);
}
