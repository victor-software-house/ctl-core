use std::{
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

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

#[test]
fn invalidate_if_preserves_entry_replaced_while_predicate_runs() {
    let cache = Cache::with_clock(CachePolicy::process_lifetime(), ManualClock::new());
    cache.insert("k".to_owned(), "stale".to_owned());

    let removed = cache.invalidate_if(|key, value| {
        if key == "k" && value == "stale" {
            // Simulate a concurrent writer replacing `k` before `invalidate_if`
            // re-acquires the lock.
            cache.insert("k".to_owned(), "fresh".to_owned());
            true
        } else {
            false
        }
    });

    assert_eq!(removed, 0);
    assert_eq!(cache.get("k").as_deref(), Some("fresh"));
}

#[rstest]
#[case::bypass(CachePolicy::bypass(), 2)]
#[case::tighter_ttl(CachePolicy::ttl(Duration::from_secs(10)), 2)]
#[case::default_ttl(CachePolicy::ttl(Duration::from_secs(60)), 1)]
fn get_or_try_insert_with_policy_honors_override(
    #[case] override_policy: CachePolicy,
    #[case] expected_loads: usize,
) {
    let cache = Cache::with_clock(
        CachePolicy::ttl(Duration::from_secs(60)),
        ManualClock::new(),
    );
    let mut loads = 0usize;
    let first = cache
        .get_or_try_insert_with_policy::<&str, _>("k".to_owned(), override_policy, || {
            loads += 1;
            Ok("v1".to_owned())
        })
        .expect("first load");
    assert_eq!(first, "v1");

    cache.clock.advance(Duration::from_secs(15));
    let _ = cache
        .get_or_try_insert_with_policy::<&str, _>("k".to_owned(), override_policy, || {
            loads += 1;
            Ok("v2".to_owned())
        })
        .expect("second load");
    assert_eq!(loads, expected_loads);
}

#[test]
fn policy_builders_defaults_and_error_source_are_exercised() {
    use std::error::Error as _;

    assert_eq!(Lifetime::default(), CachePolicy::DEFAULT_LIFETIME);
    let policy = CachePolicy::default()
        .with_time_to_idle(Duration::from_secs(30))
        .without_time_to_idle()
        .with_max_entries(8)
        .without_max_entries();
    assert_eq!(policy.lifetime(), CachePolicy::DEFAULT_LIFETIME);
    assert_eq!(policy.time_to_idle(), None);
    assert_eq!(policy.max_entries(), None);

    let cache = Cache::<String, String>::default();
    assert_eq!(cache.policy(), CachePolicy::default());
    assert_eq!(
        cache.get_or_insert_with("a".to_owned(), || "1".to_owned()),
        "1"
    );
    assert_eq!(cache.len(), 1);
    cache.clear();
    assert!(cache.is_empty());

    let overflow = Lifetime::parse("99999999999999999999999999s")
        .expect_err("u64 overflow must return ParseIntError source");
    assert_eq!(overflow.input(), "99999999999999999999999999s");
    assert!(overflow.source().is_some());

    let bad_unit = Lifetime::parse("10w").expect_err("unknown unit must fail");
    assert!(bad_unit.source().is_none());
}

#[test]
fn policy_override_preserves_cache_capacity_and_other_entries() {
    let cache = Cache::with_clock(
        CachePolicy::ttl(Duration::from_secs(60)).with_max_entries(2),
        ManualClock::new(),
    );
    cache.insert("keep".to_owned(), "v1".to_owned());
    cache.clock.advance(Duration::from_secs(20));

    // A tighter per-call TTL with no capacity cap must neither purge `keep`
    // (still fresh under the cache's 60s policy) nor allow exceeding
    // max_entries=2.
    let unbounded_tight = CachePolicy::ttl(Duration::from_secs(5)).without_max_entries();
    let _ = cache
        .get_or_try_insert_with_policy::<&str, _>("second".to_owned(), unbounded_tight, || {
            Ok("v2".to_owned())
        })
        .expect("insert second");
    assert_eq!(cache.get("keep").as_deref(), Some("v1"));

    let _ = cache
        .get_or_try_insert_with_policy::<&str, _>("third".to_owned(), unbounded_tight, || {
            Ok("v3".to_owned())
        })
        .expect("insert third");
    assert_eq!(cache.len(), 2);

    // If a tighter override misses on `keep` and its loader fails, `keep` must
    // remain cached for callers using the cache's own policy.
    let err = cache
        .get_or_try_insert_with_policy("keep".to_owned(), unbounded_tight, || {
            Err::<String, &str>("loader failed")
        })
        .expect_err("loader error must propagate");
    assert_eq!(err, "loader failed");
    assert_eq!(cache.get("keep").as_deref(), Some("v1"));

    // A looser override (e.g. Lifetime::Process) can still read an unswept
    // entry past the cache's default TTL without evicting it or reviving its
    // TTI clock for default-policy callers.
    let tti_cache = Cache::with_clock(
        CachePolicy::process_lifetime().with_time_to_idle(Duration::from_secs(10)),
        ManualClock::new(),
    );
    tti_cache.insert("k".to_owned(), "v1".to_owned());
    tti_cache.clock.advance(Duration::from_secs(15));
    let extended = tti_cache
        .get_or_try_insert_with_policy::<&str, _>(
            "k".to_owned(),
            CachePolicy::process_lifetime(),
            || Ok("reloaded".to_owned()),
        )
        .expect("looser override reads unswept entry");
    assert_eq!(extended, "v1");
    assert_eq!(tti_cache.get("k"), None);
}

#[test]
fn invalidate_if_skips_and_purges_expired_entries() {
    let cache = Cache::with_clock(
        CachePolicy::ttl(Duration::from_secs(30)),
        ManualClock::new(),
    );
    cache.insert("stale".to_owned(), "old".to_owned());
    cache.clock.advance(Duration::from_secs(20));
    cache.insert("fresh".to_owned(), "new".to_owned());
    cache.clock.advance(Duration::from_secs(15));

    let mut seen = Vec::new();
    let removed = cache.invalidate_if(|key, _| {
        seen.push(key.clone());
        true
    });
    assert_eq!(seen, vec!["fresh".to_owned()]);
    assert_eq!(removed, 1);
    assert!(cache.is_empty());
}
