//! Per-tenant token-bucket rate limiting and locked-note passphrase brute-force lockout.
//!
//! Prevents noisy-neighbor resource exhaustion across tenants (PlanningRoom Checklist #12)
//! and protects locked-note passphrases from automated local/remote guessing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_TRACKED_BUCKETS: usize = 10_000;
const UNLOCK_MAX_FAILURES: u32 = 5;
const UNLOCK_LOCKOUT_SECS: u64 = 15 * 60;

#[derive(Debug, Clone)]
struct TokenBucket {
    tokens: f64,
    last_refill: Instant,
}

/// Thread-safe, per-`(tenant_id, actor, route_class)` token-bucket rate limiter.
#[derive(Clone, Default)]
pub struct TenantRateLimiter {
    buckets: Arc<Mutex<HashMap<String, TokenBucket>>>,
}

impl TenantRateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Consumes 1 token for `(tenant_id, actor, route_class)`.
    /// Returns `Ok(())` if permitted, or `Err(retry_after_secs)` if throttled.
    pub fn check(
        &self,
        tenant_id: &str,
        actor: &str,
        route_class: &str,
        requests_per_sec: u32,
        burst: u32,
    ) -> Result<(), u64> {
        let rps = f64::from(requests_per_sec.max(1));
        let cap = f64::from(burst.max(requests_per_sec).max(1));
        let key = format!("{tenant_id}\x1f{actor}\x1f{route_class}");
        let now = Instant::now();

        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_TRACKED_BUCKETS && !map.contains_key(&key) {
            let stale = Duration::from_secs(300);
            map.retain(|_, b| now.saturating_duration_since(b.last_refill) < stale);
        }

        let bucket = map.entry(key).or_insert_with(|| TokenBucket {
            tokens: cap,
            last_refill: now,
        });
        let elapsed = now.saturating_duration_since(bucket.last_refill).as_secs_f64();
        if elapsed > 0.0 {
            bucket.tokens = (bucket.tokens + elapsed * rps).min(cap);
            bucket.last_refill = now;
        }
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let wait = ((1.0 - bucket.tokens) / rps).ceil().max(1.0) as u64;
            Err(wait)
        }
    }
}

#[derive(Debug, Clone)]
struct FailureState {
    count: u32,
    first_at: Instant,
    locked_until: Option<Instant>,
}

/// Brute-force lockout guard for `POST /api/notes/{id}/unlock`.
/// After 5 consecutive failed passphrase attempts within 15 minutes, locks that note's
/// unlock attempts for 15 minutes (`429 Too Many Requests` with `Retry-After`).
#[derive(Clone, Default)]
pub struct UnlockLockout {
    entries: Arc<Mutex<HashMap<String, FailureState>>>,
}

impl UnlockLockout {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(vault_key: &str, note_id: &str) -> String {
        format!("{vault_key}\x1f{note_id}")
    }

    /// Checks whether unlock attempts for `(vault_key, note_id)` are currently locked out.
    pub fn check_allowed(&self, vault_key: &str, note_id: &str) -> Result<(), u64> {
        let k = Self::key(vault_key, note_id);
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = map.get(&k) {
            if let Some(until) = state.locked_until {
                if now < until {
                    return Err(until.saturating_duration_since(now).as_secs().max(1));
                }
                map.remove(&k);
            } else if now.saturating_duration_since(state.first_at)
                >= Duration::from_secs(UNLOCK_LOCKOUT_SECS)
            {
                map.remove(&k);
            }
        }
        Ok(())
    }

    /// Records a failed unlock attempt; returns `Some(retry_after_secs)` once locked out.
    pub fn record_failure(&self, vault_key: &str, note_id: &str) -> Option<u64> {
        let k = Self::key(vault_key, note_id);
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let window = Duration::from_secs(UNLOCK_LOCKOUT_SECS);
        if map.len() >= MAX_TRACKED_BUCKETS && !map.contains_key(&k) {
            map.retain(|_, v| now.saturating_duration_since(v.first_at) < window);
        }
        let state = map.entry(k).or_insert_with(|| FailureState {
            count: 0,
            first_at: now,
            locked_until: None,
        });
        if now.saturating_duration_since(state.first_at) >= window {
            state.count = 0;
            state.first_at = now;
            state.locked_until = None;
        }
        state.count = state.count.saturating_add(1);
        if state.count >= UNLOCK_MAX_FAILURES {
            let until = now + window;
            state.locked_until = Some(until);
            return Some(UNLOCK_LOCKOUT_SECS);
        }
        None
    }

    /// Resets failure counter on successful passphrase unlock.
    pub fn record_success(&self, vault_key: &str, note_id: &str) {
        let k = Self::key(vault_key, note_id);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_isolates_tenants_and_enforces_burst() {
        let limiter = TenantRateLimiter::new();
        for _ in 0..3 {
            assert!(limiter.check("tnt_alpha", "alice@bank.test", "api", 1, 3).is_ok());
        }
        assert!(limiter.check("tnt_alpha", "alice@bank.test", "api", 1, 3).is_err());
        // Noisy neighbor in tnt_alpha MUST NOT throttle tnt_beta
        assert!(limiter.check("tnt_beta", "bob@bank.test", "api", 1, 3).is_ok());
    }

    #[test]
    fn unlock_lockout_triggers_after_five_failures_and_clears_on_success() {
        let guard = UnlockLockout::new();
        for _ in 0..4 {
            assert!(guard.check_allowed("/vault/a", "note_1").is_ok());
            assert!(guard.record_failure("/vault/a", "note_1").is_none());
        }
        let retry = guard.record_failure("/vault/a", "note_1");
        assert!(retry.is_some());
        assert!(guard.check_allowed("/vault/a", "note_1").is_err());
        // Other notes remain unaffected
        assert!(guard.check_allowed("/vault/a", "note_2").is_ok());
        // Successful unlock clears failure state
        guard.record_success("/vault/a", "note_1");
        assert!(guard.check_allowed("/vault/a", "note_1").is_ok());
    }
}
