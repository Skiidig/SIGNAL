//! Bounded exponential reconnect backoff with deterministic jitter for tests.

#[derive(Clone, Debug)]
pub struct Backoff {
    initial_ms: i64,
    max_ms: i64,
    jitter_percent: u8,
    attempt: u32,
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new(1_000, 30_000, 20)
    }
}

impl Backoff {
    pub fn new(initial_ms: i64, max_ms: i64, jitter_percent: u8) -> Self {
        Self {
            initial_ms: initial_ms.max(1),
            max_ms: max_ms.max(initial_ms).max(1),
            jitter_percent: jitter_percent.min(50),
            attempt: 0,
        }
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    pub fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Return the next delay and advance the attempt counter. `seed` may be any
    /// caller-supplied value (for example a timestamp); the same seed and
    /// attempt always produce the same delay, which keeps tests deterministic.
    pub fn next_delay(&mut self, seed: u64) -> i64 {
        let exponent = self.attempt.min(16);
        let base = self
            .initial_ms
            .saturating_mul(1i64.checked_shl(exponent).unwrap_or(i64::MAX))
            .min(self.max_ms);
        let jitter = if self.jitter_percent == 0 {
            0
        } else {
            let span = base.saturating_mul(self.jitter_percent as i64) / 100;
            if span == 0 {
                0
            } else {
                let noise =
                    splitmix64(seed ^ (self.attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                (noise % ((span * 2 + 1) as u64)) as i64 - span
            }
        };
        self.attempt = self.attempt.saturating_add(1);
        (base + jitter).clamp(1, self.max_ms.saturating_add(self.max_ms / 2))
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_grow_and_cap() {
        let mut backoff = Backoff::new(1_000, 30_000, 0);
        let delays: Vec<i64> = (0..10).map(|i| backoff.next_delay(i)).collect();
        assert_eq!(delays[0], 1_000);
        assert_eq!(delays[1], 2_000);
        assert_eq!(delays[5], 30_000);
        assert_eq!(delays[9], 30_000);
    }

    #[test]
    fn reset_starts_over() {
        let mut backoff = Backoff::new(1_000, 30_000, 0);
        backoff.next_delay(0);
        backoff.next_delay(1);
        backoff.reset();
        assert_eq!(backoff.next_delay(2), 1_000);
    }

    #[test]
    fn jitter_is_bounded_and_deterministic() {
        let mut a = Backoff::new(10_000, 30_000, 20);
        let mut b = Backoff::new(10_000, 30_000, 20);
        for seed in 0..20 {
            let first = a.next_delay(seed);
            let second = b.next_delay(seed);
            assert_eq!(first, second);
        }
        for seed in 0..100 {
            let mut bounded = Backoff::new(10_000, 30_000, 20);
            let delay = bounded.next_delay(seed);
            assert!((8_000..=12_000).contains(&delay), "delay {delay}");
        }
    }

    #[test]
    fn never_returns_zero() {
        let mut backoff = Backoff::new(1, 1, 50);
        for seed in 0..20 {
            assert!(backoff.next_delay(seed) >= 1);
        }
    }
}
