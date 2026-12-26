//! Bounded, TTL/TTI-aware in-memory caching for resolved values.
//!
//! Designed for process-local and daemon-scoped caching of values resolved
//! through commands, network lookups, or expensive derivations, without
//! coupling caching to environment-variable precedence or background threads.
//!
//! Synchronous callers inject a [`Clock`] (defaulting to [`SystemClock`]) so
//! expiration and idle-window edges are tested deterministically without
//! sleeping.

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::error::Error;
use std::fmt;
use std::num::ParseIntError;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ctl_text::StrExt;

/// Monotonic time source used to evaluate cache freshness and eviction.
pub trait Clock: Send + Sync {
    /// Returns the current monotonic instant.
    fn now(&self) -> Instant;
}

/// Default [`Clock`] backed by [`Instant::now`].
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Failure returned when parsing a [`Lifetime`] string fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseLifetimeError {
    raw: String,
    source: Option<ParseIntError>,
}

impl ParseLifetimeError {
    fn invalid(raw: &str) -> Self {
        Self {
            raw: raw.to_owned(),
            source: None,
        }
    }

    fn parse_int(raw: &str, source: ParseIntError) -> Self {
        Self {
            raw: raw.to_owned(),
            source: Some(source),
        }
    }

    /// Returns the rejected input string.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.raw
    }
}

impl fmt::Display for ParseLifetimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid cache lifetime `{}`: expected `off`, `process`, or a duration such as `300`, `5m`, `30s`, `500ms`, or `1h`",
            self.raw
        )
    }
}

impl Error for ParseLifetimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_ref()
            .map(|err| -> &(dyn Error + 'static) { err })
    }
}

/// How long a cached entry remains fresh after insertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    /// Expire once the given duration has elapsed since insertion.
    Ttl(Duration),
    /// Retain until capacity eviction or explicit invalidation.
    Process,
    /// Disable caching: lookups always miss and loaders run without storing.
    Bypass,
}

impl Default for Lifetime {
    fn default() -> Self {
        CachePolicy::DEFAULT_LIFETIME
    }
}

impl Lifetime {
    /// Parses a human- or environment-supplied lifetime specification.
    ///
    /// Accepted forms (case-insensitive, trimmed):
    ///
    /// - `0`, `off`, `none`, `bypass`, `false` -> [`Lifetime::Bypass`]
    /// - `process`, `forever`, `infinite` -> [`Lifetime::Process`]
    /// - `<n>` or `<n>s` -> seconds (`0` maps to [`Lifetime::Bypass`])
    /// - `<n>ms` -> milliseconds (`0` maps to [`Lifetime::Bypass`])
    /// - `<n>m` -> minutes (`0` maps to [`Lifetime::Bypass`])
    /// - `<n>h` -> hours (`0` maps to [`Lifetime::Bypass`])
    ///
    /// # Errors
    ///
    /// Returns [`ParseLifetimeError`] when the input is empty, negative,
    /// overflows `u64` duration arithmetic, or uses an unknown unit.
    pub fn parse(raw: &str) -> Result<Self, ParseLifetimeError> {
        let Some(trimmed) = raw.non_blank() else {
            return Err(ParseLifetimeError::invalid(raw));
        };
        let lower = trimmed.to_ascii_lowercase();
        match lower.as_str() {
            "0" | "off" | "none" | "bypass" | "false" => return Ok(Self::Bypass),
            "process" | "forever" | "infinite" => return Ok(Self::Process),
            _ => {}
        }

        let split = lower
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(lower.len());
        let (digits, suffix) = lower
            .split_at_checked(split)
            .ok_or_else(|| ParseLifetimeError::invalid(raw))?;
        let unit = match suffix {
            "" | "s" => DurationUnit::Seconds,
            "ms" => DurationUnit::Millis,
            "m" => DurationUnit::Minutes,
            "h" => DurationUnit::Hours,
            _ => return Err(ParseLifetimeError::invalid(raw)),
        };
        let amount: u64 = digits
            .parse()
            .map_err(|source| ParseLifetimeError::parse_int(raw, source))?;
        if amount == 0 {
            return Ok(Self::Bypass);
        }
        let duration = unit
            .to_duration(amount)
            .ok_or_else(|| ParseLifetimeError::invalid(raw))?;
        Ok(Self::Ttl(duration))
    }
}

#[derive(Debug, Clone, Copy)]
enum DurationUnit {
    Millis,
    Seconds,
    Minutes,
    Hours,
}

impl DurationUnit {
    fn to_duration(self, amount: u64) -> Option<Duration> {
        match self {
            Self::Millis => Some(Duration::from_millis(amount)),
            Self::Seconds => Some(Duration::from_secs(amount)),
            Self::Minutes => amount.checked_mul(60).map(Duration::from_secs),
            Self::Hours => amount.checked_mul(3600).map(Duration::from_secs),
        }
    }
}

/// Freshness and eviction policy for a [`Cache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachePolicy {
    lifetime: Lifetime,
    time_to_idle: Option<Duration>,
    max_entries: Option<usize>,
}

impl CachePolicy {
    /// Default time-to-live (5 minutes): avoids redundant command invocations
    /// during multi-step runs while limiting exposure to rotated credentials.
    pub const DEFAULT_TTL: Duration = Duration::from_secs(300);

    /// Default entry lifetime (`Lifetime::Ttl(DEFAULT_TTL)`).
    pub const DEFAULT_LIFETIME: Lifetime = Lifetime::Ttl(Self::DEFAULT_TTL);

    /// Default entry capacity bound for LRU eviction.
    pub const DEFAULT_MAX_ENTRIES: usize = 64;

    /// Creates a policy with the default 5-minute TTL, no idle expiry, and a
    /// 64-entry LRU capacity cap.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            lifetime: Self::DEFAULT_LIFETIME,
            time_to_idle: None,
            max_entries: Some(Self::DEFAULT_MAX_ENTRIES),
        }
    }

    /// Creates a policy with a fixed time-to-live and the default capacity cap.
    #[must_use]
    pub const fn ttl(duration: Duration) -> Self {
        Self::new().with_ttl(duration)
    }

    /// Creates a policy that retains entries for the lifetime of the cache
    /// (subject to capacity eviction and explicit invalidation).
    #[must_use]
    pub const fn process_lifetime() -> Self {
        Self::new().with_lifetime(Lifetime::Process)
    }

    /// Creates a policy that disables caching completely.
    #[must_use]
    pub const fn bypass() -> Self {
        Self::new().with_lifetime(Lifetime::Bypass)
    }

    /// Overrides the entry [`Lifetime`].
    #[must_use]
    pub const fn with_lifetime(mut self, lifetime: Lifetime) -> Self {
        self.lifetime = lifetime;
        self
    }

    /// Overrides the entry time-to-live.
    #[must_use]
    pub const fn with_ttl(mut self, duration: Duration) -> Self {
        self.lifetime = Lifetime::Ttl(duration);
        self
    }

    /// Sets a sliding time-to-idle expiry window.
    #[must_use]
    pub const fn with_time_to_idle(mut self, duration: Duration) -> Self {
        self.time_to_idle = Some(duration);
        self
    }

    /// Disables sliding time-to-idle expiry.
    #[must_use]
    pub const fn without_time_to_idle(mut self) -> Self {
        self.time_to_idle = None;
        self
    }

    /// Caps retained entries with deterministic least-recently-used eviction.
    #[must_use]
    pub const fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = Some(max_entries);
        self
    }

    /// Removes the entry capacity cap.
    #[must_use]
    pub const fn without_max_entries(mut self) -> Self {
        self.max_entries = None;
        self
    }

    /// Returns the configured [`Lifetime`].
    #[must_use]
    pub const fn lifetime(self) -> Lifetime {
        self.lifetime
    }

    /// Returns the configured sliding time-to-idle, if any.
    #[must_use]
    pub const fn time_to_idle(self) -> Option<Duration> {
        self.time_to_idle
    }

    /// Returns the maximum entry count, if bounded.
    #[must_use]
    pub const fn max_entries(self) -> Option<usize> {
        self.max_entries
    }
}

impl Default for CachePolicy {
    fn default() -> Self {
        Self::new()
    }
}

/// Freshness snapshot for a live entry in a [`Cache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryFreshness {
    /// Elapsed time since the entry was inserted.
    pub age: Duration,
    /// Elapsed time since the entry was last inserted or read.
    pub idle: Duration,
    /// Time remaining before TTL expiry, or `None` under [`Lifetime::Process`].
    pub remaining_ttl: Option<Duration>,
    /// Time remaining before idle expiry, or `None` when TTI is disabled.
    pub remaining_tti: Option<Duration>,
}

struct CacheEntry<V> {
    stored: V,
    inserted_at: Instant,
    last_accessed: Instant,
    insert_seq: u64,
    access_seq: u64,
}

impl<V> CacheEntry<V> {
    fn is_expired(&self, now: Instant, policy: CachePolicy) -> bool {
        let age = now.saturating_duration_since(self.inserted_at);
        let ttl_expired = match policy.lifetime {
            Lifetime::Bypass => true,
            Lifetime::Process => false,
            Lifetime::Ttl(ttl) => age >= ttl,
        };
        if ttl_expired {
            return true;
        }
        policy
            .time_to_idle
            .is_some_and(|tti| now.saturating_duration_since(self.last_accessed) >= tti)
    }

    fn freshness(&self, now: Instant, policy: CachePolicy) -> Option<EntryFreshness> {
        if self.is_expired(now, policy) {
            return None;
        }
        let age = now.saturating_duration_since(self.inserted_at);
        let idle = now.saturating_duration_since(self.last_accessed);
        let ttl_left = match policy.lifetime {
            Lifetime::Ttl(ttl) => Some(ttl.saturating_sub(age)),
            Lifetime::Process | Lifetime::Bypass => None,
        };
        let idle_left = policy.time_to_idle.map(|tti| tti.saturating_sub(idle));
        Some(EntryFreshness {
            age,
            idle,
            remaining_ttl: ttl_left,
            remaining_tti: idle_left,
        })
    }
}

struct CacheState<K, V> {
    entries: BTreeMap<K, CacheEntry<V>>,
    next_seq: u64,
}

impl<K: Ord, V> CacheState<K, V> {
    const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            next_seq: 0,
        }
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    fn purge_expired(&mut self, now: Instant, policy: CachePolicy) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|_, entry| !entry.is_expired(now, policy));
        before.saturating_sub(self.entries.len())
    }
}

impl<K: Ord + Clone, V> CacheState<K, V> {
    fn evict_lru_if_needed(&mut self, max_entries: usize) {
        while self.entries.len() > max_entries {
            let lru_key = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.access_seq)
                .map(|(k, _)| k)
                .cloned();
            // Cannot reach here with an empty map since entries.len() >
            // max_entries >= 0.
            let Some(key) = lru_key else {
                break;
            };
            self.entries.remove(&key);
        }
    }
}

/// Thread-safe, bounded, TTL/TTI-aware in-memory cache.
///
/// Loaders passed to [`Cache::get_or_try_insert_with`] and
/// [`Cache::get_or_insert_with`] always execute outside the internal lock, and
/// errors are never cached.
///
/// [`fmt::Debug`] never prints stored values so secret-bearing caches (such as
/// resolved API tokens) never leak credentials into diagnostics.
pub struct Cache<K, V, C = SystemClock> {
    policy: CachePolicy,
    clock: C,
    state: Mutex<CacheState<K, V>>,
}

impl<K, V, C> fmt::Debug for Cache<K, V, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .len();
        f.debug_struct("Cache")
            .field("policy", &self.policy)
            .field("entries", &count)
            .finish_non_exhaustive()
    }
}

impl<K: Ord, V> Cache<K, V, SystemClock> {
    /// Creates a cache using [`SystemClock`] and the supplied [`CachePolicy`].
    #[must_use]
    pub const fn new(policy: CachePolicy) -> Self {
        Self::with_clock(policy, SystemClock)
    }
}

impl<K: Ord, V> Default for Cache<K, V, SystemClock> {
    fn default() -> Self {
        Self::new(CachePolicy::default())
    }
}

impl<K: Ord, V, C> Cache<K, V, C> {
    /// Creates a cache with a custom [`Clock`] for deterministic testing.
    #[must_use]
    pub const fn with_clock(policy: CachePolicy, clock: C) -> Self {
        Self {
            policy,
            clock,
            state: Mutex::new(CacheState::new()),
        }
    }

    /// Returns the active [`CachePolicy`].
    #[must_use]
    pub const fn policy(&self) -> CachePolicy {
        self.policy
    }

    /// Removes every entry from the cache.
    pub fn clear(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.entries.clear();
    }

    /// Evicts a single entry by key, returning `true` if one was present.
    pub fn invalidate<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.entries.remove(key).is_some()
    }
}

impl<K: Ord, V, C: Clock> Cache<K, V, C> {
    /// Returns the number of currently fresh entries without mutating access
    /// timestamps.
    #[must_use]
    pub fn len(&self) -> usize {
        if self.policy.lifetime == Lifetime::Bypass {
            return 0;
        }
        let now = self.clock.now();
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .values()
            .filter(|entry| !entry.is_expired(now, self.policy))
            .count()
    }

    /// Returns `true` when no fresh entries are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Inspects the freshness metadata of `key` without refreshing its idle
    /// timestamp.
    #[must_use]
    pub fn freshness<Q>(&self, key: &Q) -> Option<EntryFreshness>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        if self.policy.lifetime == Lifetime::Bypass {
            return None;
        }
        let now = self.clock.now();
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .get(key)
            .and_then(|entry| entry.freshness(now, self.policy))
    }

    /// Sweeps all expired entries, returning how many were removed.
    pub fn purge_expired(&self) -> usize {
        let now = self.clock.now();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.purge_expired(now, self.policy)
    }
}

impl<K: Ord + Clone, V: Clone, C: Clock> Cache<K, V, C> {
    /// Returns a cloned fresh value for `key`, refreshing its idle and LRU
    /// access metadata. Expired entries are evicted lazily.
    #[must_use]
    pub fn get<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.get_under_policy(key, self.policy)
    }

    fn get_under_policy<Q>(&self, key: &Q, policy: CachePolicy) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        if policy.lifetime == Lifetime::Bypass {
            return None;
        }
        let now = self.clock.now();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let (expired_for_call, expired_for_cache) =
            state.entries.get(key).map_or((false, false), |entry| {
                (
                    entry.is_expired(now, policy),
                    entry.is_expired(now, self.policy),
                )
            });
        if expired_for_cache && expired_for_call {
            state.entries.remove(key);
            return None;
        }
        if expired_for_call {
            return None;
        }
        if expired_for_cache {
            let value = state.entries.get(key).map(|entry| entry.stored.clone());
            drop(state);
            return value;
        }
        let seq = state.bump_seq();
        let value = state.entries.get_mut(key).map(|entry| {
            entry.last_accessed = now;
            entry.access_seq = seq;
            entry.stored.clone()
        });
        drop(state);
        value
    }

    /// Inserts or refreshes `key` with `value`.
    ///
    /// Does nothing when the policy is [`Lifetime::Bypass`] or `max_entries` is
    /// `Some(0)`.
    pub fn insert(&self, key: K, value: V) {
        if self.policy.lifetime == Lifetime::Bypass || self.policy.max_entries == Some(0) {
            return;
        }
        let now = self.clock.now();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.purge_expired(now, self.policy);
        let seq = state.bump_seq();
        state.entries.insert(
            key,
            CacheEntry {
                stored: value,
                inserted_at: now,
                last_accessed: now,
                insert_seq: seq,
                access_seq: seq,
            },
        );
        if let Some(limit) = self.policy.max_entries {
            state.evict_lru_if_needed(limit);
        }
    }

    /// Returns a fresh cached value for `key`, or computes one with `loader`
    /// outside the internal lock and caches `Ok` results.
    ///
    /// Errors from `loader` are never cached.
    ///
    /// # Errors
    ///
    /// Propagates any error returned by `loader`.
    pub fn get_or_try_insert_with<E, F>(&self, key: K, loader: F) -> Result<V, E>
    where
        F: FnOnce() -> Result<V, E>,
    {
        self.get_or_try_insert_with_policy(key, self.policy, loader)
    }

    /// Like [`Self::get_or_try_insert_with`], applying `policy`'s lifetime and
    /// idle window for this lookup instead of the cache's default policy.
    ///
    /// Capacity bounds and expiration sweeps for other entries always remain
    /// governed by the cache's own [`Self::policy`] so a per-call override
    /// cannot bypass `max_entries` or prematurely purge entries held for other
    /// callers.
    ///
    /// # Errors
    ///
    /// Propagates any error returned by `loader`.
    pub fn get_or_try_insert_with_policy<E, F>(
        &self,
        key: K,
        policy: CachePolicy,
        loader: F,
    ) -> Result<V, E>
    where
        F: FnOnce() -> Result<V, E>,
    {
        if policy.lifetime == Lifetime::Bypass {
            return loader();
        }
        if let Some(hit) = self.get_under_policy(&key, policy) {
            return Ok(hit);
        }
        let computed = loader()?;
        if policy.max_entries != Some(0) {
            self.insert(key, computed.clone());
        }
        Ok(computed)
    }

    /// Returns a fresh cached value for `key`, or computes and caches one with
    /// `loader` outside the internal lock.
    pub fn get_or_insert_with<F>(&self, key: K, loader: F) -> V
    where
        F: FnOnce() -> V,
    {
        match self.get_or_try_insert_with::<Infallible, _>(key, || Ok(loader())) {
            Ok(value) => value,
            Err(never) => match never {},
        }
    }

    /// Evicts every live entry matching `predicate`, invoking `predicate`
    /// outside the internal lock and returning the number of removed entries.
    ///
    /// Expired entries are purged before evaluating `predicate` so they are
    /// neither passed to `predicate` nor counted in the returned total.
    /// Entries replaced concurrently while `predicate` runs are preserved so a
    /// freshly inserted value is never evicted without being evaluated.
    pub fn invalidate_if<P>(&self, mut predicate: P) -> usize
    where
        P: FnMut(&K, &V) -> bool,
    {
        let now = self.clock.now();
        let snapshot: Vec<(K, u64, V)> = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.purge_expired(now, self.policy);
            state
                .entries
                .iter()
                .map(|(k, entry)| (k.clone(), entry.insert_seq, entry.stored.clone()))
                .collect()
        };
        let to_remove: Vec<(K, u64)> = snapshot
            .into_iter()
            .filter_map(|(k, seq, v)| predicate(&k, &v).then_some((k, seq)))
            .collect();
        if to_remove.is_empty() {
            return 0;
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut removed = 0usize;
        for (key, insert_seq) in to_remove {
            if state
                .entries
                .get(&key)
                .is_some_and(|entry| entry.insert_seq == insert_seq)
            {
                state.entries.remove(&key);
                removed += 1;
            }
        }
        drop(state);
        removed
    }
}

#[cfg(test)]
mod tests;
