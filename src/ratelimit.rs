//! Lightweight in-memory token-bucket rate limiting (no external deps).
//!
//! One bucket per key (client IP for REST, connection for WS). Buckets refill
//! continuously at `refill_per_sec` up to `capacity`. Stale buckets are pruned
//! opportunistically so the map cannot grow without bound.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    updated: Instant,
}

/// A keyed set of token buckets. `capacity` is the burst size; `refill_per_sec`
/// is the sustained allowed rate.
#[derive(Debug)]
pub struct RateLimiter<K> {
    capacity: f64,
    refill_per_sec: f64,
    buckets: HashMap<K, Bucket>,
}

impl<K: Eq + Hash + Clone> RateLimiter<K> {
    pub fn new(capacity: u32, refill_per_sec: f64) -> Self {
        Self {
            capacity: capacity as f64,
            refill_per_sec,
            buckets: HashMap::new(),
        }
    }

    /// Consume one token for `key`; returns false when the bucket is empty.
    pub fn check(&mut self, key: K) -> bool {
        self.check_at(key, Instant::now())
    }

    fn check_at(&mut self, key: K, now: Instant) -> bool {
        // Prune buckets idle long enough to be fully refilled anyway.
        if self.buckets.len() > 1024 {
            let full_after =
                Duration::from_secs_f64(self.capacity / self.refill_per_sec.max(0.001));
            self.buckets
                .retain(|_, b| now.duration_since(b.updated) < full_after);
        }

        let bucket = self.buckets.entry(key).or_insert(Bucket {
            tokens: self.capacity,
            updated: now,
        });
        let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        bucket.updated = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_then_reject_then_refill() {
        let mut rl = RateLimiter::<&str>::new(2, 1.0);
        let t0 = Instant::now();
        assert!(rl.check_at("a", t0));
        assert!(rl.check_at("a", t0));
        assert!(!rl.check_at("a", t0));
        // Keys are independent.
        assert!(rl.check_at("b", t0));
        // One token refills after a second.
        let t1 = t0 + Duration::from_secs(1);
        assert!(rl.check_at("a", t1));
        assert!(!rl.check_at("a", t1));
        // Refill never exceeds capacity.
        let t2 = t0 + Duration::from_secs(60);
        assert!(rl.check_at("a", t2));
        assert!(rl.check_at("a", t2));
        assert!(!rl.check_at("a", t2));
    }
}
